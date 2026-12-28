import { readFileSync } from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import * as sass from 'sass';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..');
const SASS_FILE = path.join(root, 'src/frontHome/Content/ReadArticle/index.sass');
const TSX_FILE = path.join(root, 'src/frontHome/Content/ReadArticle/index.tsx');

let pass = 0, fail = 0;
const ok = (cond, name, detail) => {
    if (cond) { pass++; console.log('  ✓ ' + name); }
    else { fail++; console.log('  ✗ FAIL: ' + name + (detail !== undefined ? '  → ' + JSON.stringify(detail) : '')); }
};

let css = '';
try {
    css = sass.compile(SASS_FILE).css.toString();
} catch (e) {
    console.error('  ✗ FAIL: sass 编译失败 → ' + e.message);
    process.exit(1);
}

// selector → 声明块。sass 会把 `.a, .b { … }` 原样输出成一条**逗号组**，所以每条规则
// 同时登记"整组"与"拆开的每一支"，`decl('… .readViews', …)` 才查得到。
const rules = new Map();
const order = [];
for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const group = m[1].trim();
    order.push(group);
    for (const sel of group.split(',').map((s) => s.trim())) {
        rules.set(sel, (rules.get(sel) || '') + ';' + m[2]);
    }
}
const decl = (sel, prop, value) => {
    const body = rules.get(sel);
    if (body === undefined) return { found: false, why: '选择器不在编译产物里' };
    const m = body.match(new RegExp('(?:^|;)\\s*' + prop + '\\s*:\\s*([^;]+)', 'i'));
    if (!m) return { found: false, why: prop + ' 不在这个选择器下' };
    return { found: true, value: m[1].trim(), match: m[1].trim() === value };
};
/** 这一支在源码顺序里的位置（同特异性时靠源码顺序决出胜负，见 ⑧） */
const posOf = (sel) => {
    for (let i = 0; i < order.length; i++) {
        if (order[i].split(',').map((s) => s.trim()).includes(sel)) return i;
    }
    return -1;
};

const INFO = '.readContainer .readCover .readInfo';
const CLUSTER = INFO + ' .readStats';
const STAT = INFO + ' .readStat';
const FAV = INFO + ' .readFavBtn';
const LIKE = INFO + ' .readLikeBtn';
const VIEWS = INFO + ' .readViews';
const COMMENTS = INFO + ' .readComments';
const LABEL = INFO + ' .readFavLabel';
/** 簇里的每一支（几何唯一性判据的作用域，见 ③） */
const CLUSTER_MEMBERS = [STAT, FAV, LIKE, VIEWS, COMMENTS];

console.log('\n① 整簇：住一个 wrapper、桌面单行四件等高');
{
    ok(decl(CLUSTER, 'display', 'grid').found, '  四件同簇（display: grid）');
    ok(decl(CLUSTER, 'grid-template-columns', 'repeat(4, auto)').found,
        '  桌面四件同行等高排布（repeat(4, auto)）');
    const g = decl(CLUSTER, 'gap', '6px');
    ok(g.found && g.match, '  四件之间固定 6px（不再是"各簇自带 margin"那种间接间距）', g);
    ok(!decl(CLUSTER, 'margin-top', '6px').found, '  竖排那一版的 margin-top: 6px 已撤');
    ok(decl(CLUSTER, 'min-width', '0').found, '  min-width: 0（内容不许把格子顶宽）');
}

console.log('\n② 四件共用一份几何（.readStat）');
{
    const want = [
        ['height', '30px'],
        ['padding', '0 10px'],
        ['font-size', '13px'],
        ['line-height', '1'],
        ['border', '1px solid rgba(255, 241, 235, 0.55)'],
        ['border-radius', '999px'],
        ['display', 'inline-flex'],
        ['align-items', 'center'],
        ['justify-content', 'center'],
        ['gap', '4px'],
        ['white-space', 'nowrap'],
    ];
    for (const [prop, value] of want) {
        const r = decl(STAT, prop, value);
        ok(r.found && r.match, `${prop}: ${value}`, r);
    }
    // 高度**写死**而不是 padding+line-height 凑出来——那正是"大小不一"的成因
    ok(decl(STAT, 'height', '30px').found && !decl(STAT, 'min-height', '30px').found,
        '  高度是定值 height（不是 min-height：内容一变又会被撑开）');
}

