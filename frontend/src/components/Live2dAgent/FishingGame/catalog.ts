export type CatchRarity = 'common' | 'rare' | 'epic' | 'legendary' | 'trash';

export type CatchId =
    | 'sardine'
    | 'mackerel'
    | 'salmon'
    | 'koi'
    | 'golden_tuna'
    | 'boot'
    | 'can'
    | 'sign_404';

export interface CatchItem {
    id: CatchId;
    name: string;
    enName: string;
    rarity: CatchRarity;
    weight: number;
    isTrash: boolean;
    bodyColor: string;
    accentColor: string;
    scale: number;
    catLine: string;
    enCatLine: string;
    flavor: string;
    enFlavor: string;
}

export interface FishingDex {
    stolenTotal: number;
    trashTotal: number;
    counts: Partial<Record<CatchId, number>>;
    lastCatchId?: CatchId;
    lastCaughtAt?: number;
}

export const FISHING_DEX_STORAGE_KEY = 'saudade_fishing_dex_v1';

export const CATCH_CATALOG: readonly CatchItem[] = [
    {
        id: 'sardine',
        name: '银背小鱼',
        enName: 'Silver Sardine',
        rarity: 'common',
        weight: 30,
        isTrash: false,
        bodyColor: '#6ea8e5',
        accentColor: '#dceeff',
        scale: 0.9,
        catLine: '咔嚓！这条小鱼干先归本喵啦～',
        enCatLine: 'Mine! Fresh silver snack for Lingyue~',
        flavor: '泠月喵最爱的下午茶零嘴，一口一条。',
        enFlavor: 'Lingyue’s favorite bite-sized afternoon treat.',
    },
    {
        id: 'mackerel',
        name: '秋刀鱼',
        enName: 'Pacific Saury',
        rarity: 'common',
        weight: 24,
        isTrash: false,
        bodyColor: '#4c7fb8',
        accentColor: '#c4e3ff',
        scale: 1.08,
        catLine: '嘿嘿，秋刀鱼的滋味猫最懂喵！',
        enCatLine: 'Hehe, nothing beats a sleek saury, nya!',
        flavor: '银光闪闪的细长好鱼，最适合配着夕阳偷吃。',
        enFlavor: 'Sleek, glossy, and impossibly tempting to a cat.',
    },
    {
        id: 'salmon',
        name: '胖三文鱼',
        enName: 'Chubby Salmon',
        rarity: 'rare',
        weight: 16,
        isTrash: false,
        bodyColor: '#f08265',
        accentColor: '#ffd4c2',
        scale: 1.18,
        catLine: '哇塞好肥一条三文鱼！本喵抱走咯～',
        enCatLine: 'Whoa, such a chubby salmon! Yoink~',
        flavor: '沉甸甸的橘色大鱼，让猫耳瞬间竖得笔直。',
        enFlavor: 'Plump orange catch that makes cat ears perk straight up.',
    },
    {
        id: 'koi',
        name: '绯红锦鲤',
        enName: 'Crimson Koi',
        rarity: 'epic',
        weight: 10,
        isTrash: false,
        bodyColor: '#f2554a',
        accentColor: '#fff5e6',
        scale: 1.24,
        catLine: '抓到好运锦鲤啦！主人今天也会欧气满满喵！',
        enCatLine: 'Lucky crimson koi! Good fortune for you today, nya!',
        flavor: '红白花纹自带柔光，传说被猫叼过好运翻倍。',
        enFlavor: 'Red-and-white patterns shimmering with double luck.',
    },
    {
        id: 'golden_tuna',
        name: '黄金金枪鱼',
        enName: 'Golden Tuna',
        rarity: 'legendary',
        weight: 5,
        isTrash: false,
        bodyColor: '#f5b82e',
        accentColor: '#fff4b8',
        scale: 1.38,
        catLine: '传说级黄金金枪鱼！！本喵宣布这是年度最佳战利品！',
        enCatLine: 'LEGENDARY GOLDEN TUNA!! Best catch of the year, nya!!',
        flavor: '浑身散发星光的梦幻大鱼，猫生巅峰不过如此。',
        enFlavor: 'A mythical sparkling catch—peak feline glory.',
    },
    {
        id: 'boot',
        name: '旧皮靴',
        enName: 'Soggy Old Boot',
        rarity: 'trash',
        weight: 7,
        isTrash: true,
        bodyColor: '#7a543c',
        accentColor: '#4c3324',
        scale: 1.0,
        catLine: '呸呸呸！怎么钓上来一只湿漉漉的旧皮靴喵！',
        enCatLine: 'Bleh! Why did you reel up a soggy old boot, nya?!',
        flavor: '不知道哪位访客落进池塘的靴子，猫绝对不啃。',
        enFlavor: 'Definitely not edible. Instant airplane-ears trigger.',
    },
    {
        id: 'can',
        name: '空易拉罐',
        enName: 'Crushed Soda Can',
        rarity: 'trash',
        weight: 5,
        isTrash: true,
        bodyColor: '#d9667a',
        accentColor: '#e8eef5',
        scale: 0.92,
        catLine: '当啷！这是空的易拉罐，又不能吃喵！',
        enCatLine: 'Clank! An empty soda can—you can’t trick this cat!',
        flavor: '叮铃哐啷滚了一地，环保起见还是收好吧。',
        enFlavor: 'Rattles loudly when kicked away by an offended catgirl.',
    },
    {
        id: 'sign_404',
        name: '404 漂流路牌',
        enName: 'Drifting 404 Sign',
        rarity: 'trash',
        weight: 3,
        isTrash: true,
        bodyColor: '#6f6587',
        accentColor: '#f5eefc',
        scale: 1.06,
        catLine: '呜哇！怎么把 404 路牌从水底钓出来了喵！',
        enCatLine: 'Ack! A lost 404 signpost from the deep, nya?!',
        flavor: '连迷路的页面路牌都沉到池底了，快扔回回收站。',
        enFlavor: 'Even missing-page signposts wash up in this pond.',
    },
] as const;

