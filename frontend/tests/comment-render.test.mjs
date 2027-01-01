// 评论渲染安全、表情与前后端通知契约。
import { execFileSync } from 'child_process';
import { mkdtempSync, readFileSync } from 'fs';
import { tmpdir } from 'os';
import path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..');
const repo = path.resolve(root, '..');            // 父仓根（Rust 源码）
const read = (p) => readFileSync(path.join(repo, p), 'utf8');

let passed = 0, failed = 0;
const ok = (cond, name, detail) => {
    if (cond) { passed++; console.log('  ✓ ' + name); }
    else { failed++; console.log('  ✗ FAIL: ' + name + (detail !== undefined ? '  → ' + JSON.stringify(detail) : '')); }
};
/** 剥注释后计数——本仓注释**刻意**引用反例（例如头注里那句「不许直接 innerHTML」） */
const strip = (s) => s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
const count = (s, needle) => strip(s).split(needle).length - 1;
/** 取一个顶层函数的函数体（从 marker 后第一个 `{` 起做花括号配对，配平处即函数尾）——
 *  同 `review-gate-single-source.test.mjs` 的 `bodyOf`：判"哪个函数里调了它"必须按函数体切，
 *  扫全文会把定义处与另一条路径的调用一起算进来 */
function bodyOf(src, marker) {
    const i = src.indexOf(marker);
    if (i < 0) return '';
    let j = src.indexOf('{', i);
    if (j < 0) return '';
    let depth = 0;
    for (let k = j; k < src.length; k++) {
        if (src[k] === '{') depth++;
        else if (src[k] === '}') { depth--; if (depth === 0) return src.slice(j + 1, k); }
    }
    return '';
}

// ① 真跑管线
// chatMarkdown.ts 顶层会往 window 上挂两个全局（:271-273），import 前先备好壳
globalThis.window ??= {};
const out = mkdtempSync(path.join(tmpdir(), 'cmt-'));
const bundle = path.join(out, 'chatMarkdown.mjs');
// `--platform=node`（不是 wordgraph 那支用的 neutral）：这条管线链着 math/mermaid 两个插件，
// 它们要 node 内建模块（path/process）。平台只影响打包器的解析策略，产物仍是 ESM。
execFileSync(path.join(root, 'node_modules/.bin/esbuild'), [
    path.join(root, 'src/utils/chatMarkdown.ts'), '--bundle', '--format=esm',
    '--platform=node', `--outfile=${bundle}`, '--log-level=error',
], { stdio: ['ignore', 'ignore', 'inherit'] });

const { renderBlogMarkdown, escapeHtmlText } = await import(bundle);