console.log('\n③ 「大小不一」的回归锁：几何只许声明一次');
{
    // 这条是核心判据。`.readFavBtn` / `.readViews` / `.readLikeBtn`
    // 各自声明 height/padding/font-size/border（值各不相同）⇒ 三件永远对不齐。
    // 判据：在簇的这四支里，这几条属性只许出现在 `.readStat` 一处。
    const GEOM = ['height', 'padding', 'font-size', 'border', 'border-radius', 'line-height'];
    for (const prop of GEOM) {
        const holders = CLUSTER_MEMBERS.filter((sel) => {
            const body = rules.get(sel);
            return body !== undefined && new RegExp('(?:^|;)\\s*' + prop + '\\s*:', 'i').test(body);
        });
        ok(holders.length === 1 && holders[0] === STAT,
            `${prop} 只在 ${STAT.split(' ').pop()} 上声明（别处再写一次就又是几套尺寸）`, holders);
    }
    // 两个按钮只该多出"能点"这件事
    for (const [sel, name] of [[FAV, '收藏'], [LIKE, '点赞']]) {
        const body = rules.get(sel) || '';
        ok(/cursor\s*:\s*pointer/.test(body), `${name}按钮有 cursor: pointer`);
        ok(/transition/.test(body), `  ${name}按钮有 transition`);
        ok(!/display|flex-direction|writing-mode/.test(body),
            `  ${name}按钮不再自带布局（display/方向都不该在这里）`, body.slice(0, 60));
    }
    // 2×2 走的是**整簇的 `grid-template-columns`**，不是给每一件挪位置（`grid-area` /
    // `order` 都不该出现）：DOM 顺序即阅读顺序，位置完全由那两条列宽决定。
    const sassSrc = readFileSync(SASS_FILE, 'utf8');
    const clusterBlock = sassSrc.slice(sassSrc.indexOf('.readStats'), sassSrc.indexOf('.readDescription'));
    ok(!/writing-mode|text-orientation/.test(clusterBlock),
        '  不是 writing-mode 那套竖排（字仍是横的，竖的只是排列方向）', clusterBlock.length);
    ok(/grid-template-columns:\s*repeat\(4, auto\)/.test(clusterBlock), '  四件单行排布落在整簇上（grid-template-columns）');
    // ⚠️ `order` 前面必须带边界：`border:` 里也含 "order:"（这条第一次写就踩了）
    ok(!/grid-area|grid-column|(?:^|[\s;])order\s*:/.test(clusterBlock),
        '  没有逐件挪位置（顺序 = DOM 顺序）');
    ok(!/readFavWrap|readLikeWrap/.test(sassSrc), '  旧的两个 wrapper（.readFavWrap / .readLikeWrap）已拆掉');
}

console.log('\n④ 定宽：文案与数字都不许让整簇跟着挪');
{
    // 「收藏」两字 / 「已收藏」三字 —— 不定宽的话点一下这一件就宽 13px，后面两件整排推移
    const l = decl(LABEL, 'min-width', '3em');
    ok(l.found && l.match, LABEL + ' 有 min-width: 3em（收藏 ⇄ 已收藏 同宽）', l);
    ok(decl(LABEL, 'text-align', 'center').found, '  居中');
    for (const num of ['readViewsNum', 'readLikeNum', 'readCommentNum']) {
        // 4ch（不是 3ch）：999→1000 那一步在 3ch 下会横移 16px，详见 sass 里那段注释
        const n = decl(INFO + ' .' + num, 'min-width', '4ch');
        ok(n.found && n.match, `.${num} 有 min-width: 4ch（读数跨过 9999 才变宽）`, n);
    }
    // 缩进陷阱：`.readFavLabel` 只许挂在它该在的那条链上
    const withLabel = [...rules.keys()].filter((s) => s.includes('readFavLabel'));
    ok(withLabel.length === 1, '编译产物里只有一条规则提到 readFavLabel', withLabel);
    ok(withLabel[0] === LABEL, '  且选择器链完整（少一级/多一级都说明缩进错了）', withLabel[0]);
    ok(!rules.has('.readFavLabel'), '  没有挂在顶层的 .readFavLabel（缩进少了）');
    ok(!rules.has(STAT + ' .readFavLabel'), '  没有跳过簇直接挂 .readStat（缩进多/少一级）');
}

