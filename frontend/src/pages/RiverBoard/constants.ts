export const DEMO_MESSAGES = [
    "愿所有等待，终将迎来相逢。",
    "把今晚的月色，寄给远方的你。",
    "愿你走过的路，都开成了花。",
    "祝我爱的人和爱我的人，平安喜乐。",
    "愿你历尽千帆，归来仍是少年。",
    "想攒够温柔，洒给明天的自己。",
    "月亮不睡我不睡，把烦恼都丢进河里。",
    "愿世间美好，都与你我不期而遇。",
    "此时莺飞草长，爱的人正在路上。",
    "愿你三冬暖，愿你春不寒。",
    "别再熬夜赶工了，早点睡吧。",
    "希望某一天的灯下，见到想见的人。",
    "河灯会飘向远方，心事请留在这里。",
    "愿今年的愿望，明年还能在河里捞得到。",
    "把难过留在此刻的河面上，天亮就出发。",
    "愿你所求皆如愿，所行化坦途。",
];

export const CATS = ["愿", "寄", "忆", "诉"];

export const catOf = (s: string) => {
    let h = 5381;
    for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) >>> 0;
    return CATS[h % CATS.length];
};

export const CAT_INFO: Record<string, { name: string; desc: string }> = {
    愿: { name: "心灯祈愿", desc: "长愿灯花照此身，人间万事俱成真。" },
    寄: { name: "尺素传情", desc: "欲寄彩笺兼尺素，灯影长流知我意。" },
    忆: { name: "旧梦拾光", desc: "故人往事随波去，一盏河灯一梦回。" },
    诉: { name: "临灯自语", desc: "此心幽处无人解，且付清波与灯听。" },
};

export const LAMP_NAMES = ["莲花灯", "八角灯", "圆笼灯"];
export const USER_LANTERN_BASE = 10000;

export const shortTime = (d: Date) => {
    const p = (n: number) => String(n).padStart(2, "0");
    return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
};

export type AlbumItem = {
    id: number;
    v: number;
    cat: string;
    author: string;
    msg: string;
    time: string;
    mine: boolean;
    approved: number;
    reason?: string | null;
};

export type Wish = {
    id: number;
    v: number;
    msg: string;
    cat: string;
    author?: string;
    time?: string;
    talkKey?: number;
    mine?: boolean;
    approved?: number;
    reason?: string | null;
};

export interface LanternMeta {
    id: number;
    v: number;
    u: number;
    d: number;
    w: number;
    sway: number;
    oX: number;
    oY: number;
    _dq?: number;
    _pe?: string;
}