console.log('渲染管线 —— 危险输入被剥掉：');
{
    const s = renderBlogMarkdown('<script>alert(1)</script>');
    ok(!/<script/i.test(s), '<script> 不出现在输出里', s);
}
{
    const s = renderBlogMarkdown('<img src=x onerror="alert(1)">');
    ok(!/onerror/i.test(s), '行内 onerror 属性被剥掉（标签本身可以留）', s);
}
{
    const s = renderBlogMarkdown('<a href="javascript:alert(1)">点我</a>');
    ok(!/javascript:/i.test(s), 'javascript: 协议的链接被剥掉', s);
}
{
    const s = renderBlogMarkdown('[点我](javascript:alert(1))');
    ok(!/javascript:/i.test(s), 'markdown 语法写的 javascript: 链接同样被剥掉', s);
}
{
    const s = renderBlogMarkdown('<iframe src="https://evil.example"></iframe><svg onload=alert(1)></svg>');
    ok(!/<iframe/i.test(s) && !/onload/i.test(s), 'iframe / svg onload 都被剥掉', s);
}
{
    const s = renderBlogMarkdown('<style>body{display:none}</style>');
    ok(!/<style/i.test(s), '<style> 被剥掉（否则一条评论能改全站样式）', s);
}
{
    // 反向：管线不是"什么都剥"——剥过头会把讨论区变成一个只能看纯文本的地方
    const s = renderBlogMarkdown('**粗体**');
    ok(/<strong>粗体<\/strong>/.test(s), 'markdown 粗体照常渲染', s);
}
{
    const s = renderBlogMarkdown('第一行\n第二行');
    ok(/<br\s*\/?>/.test(s), '换行照常渲染（breaks 插件）', s);
}
{
    const s = renderBlogMarkdown(':头疼:');
    ok(/<img[^>]*src="\/stickers\/v2\/touteng-cardigan\.webp"/.test(s), '单独一个 :名字: 也渲染成 <img>（不留字面文本）', s);
    ok(/class="sticker"/.test(s), '表情 img 带 class="sticker"（尺寸样式靠它）', s);
    const s2 = renderBlogMarkdown('贴贴 :贴贴: 啦');
    ok(/<img[^>]*src="\/stickers\/v2\/tietie-hoodie\.webp"/.test(s2) && /贴贴\s/.test(s2),
        '句子中间的表情同样转换，前后文字保留', s2);
    const s3 = renderBlogMarkdown(':比心: :困困: :躺平: :嫌弃:');
    ok(['bixin-cardigan', 'kunkun-hoodie', 'tangping-hoodie', 'xianqi-jacket'].every((f) => s3.includes(`/stickers/v2/${f}.webp`)),
        '比心、困困、躺平、嫌弃均使用新版图片', s3);
    const selected = renderBlogMarkdown('![贴贴](:贴贴:) ![比心](:比心:)');
    ok((selected.match(/class="sticker"/g) || []).length === 2
        && selected.includes('/stickers/v2/tietie-hoodie.webp')
        && selected.includes('/stickers/v2/bixin-cardigan.webp'),
        'Markdown 图片地址中的已知短码也渲染为实际图片', selected);
    const catalog = renderBlogMarkdown(':全部表情:');
    ok((catalog.match(/class="sticker"/g) || []).length === 24 && !catalog.includes(':全部表情:'),
        '完整目录短码渲染全部24张图片', catalog);
    const code = renderBlogMarkdown('`:全部表情:`\n\n```\n![贴贴](:贴贴:)\n```');
    ok(!code.includes('<img') && code.includes(':全部表情:') && code.includes(':贴贴:'),
        '代码中的目录与图片短码保持原文', code);
    const external = renderBlogMarkdown('![图](https://example.test/:贴贴:)');
    ok(external.includes('https://example.test/') && !external.includes('/stickers/v2/'),
        '外部图片路径不按子串重写', external);
    const misplacedMedia = renderBlogMarkdown(
        '![私房照](https://img.cat0.qzz.io/api/public/media/3faf1353-e1db-4b1c-9ef9-7d078836cf67)\n' +
        '[查看原图](https://img.cat0.qzz.io/api/public/media/3faf1353-e1db-4b1c-9ef9-7d078836cf67)\n' +
        '![真实CDN](https://img.cat0.qzz.io/gallery/abc123.jpg)'
    );
    ok(misplacedMedia.includes('src="/api/public/media/3faf1353-e1db-4b1c-9ef9-7d078836cf67"')
        && misplacedMedia.includes('href="/api/public/media/3faf1353-e1db-4b1c-9ef9-7d078836cf67"')
        && !misplacedMedia.includes('img.cat0.qzz.io/api/public/media/')
        && misplacedMedia.includes('src="https://img.cat0.qzz.io/gallery/abc123.jpg"'),
        '误拼外域的 /api/public/media/<uuid> 归一为同源路径，真实 R2 图床路径不受影响', misplacedMedia);
}
{
    // 未知的 :xx: 原样保留（stickers.ts 的既定语义），不该被当成表情
    const s = renderBlogMarkdown(':没这个表情:');
    ok(!/<img/.test(s), '清单外的 :名字: 不转换', s);
}

