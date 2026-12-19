import { readFileSync, existsSync } from 'fs';
import vm from 'vm';
import { fileURLToPath } from 'url';
import path from 'path';
import { installDom, installScriptLoader } from './stubs/dom.mjs';
import { sseHeaders } from './stubs/sse.mjs';

const W = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../public/live2d-widgets');

installDom();
installScriptLoader(W);   // head.appendChild → 真读 live2d-widgets/ 下的子模块执行

// 浏览器全局 stub
const store = new Map();
const store2 = new Map();
globalThis.window = globalThis;
// sendMessage 上报 window.location.href；boot.js 的 observeTips 判 location.pathname
globalThis.location = { href: 'https://saudade.site/', pathname: '/' };
globalThis.localStorage = {
  getItem: (k) => store.has(k) ? store.get(k) : null,
  setItem: (k, v) => store.set(k, String(v)),
  removeItem: (k) => store.delete(k),
};
globalThis.sessionStorage = {
  getItem: (k) => store2.has(k) ? store2.get(k) : null,
  setItem: (k, v) => store2.set(k, String(v)),
  removeItem: (k) => store2.delete(k),
};
// 登录态：无 tokenKey 时 sendMessage 走游客登录门禁（只显示 notice 不发起 SSE）——
// 冒烟测真实对话链路，需种一个含 sub 的假 JWT（payload base64: {"sub":"123"}）
store.set('tokenKey', 'eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.sig');
class BroadcastChannelStub {
  static instances = [];
  constructor(name) { this.name = name; this.onmessage = null; BroadcastChannelStub.instances.push(this); }
  postMessage(m) {
    for (const other of BroadcastChannelStub.instances) {
      if (other !== this && other.onmessage) setTimeout(() => other.onmessage({ data: m }), 0);
    }
  }
  close() {}
}
globalThis.BroadcastChannel = BroadcastChannelStub;
globalThis.requestAnimationFrame = (cb) => setTimeout(() => cb(performance.now()), 0);
globalThis.CustomEvent = class { constructor(type, opts) { this.type = type; this.detail = opts && opts.detail; } };
globalThis.MutationObserver = class { constructor(cb) { this.cb = cb; } observe() {} disconnect() {} };
globalThis.Image = class {};
globalThis.Live2DCubismCore = {};
globalThis.__chatRenderMarkdown = (t) => String(t).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
globalThis.__chatEnhance = () => {};
const FRAMES = [
  'event: progress\ndata: ' + JSON.stringify('🧭 计划') + '\n\n',
  'event: text\ndata: ' + JSON.stringify('喵呜～测试回复') + '\n\n',
  'event: done\ndata: {}\n\n',
];
let streamCount = 0;
globalThis.fetch = async (url, opts) => {
  if (String(url).includes('/api/chat/history')) {
    return { ok: true, json: async () => ({ items: [] }) };
  }
  if (String(url).includes('/api/chat/conversations')) {
    return { ok: true, json: async () => ({ id: 1 }) };
  }
  if (String(url).includes('/api/monitor/log')) {
    // 前端错误上报（匿名可写）：harness 里出现它说明上游有报错，**不该让 fetch 炸**——
    // 那会把"某个模块初始化失败"变成一句与真因无关的 unexpected fetch
    return { ok: true, json: async () => ({}) };
  }
  if (String(url).includes('/api/chat/discard')) {
    return { ok: true, json: async () => ({}) };
  }
  if (String(url) === '/api/v1/chat/runs') {
    return { ok: true, status: 202, json: async () => ({ created: true, run: { run_id: 'run_smoke_1', status: 'queued' } }) };
  }
  if (String(url).includes('/api/v1/chat/runs/') && String(url).endsWith('/cancel')) {
    return { ok: true, json: async () => ({ cancelled: true }) };
  }
  if ((String(url).includes('/api/v1/chat/runs/') && String(url).includes('/events')) || String(url).includes('/api/v1/chat/stream') || String(url).includes('/api/chat/stream')) {
    streamCount++;
    const enc = new TextEncoder();
    let i = 0;
    return {
      ok: true,
      ...sseHeaders(),
      body: { getReader: () => ({ read: async () => (i < FRAMES.length ? { done: false, value: enc.encode(FRAMES[i++]) } : { done: true, value: undefined }) }) },
    };
  }
  throw new Error('unexpected fetch: ' + url);
};

// 加载 boot.js（它内部按依赖序动态加载其余子模块——真实加载路径）
vm.runInThisContext(readFileSync(path.join(W, 'boot.js'), 'utf8'), { filename: 'boot.js' });
// boot.js 是 async IIFE：先等子模块 script onload 链完成再检查注册
await new Promise(r => setTimeout(r, 100));
const core = globalThis.__waifuChatCore;
if (!core) { console.error('✗ chat-core 未注册（子模块加载失败）'); process.exit(1); }