export const RARITY_META: Record<CatchRarity, {label: string; enLabel: string; color: string}> = {
    common: {label: '常见', enLabel: 'Common', color: '#5c93c7'},
    rare: {label: '稀有', enLabel: 'Rare', color: '#e67658'},
    epic: {label: '史诗', enLabel: 'Epic', color: '#c44fb0'},
    legendary: {label: '传说', enLabel: 'Legendary', color: '#d99116'},
    trash: {label: '整蛊', enLabel: 'Junk', color: '#847a8e'},
};

export const STALK_LINES = {
    aim: ['鱼竿拿好啦！点一下水面就能抛竿喵～', '快抛竿快抛竿，本喵已经准备好抢…帮忙看了！'],
    waiting: ['盯——浮漂动了没有喵…', '屏住呼吸…尾巴不许乱晃…', '水面下面好像有大鱼游过去了喵！'],
    biting: ['咬钩了！！快点屏幕提竿喵！！', '浮漂沉下去了！快拉竿快拉竿！'],
    miss: ['慢了一拍鱼溜走啦…再抛一竿喵！', '呜，差点就能扑到了，再来一次！'],
} as const;

export const EN_STALK_LINES = {
    aim: ['Rod ready! Click the water to cast, nya~', 'Cast away! Totally not planning to snatch your fish…'],
    waiting: ['Staring intently… any nibbles yet, nya?', 'Hold still… tail stop twitching…', 'Something shiny swam past down there!'],
    biting: ['BITE!! Click now to reel it in, nya!!', 'The bobber went under! Pull up!'],
    miss: ['Too slow—it slipped away! Cast again, nya~', 'Aww, I was about to pounce! One more cast!'],
} as const;

export function emptyDex(): FishingDex {
    return {stolenTotal: 0, trashTotal: 0, counts: {}};
}

export function loadFishingDex(): FishingDex {
    try {
        const raw = localStorage.getItem(FISHING_DEX_STORAGE_KEY);
        if (!raw) return emptyDex();
        const parsed = JSON.parse(raw) as Partial<FishingDex>;
        const counts: Partial<Record<CatchId, number>> = {};
        if (parsed.counts && typeof parsed.counts === 'object') {
            for (const item of CATCH_CATALOG) {
                const value = Number((parsed.counts as Record<string, unknown>)[item.id]);
                if (Number.isFinite(value) && value > 0) counts[item.id] = Math.floor(value);
            }
        }
        return {
            stolenTotal: Number.isFinite(parsed.stolenTotal) ? Math.max(0, Math.floor(Number(parsed.stolenTotal))) : 0,
            trashTotal: Number.isFinite(parsed.trashTotal) ? Math.max(0, Math.floor(Number(parsed.trashTotal))) : 0,
            counts,
            lastCatchId: CATCH_CATALOG.some(c => c.id === parsed.lastCatchId) ? parsed.lastCatchId : undefined,
            lastCaughtAt: Number.isFinite(parsed.lastCaughtAt) ? Number(parsed.lastCaughtAt) : undefined,
        };
    } catch {
        return emptyDex();
    }
}

export function saveFishingDex(dex: FishingDex): void {
    try {
        localStorage.setItem(FISHING_DEX_STORAGE_KEY, JSON.stringify(dex));
    } catch {
        /* Private browsing can deny storage. */
    }
    try {
        (window as Window & {__saudadeFishingStats?: FishingDex}).__saudadeFishingStats = dex;
    } catch {
        /* ignore */
    }
}

export function recordCatch(dex: FishingDex, item: CatchItem, now = Date.now()): FishingDex {
    const nextCounts: Partial<Record<CatchId, number>> = {
        ...dex.counts,
        [item.id]: (dex.counts[item.id] ?? 0) + 1,
    };
    return {
        stolenTotal: dex.stolenTotal + (item.isTrash ? 0 : 1),
        trashTotal: dex.trashTotal + (item.isTrash ? 1 : 0),
        counts: nextCounts,
        lastCatchId: item.id,
        lastCaughtAt: now,
    };
}

export function getUnlockedCount(dex: FishingDex): number {
    return CATCH_CATALOG.filter(item => (dex.counts[item.id] ?? 0) > 0).length;
}

export function rollCatch(random: () => number = Math.random): CatchItem {
    const total = CATCH_CATALOG.reduce((sum, item) => sum + item.weight, 0);
    let cursor = Math.max(0, Math.min(0.999999, random())) * total;
    for (const item of CATCH_CATALOG) {
        cursor -= item.weight;
        if (cursor <= 0) return item;
    }
    return CATCH_CATALOG[0];
}

export function pickLine(lines: readonly string[], random: () => number = Math.random): string {
    return lines[Math.floor(Math.max(0, Math.min(0.999999, random())) * lines.length)] ?? lines[0];
}