console.log('\n深层原始 HTML 与回退转义：');
{
    const deep = '<div>'.repeat(6000) + '<img src=x onerror="alert(1)">' + '</div>'.repeat(6000);
    const s = renderBlogMarkdown(deep);
    ok(!s.includes('<') && !/onerror/i.test(s), '关闭 allowDangerousHtml 后深层原始 HTML 安全剔除且不触发异常', s.slice(0, 70));
}
{
    // 回退路径的转义函数本身：五个字符都得转（`'` 与 `"` 少一个，落进属性语境就漏）
    ok(escapeHtmlText(`&<>"'`).replace(/&amp;|&lt;|&gt;|&quot;|&#39;/g, '') === '',
        'escapeHtmlText 把 & < > " \' 五个字符全部转义', escapeHtmlText(`&<>"'`));
}

// ② 源码契约
const comp = read('frontend/src/components/CommentSection/index.tsx');
const picker = read('frontend/src/components/CommentSection/StickerPicker.tsx');
const readArticle = read('frontend/src/frontHome/Content/ReadArticle/index.tsx');
const rustComments = read('src/routes/comments.rs');

console.log('\n组件 —— 渲染出口只有一处，且只吃管线产物：');
ok(count(comp, 'dangerouslySetInnerHTML') === 1,
    '整个组件只有一处 dangerouslySetInnerHTML', count(comp, 'dangerouslySetInnerHTML'));
ok(/dangerouslySetInnerHTML=\{\{\s*__html:\s*html\s*\}\}/.test(comp),
    '那一处的 __html 吃的是管线产物（不是评论原文）');
ok(comp.includes('const html = useMemo(() => renderBlogMarkdown(content)'),
    '产物由 renderBlogMarkdown 生成');
ok(/from '\.\.\/\.\.\/utils\/chatMarkdown'/.test(comp),
    '用的是站内那条共享管线（文章页 Viewer / 看板娘同一个实现）');
ok(count(comp, 'renderBlogMarkdown') === 2,
    'renderBlogMarkdown 只出现两处：import 与调用（多出来就是第二份渲染实现）',
    count(comp, 'renderBlogMarkdown'));
ok(!/\.innerHTML\s*=/.test(strip(comp)), '没有对评论原文直接 innerHTML');
ok(!/escapeHtml/.test(strip(comp)), '没有在这里另写一份 escapeHtml');

console.log('\n组件 —— 表情包清单不抄第二份：');
ok(picker.includes('STICKER_NAMES') && picker.includes('STICKERS'),
    '选择器遍历 utils/stickers.ts 的清单（新增表情只改那一处）');
ok(!/头疼|委屈|害羞|比耶|犯错|生气|贴贴|震惊|困困|躺平|嫌弃|比心/.test(strip(picker)),
    '选择器里没有硬编码的表情名');
ok(picker.includes('onPick(name)') && /`:\$\{name\}:`/.test(strip(comp)),
    '选中只回名字，由调用方拼成 :名字: 文本');
ok(!/dangerouslySetInnerHTML|innerHTML/.test(strip(picker)),
    '选择器不碰 HTML（插标签就等于从侧门绕过 sanitize）');

console.log('\n组件 —— 长度上限与后端同源：');
const rustMax = rustComments.match(/const MAX_COMMENT_CHARS: usize = (\d+);/);
const tsMax = comp.match(/const MAX_COMMENT_CHARS = (\d+)/);
ok(!!rustMax && !!tsMax, '两侧都定义了 MAX_COMMENT_CHARS', { rust: rustMax?.[1], ts: tsMax?.[1] });
ok(rustMax && tsMax && rustMax[1] === tsMax[1],
    '前端上限 == 后端上限（前端更松就会让用户提交后才被拒）', { rust: rustMax?.[1], ts: tsMax?.[1] });

console.log('\n组件 —— 三种审核结果说三种话：');
ok(comp.includes('if (approved === 1) message.success(tr("评论已发布"))'), '已公开 → 说"已发布"');
ok(/approved === 0\) message\.info\(/.test(comp), '待人工复核 → 另说一句（不含"已发布"）');
ok(/message\.warning\(tr\("评论未通过审核/.test(comp), '未通过 → 如实说未通过');
ok(rustComments.includes('pub approved: i16') && rustComments.includes('approved,') ,
    '后端回传 approved（只回 id 的话前端只能含糊其辞）');

console.log('\n挂载点 —— 在正文之后：');
ok(readArticle.includes("import CommentSection from \"../../../components/CommentSection\""),
    'ReadArticle 引入了讨论区');
ok(readArticle.includes('<CommentSection noteId={id} />'), '挂在文章详情页上');
{
    // 挂载点在 `.readContent` 那个 div 之后（正文里，不是导航栏里）
    const at = readArticle.indexOf('<CommentSection noteId={id} />');
    const contentDiv = readArticle.lastIndexOf("className='readContent markdown-body'", at);
    ok(contentDiv > 0 && contentDiv < at, '出现在正文容器之后');
}

console.log('\n回复通知 —— 两条路径一个函数，判据都在函数外：');
const calls = count(rustComments, 'notify_comment_reply(');
ok(calls === 3, 'notify_comment_reply 共 3 次出现：1 处定义 + 2 处调用（创建 / 复核）', calls);
ok(/async fn notify_comment_reply\(/.test(rustComments), '函数定义在 comments.rs');
ok(bodyOf(rustComments, 'async fn notify_comment_reply(')
    .includes('notify_comment_reply_checked('), '旧回复通知委托共用的可检查通知函数');
ok(bodyOf(rustComments, 'pub(crate) async fn notify_comment_reply_checked')
    .includes('super::notice::push_notice_checked('), '共用回复通知复用事务通知服务');
ok(!/user_notification::Entity::insert/.test(strip(rustComments)),
    '评论模块不自行插入通知，避免重复落库路径');
ok(rustComments.includes('Some(format!("/article/{note_id}?cid={comment_id}"))'),
    '深链格式 = /article/<文章 id>?cid=<评论 id>');
ok(rustComments.includes('super::talks::talk_brief('),
    '摘要复用留言板那条（截断长度只有一份实现）');
{
    const create = bodyOf(rustComments, 'pub async fn create_comment');
    const audit = bodyOf(rustComments, 'pub async fn audit_comment');
    ok(create.includes('notify_comment_reply('), '创建路径会发通知');
    ok(audit.includes('notify_comment_reply('), '人工复核 0→1 路径也会发通知');
    ok(/if was_approved != 1 && new_approved == 1/.test(audit),
        '复核路径只在"本次真的从不可见变成可见"时发（重复点按钮不重复通知）');
    ok(/\(1, Some\(t\)\) if t != uid/.test(create),
        '创建路径只在"已公开 + 是回复 + 不是回自己"时发');
    ok(/(?:if|&&)\s+t != owner/.test(audit), '复核路径同样挡掉自我回复');
    for (const [needle, why] of [
        ['review_notice_text', '留言板那条"审核结果"通知的文案映射'],
        ['guestbook?lid=', '留言板的深链'],
        ['push_notice_checked', '另一套通知落库出口'],
    ]) {
        ok(!create.includes(needle) && !audit.includes(needle), `评论通知里没有${why}的副本`);
    }
}
ok(!/notify_review_result/.test(rustComments),
    '审核结果通知**不发**给评论作者（没有「我的评论」入口，点进去看不到自己那条）——'
    + '要接就接在 audit_comment 那一处，别另起链路');

console.log('\n深链定位 —— 读 ?cid= 并滚到那一条：');
ok(comp.includes('useSearchParams'), '用路由的 searchParams 读参数（不是裸解析 location）');
ok(/const cid = Number\(searchParams\.get\('cid'\)\) \|\| 0/.test(comp),
    "参数名是 cid，取不到时是 0（不是 NaN——NaN 会一路传进 getElementById）");
ok(/locatedRef\.current === cid/.test(comp),
    '记的是"定位过哪个 cid"而不是布尔（同页再点另一条通知要能重新定位）');
ok(/document\.getElementById\(`c-\$\{cid\}`\)/.test(comp), '锚点选择器与行上的 id 同源');
ok(comp.includes('id={`c-${c.id}`}'), '每一行都带 #c-<id> 锚点');
ok(/scrollIntoView\(\{ block: 'center', behavior: 'auto' \}\)/.test(comp),
    '**瞬时**滚动（平滑滚动会被本页挂载时的 scrollToTop 顶掉）');
ok(comp.includes("el.classList.add('comment-hit')"), '加高亮类');
ok(/if \(!el\) return/.test(comp), '找不到那一条就安静兜底（页面已经打开了，不弹提示）');
ok(comp.includes('ResizeObserver'), '短窗口 ResizeObserver 防上方异步排版偏移');
const sass = read('frontend/src/components/CommentSection/index.sass');
ok(/scroll-margin-top:\s*84px/.test(sass), '评论锚点保留 84px 顶部留白避开顶栏');
ok(/&\.comment-hit\s*\n\s*animation: commentHit/.test(sass), '高亮类有对应动画');
ok(/@keyframes commentHit/.test(sass), '动画关键帧在同一份样式里（不散落到别处）');

console.log(`\ncomment-render: ${passed} 通过, ${failed} 失败`);
process.exit(failed ? 1 : 0);