// 等待 loader 异步链路完成（子模块 script onload → cubism → vendor → effects → renderer.init → engine.init → stream.init）
await new Promise(r => setTimeout(r, 800));

let failed = 0;
const assert = (cond, name, detail) => {
  if (cond) console.log('  ✓ ' + name);
  else { failed++; console.log('  ✗ FAIL: ' + name + (detail !== undefined ? '  → ' + JSON.stringify(detail) : '')); }
};

const messages = document.getElementById('chat-messages');
const sendBtn = document.getElementById('chat-send');
const input = document.getElementById('chat-input');

// 轮询等待（替代固定 sleep）：固定 200ms 在慢机器/CI 上是**偶发红**的来源，
// 偶发红比没有测试更坏（会训练人忽略红）。等不到就照旧交给断言判红。
const waitFor = async (cond, ms = 3000) => {
  const t0 = Date.now();
  while (!cond() && Date.now() - t0 < ms) await new Promise(r => setTimeout(r, 10));
  return cond();
};
const msgsOf = () => messages.children.filter(c => c.classList.contains('chat-msg'));
const tdsOf = () => messages.children.filter(c => c.classList.contains('chat-time-divider'));

assert(!!messages, '聊天面板已注入（#chat-messages 存在）');
assert(!!sendBtn && !!input, '发送按钮/输入框存在');
// 「初始无消息」按 .chat-msg 数：真机上 `#chat-ask`（常驻确认卡片）就住在
// `#chat-messages` 里，所以 children 一开始就不空——**空的是消息**。旧断言数的是
// children.length，那是扁平 stub（把 html 里的 id 一律挂成直接子节点）才成立的形状。
assert(msgsOf().length === 0, '初始无消息', msgsOf().length);

// 第一轮对话（时间标签应出现：首条恒显示）
input.value = '你好喵';
sendBtn.click();
const round1 = await waitFor(() => msgsOf().length === 2);
let msgs = msgsOf();
let tds = tdsOf();
assert(round1, '乐观插入 + 转正后共 2 条消息', msgs.map(c => c.dataset.mtext));
assert(msgs[0].classList.contains('user') && msgs[1].classList.contains('agent'), 'user 在前 agent 在后');
assert(tds.length === 1, '首条消息上方有时间标签', tds.length);
assert(msgs[1].dataset.mid && msgs[1].dataset.finished === '1', 'agent 气泡已转正（mid + finished）');
assert(!msgs[1].querySelector('.msg-text').classList.contains('msg-streaming'), '流式 class 已移除');
assert(msgs[1].querySelector('.msg-text').textContent.includes('喵呜～测试回复'), '回复文本已渲染');
assert(!!msgs[1].querySelector('.agent-process-body'), '过程行已渲染（🧭 计划帧）');
assert(sendBtn.title === '发送消息' && sendBtn.getAttribute('aria-label') === '发送消息' && !sendBtn.classList.contains('stop-mode'), '发送按钮已复位', sendBtn.title);
assert(input.disabled === false, '输入框已恢复');
const histKeys = [...store.keys()].filter((k) => k.startsWith('chat_history_'));
assert(histKeys.length > 0, '本地缓存已写入（键按会话分桶）', [...store.keys()]);
const hist = histKeys.map((k) => JSON.parse(store.get(k) || '[]'))
  .reduce((a, b) => (b.length > a.length ? b : a), []);
assert(hist.length === 2, 'localStorage 历史含 2 条', { keys: histKeys, len: hist.length });
assert(hist.length === 2 && hist[0].type === 'user' && hist[1].type === 'agent', '历史条目类型正确');
assert(hist.length === 2 && !hist[0].text.includes('__PROCESS__'), '过程帧未入库');
assert(streamCount === 1, 'SSE 请求发起 1 次', streamCount);

// 第二轮对话（间隔 <5 分钟 → 不新增时间标签）
input.value = '再发一条';
sendBtn.click();
const round2 = await waitFor(() => msgsOf().length === 4);
msgs = msgsOf();
tds = tdsOf();
assert(round2, '第二轮共 4 条消息', msgs.length);
assert(tds.length === 1, '间隔小 → 时间标签不重复', tds.length);
assert(streamCount === 2, 'SSE 请求发起 2 次', streamCount);

// Anonymous sending shows a login prompt and never opens another SSE request.
store.delete('tokenKey');
input.value = '未登录也想对话';
sendBtn.click();
await waitFor(() => msgsOf().some(row => row.querySelector('.msg-text')?.textContent.includes('请先登录')));
assert(msgsOf().some(row => row.querySelector('.msg-text')?.textContent === '请先登录后再与助手对话。'),
  '未登录时显示通用登录提示');
assert(streamCount === 2, '未登录发送不发起 SSE 请求', streamCount);

console.log('\n' + (failed === 0 ? '✅ 冒烟通过' : '❌ 冒烟失败') + `：${failed} 失败`);
process.exit(failed === 0 ? 0 : 1);