console.log('\n⑤ 三态色与描边一字未改（这批只动几何）');
{
    const f = decl(FAV + '.isFaved', 'background', '#ffcc7c');
    ok(f.found && f.match, '已收藏：河灯金 #ffcc7c 实心', f);
    ok(decl(FAV + '.isFaved', 'color', '#1c2754').found, '  深蓝字（#1c2754）');
    const b = decl(STAT, 'border', '1px solid rgba(255, 241, 235, 0.55)');
    ok(b.found, '未选中态：浅色描边在 .readStat 上（四件同一条）', b);
    const k = decl(LIKE + '.isLiked', 'background', '#ffb3c6');
    ok(k.found && k.match, '已点赞：暖粉 #ffb3c6（与收藏的金区分开）', k);
    ok(decl(VIEWS, 'color', 'rgba(255, 241, 235, 0.85)').found, '浏览是读数不是按钮：字色更淡一档');
    ok(rules.get(FAV + ':hover') !== undefined && rules.get(LIKE + ':hover') !== undefined,
        '两个按钮的 hover 规则都在');
    ok(rules.get(FAV + ':disabled') !== undefined && rules.get(LIKE + ':disabled') !== undefined,
        '两个按钮的 disabled 规则都在（提交中会有）');
    ok(rules.get(VIEWS + ':hover') === undefined, '浏览没有 hover（它不可点）');
}

console.log('\n⑥ 源码契约：四件是真的同一个簇的四个孩子');
{
    const tsx = readFileSync(TSX_FILE, 'utf8');
    ok(/className="readStats"/.test(tsx), 'index.tsx 里挂了 readStats（整簇的 wrapper）');
    // 每一件都必须同时带 readStat 与自己的那一支 —— 只写自己的类名 = 几何全丢
    const four = [
        /className=\{`readStat readFavBtn\$\{[^`]*\}`\}/,
        /className="readStat readViews"/,
        /className=\{`readStat readLikeBtn\$\{[^`]*\}`\}/,
        /className="readStat readComments"/,
    ];
    for (const re of four) ok(re.test(tsx), `  四件之一：${re.source.slice(11, 40)}…`);
    // 反向：恰好四处。前置断言排除注释里的 `` `.readStat` `` 写法（带点的是引用不是挂载）；
    // 模板串里的 `` className={`readStat …`} `` 前面是反引号，**不能**排除掉
    const hits = tsx.match(/(?<![.\w])readStat\b(?!s)/g) || [];
    ok(hits.length === 4, '  恰好四处挂 readStat（多一处就是有第五件偷偷混进来）', hits);
    ok(!/readFavWrap|readLikeWrap/.test(tsx), '  旧的 .readFavWrap / .readLikeWrap 已从 tsx 拆掉');
    ok(/\{faved\s*\?\s*<StarIcon size=\{14\} \/>\s*:\s*<StarOutlineIcon size=\{14\} \/>\}/.test(tsx),
        '收藏图标走 NoteStatIcons（选中实心星 / 未选中描边星，14px）');
    ok(!/(['"`])[★☆♥♡]\1/.test(tsx), '  不再有 ★☆♥♡ 这类文本字形（注释里的考古引用不算）');
    for (const name of ['StarIcon', 'StarOutlineIcon', 'HeartIcon', 'HeartOutlineIcon', 'EyeIcon']) {
        ok(tsx.includes(name), `  tsx 引了 ${name}`);
    }
    const iconsSrc = readFileSync(path.join(root, 'src/components/NoteStatIcons/index.tsx'), 'utf8');
    ok(/export const StarOutlineIcon/.test(iconsSrc) && /export const HeartOutlineIcon/.test(iconsSrc),
        'NoteStatIcons 里那两个描边件真的导出着');
    // 类名对不上是这类改动最哑的失败：sass 写了、tsx 没挂，页面上不动声色
    const sassSrc = readFileSync(SASS_FILE, 'utf8');
    for (const cls of ['readStats', 'readStat', 'readFavLabel', 'readViews', 'readComments',
                       'readLikeNum', 'readCommentNum']) {
        ok(sassSrc.includes(cls) && tsx.includes(cls), `  类名 ${cls} 两份文件都有（sass 写了、tsx 挂上了）`);
    }
}

console.log('\n⑦ 两层居中头栏：完整标题独占首行，作者与统计居次行');
{
    ok(decl(INFO, 'display', 'flex').found && decl(INFO, 'flex-direction', 'column').found,
        '`.readInfo` 为两层竖排（标题独占整行，避免长标题被两侧轨道挤压截断）');
    ok(decl(INFO + ' .readMetaBar', 'justify-content', 'space-between').found,
        '  次行 `.readMetaBar` 左右分布作者信息与统计胶囊');
    ok(decl(INFO + ' .readAuthor', 'min-width', '0').found, '左区 `min-width: 0`');
    const AUTHOR = INFO + ' .readAuthor';
    const nm = decl(AUTHOR + ' .readAuthorName', 'text-overflow', 'ellipsis');
    ok(nm.found && nm.match, '  长昵称在 `.readAuthorName` 上截断', nm);
    ok(decl(AUTHOR + ' .readAuthorName', 'white-space', 'nowrap').found, '  名字不折行');
    ok(decl(AUTHOR + ' .readAuthorRow .frontAvatar', 'flex', '0 0 auto').found,
        '  头像 `flex: 0 0 auto`');
    ok(decl(AUTHOR + ' .readTimes', 'font-size', '12px').found, '  时间字号 12px');
    ok(decl(INFO + ' .readMain', 'min-width', '0').found, '标题区 `min-width: 0`');
    const ta = decl(INFO + ' .readMain h1', 'text-align', 'center');
    ok(ta.found && ta.match, '  ★标题居中', ta);
    ok(!decl(INFO + ' .readMain h1', '-webkit-line-clamp', '2').found,
        '  ★标题不截断（无 -webkit-line-clamp，完整展示长标题）');
    const deadH3 = [...rules.keys()].filter((s) => s.startsWith(INFO) && /\bh3$/.test(s));
    ok(deadH3.length === 0, '  没有残留的 h3 死规则', deadH3);
    const tsx = readFileSync(TSX_FILE, 'utf8');
    ok(/className="readAuthor"/.test(tsx) && /className="readMain"/.test(tsx) && /className="readMetaBar"/.test(tsx),
        'index.tsx 里挂上了 readMain / readMetaBar / readAuthor 类名');
    ok(/<div className="readMain">\s*<h1>/.test(tsx), '  首行中区只放完整标题');
    ok(!/<h3>/.test(tsx), '  tsx 里不再渲染 <h3>');
    ok(/<span className="readAuthorName">\{who\.name\}<\/span>/.test(tsx),
        '作者名包在 `.readAuthorName` 里');
    ok(/\{tr\("发布于"\)\} \{dayjs\(article\?\.createTime\)\.format\("YYYY-MM-DD"\)\}/.test(tsx)
       && /\{tr\("更新于"\)\} \{dayjs\(article\?\.updateTime\)\.format\("YYYY-MM-DD"\)\}/.test(tsx),
        '两个时间分别取自 createTime / updateTime');
    ok(/<div className="readStats">/.test(tsx), '  统计簇存在');
}

console.log('\n⑧ 源码顺序：`.readStat` 必须排在它的覆盖者之前');
{
    // `.readViews` / `.readComments` 只改字色、两个按钮只加交互态，但**特异性与
    // `.readStat` 完全相同**（都是 0,4,0）⇒ 谁在后谁赢。顺序写反的话那几件会退回
    // 默认字色/失去 hover 背景。
    const iStat = posOf(STAT);
    ok(iStat >= 0, `.readStat 在编译产物里（顺序判据的前提）`, iStat);
    for (const [sel, why] of [[VIEWS, '读数那一件的字色要能覆盖 .readStat'],
                              [COMMENTS, '讨论数那一件同理，它也只是读数、不给"能点"的外观'],
                              [FAV, '按钮的 cursor/hover 要能覆盖 .readStat'],
                              [LIKE, '同上']]) {
        const i = posOf(sel);
        ok(i > iStat, `${sel.split(' ').pop()} 排在 .readStat 之后（${why}）`, { iStat, i });
    }
}

console.log(`\n${fail === 0 ? '全部通过' : `失败 ${fail} 项`}（通过 ${pass}）`);
process.exit(fail === 0 ? 0 : 1);
