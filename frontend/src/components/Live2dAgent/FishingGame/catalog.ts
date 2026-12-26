export type CatchRarity = 'common' | 'rare' | 'epic' | 'legendary' | 'special' | 'trash' | 'empty';

export type FishId = 'sardine' | 'mackerel' | 'salmon' | 'koi' | 'golden_tuna';
export type TrashId = 'boot' | 'can' | 'sign_404';
export type CatchId = FishId | 'crab' | TrashId;
export type RollableCatchId = CatchId | 'empty';
export type Direction = 'up' | 'down' | 'left' | 'right';
export type CatchOutcome = 'stolen' | 'escaped_to_user' | 'crab_revenge' | 'trash' | 'empty';

export interface CatchItem {
    id: RollableCatchId;
    name: string;
    enName: string;
    rarity: CatchRarity;
    weight: number;
    kind: 'fish' | 'crab' | 'trash' | 'empty';
    qteLength: number;
    qteWindowMs: number;
    bodyColor: string;
    accentColor: string;
    scale: number;
    catLine: string;
    enCatLine: string;
    missLine: string;
    enMissLine: string;
    flavor: string;
    enFlavor: string;
}

export interface FishingStateData {
    inventoryTotal: number;
    stolenTotal: number;
    lifetimeStolen: number;
    crabPinches: number;
    trashTotal: number;
    inventoryCounts: Partial<Record<FishId, number>>;
    stolenCounts: Partial<Record<FishId, number>>;
    discoveredIds: CatchId[];
    lastCatchId?: CatchId;
    dailyCatches?: number;
    dailyLimit?: number;
    baitCount: number;
    baitCap: number;
    baitRefreshedDate?: string;
}

export const FISHING_DEX_STORAGE_KEY = 'saudade_fishing_dex_v2';
export const DAILY_BAIT_REFRESH = 20;
export const MAX_BAIT_CAP = 25;
export const DIRECTIONS: readonly Direction[] = ['up', 'down', 'left', 'right'];
export const FISH_IDS: readonly FishId[] = ['sardine', 'mackerel', 'salmon', 'koi', 'golden_tuna'];
export const CAT_MISS_PROBABILITY = 0.1;

export const CATCH_CATALOG: readonly CatchItem[] = [
    {
        id: 'sardine',
        name: '银背小鱼',
        enName: 'Silver Sardine',
        rarity: 'common',
        weight: 24,
        kind: 'fish',
        qteLength: 3,
        qteWindowMs: 5600,
        bodyColor: '#6ea8e5',
        accentColor: '#dceeff',
        scale: 0.92,
        catLine: '咔嚓！这条银背小鱼先归本喵啦～',
        enCatLine: 'Mine! Fresh silver sardine for Lingyue~',
        missLine: '哎呀爪子一滑扑空了！这条小鱼算主人的喵…',
        enMissLine: 'Whoa, slipped! Guess this sardine is yours, nya…',
        flavor: '泠月喵最爱的下午茶零嘴，银光闪闪一口一条。',
        enFlavor: 'Lingyue’s favorite bite-sized silver snack.',
    },
    {
        id: 'mackerel',
        name: '秋刀鱼',
        enName: 'Pacific Saury',
        rarity: 'common',
        weight: 19,
        kind: 'fish',
        qteLength: 4,
        qteWindowMs: 7200,
        bodyColor: '#3f76b5',
        accentColor: '#c9e8ff',
        scale: 1.08,
        catLine: '嘿嘿，秋刀鱼的滋味猫最懂喵！',
        enCatLine: 'Hehe, nothing beats a sleek saury, nya!',
        missLine: '呜哇太滑溜没叼住！秋刀鱼落进主人鱼篓了喵！',
        enMissLine: 'Too slippery! The saury landed right in your basket!',
        flavor: '背脊泛青的细长好鱼，最适合配着夕阳偷吃。',
        enFlavor: 'Sleek, glossy, and impossibly tempting to a cat.',
    },
    {
        id: 'salmon',
        name: '胖三文鱼',
        enName: 'Chubby Salmon',
        rarity: 'rare',
        weight: 14,
        kind: 'fish',
        qteLength: 4,
        qteWindowMs: 7200,
        bodyColor: '#ef7b5c',
        accentColor: '#ffe0d0',
        scale: 1.18,
        catLine: '哇塞好肥一条三文鱼！本喵叼走咯～',
        enCatLine: 'Whoa, such a chubby salmon! Yoink~',
        missLine: '好重没扑稳！肥三文鱼居然被主人保住了喵！',
        enMissLine: 'Too heavy to snatch! You kept the chubby salmon!',
        flavor: '橘红肉嘟嘟的肥美大鱼，让猫耳瞬间竖得笔直。',
        enFlavor: 'Plump orange catch that makes cat ears perk straight up.',
    },
    {
        id: 'koi',
        name: '绯红锦鲤',
        enName: 'Crimson Koi',
        rarity: 'epic',
        weight: 9,
        kind: 'fish',
        qteLength: 5,
        qteWindowMs: 8800,
        bodyColor: '#eb4b42',
        accentColor: '#fff6ea',
        scale: 1.24,
        catLine: '抓到好运锦鲤啦！本喵帮主人保管欧气喵！',
        enCatLine: 'Lucky crimson koi! I will guard your luck, nya!',
        missLine: '锦鲤一个神龙摆尾躲开了！主人欧气爆棚喵！',
        enMissLine: 'The lucky koi dodged my pounce! Pure luck!',
        flavor: '红白花纹飘逸灵动，传说被猫追过好运翻倍。',
        enFlavor: 'Red-and-white patterns shimmering with double luck.',
    },
    {
        id: 'golden_tuna',
        name: '黄金金枪鱼',
        enName: 'Golden Tuna',
        rarity: 'legendary',
        weight: 4,
        kind: 'fish',
        qteLength: 5,
        qteWindowMs: 8800,
        bodyColor: '#f5b82e',
        accentColor: '#fff6bd',
        scale: 1.34,
        catLine: '传说级黄金金枪鱼！！本喵宣布这是年度最佳战利品！',
        enCatLine: 'LEGENDARY GOLDEN TUNA!! Peak feline glory, nya!!',
        missLine: '呜哇！！黄金金枪鱼太耀眼晃花猫眼啦！归主人了！',
        enMissLine: 'Too dazzling!! I missed the Legendary Golden Tuna!',
        flavor: '浑身散发金色星光的梦幻大鱼，钓手梦寐以求的传说。',
        enFlavor: 'A mythical sparkling catch coveted by every angler.',
    },
    {
        id: 'crab',
        name: '霸道大螃蟹',
        enName: 'Pinchy Red Crab',
        rarity: 'special',
        weight: 5,
        kind: 'crab',
        qteLength: 4,
        qteWindowMs: 7200,
        bodyColor: '#e04238',
        accentColor: '#ff9d7a',
        scale: 1.28,
        catLine: '呜哇好痛痛痛！！大螃蟹快松钳子啦！！呜呜呜…',
        enCatLine: 'OUCH OUCH!! Let go of my lip, mean crab!! Waaah…',
        missLine: '呜哇好痛痛痛！！大螃蟹快松钳子啦！！',
        enMissLine: 'OUCH OUCH!! Let go of my lip, mean crab!!',
        flavor: '挥舞大钳子的池塘霸王，专治嘴馋偷鱼的小猫娘，被夹哭会掉出私房鱼！',
        enFlavor: 'Pinches greedy catgirls on the lip, shaking loose 0–3 stolen fish!',
    },
    {
        id: 'boot',
        name: '旧皮靴',
        enName: 'Soggy Old Boot',
        rarity: 'trash',
        weight: 5,
        kind: 'trash',
        qteLength: 3,
        qteWindowMs: 5600,
        bodyColor: '#7a543c',
        accentColor: '#4c3324',
        scale: 1.0,
        catLine: '呸呸呸！怎么钓上来一只湿漉漉的旧皮靴喵！',
        enCatLine: 'Bleh! Why did you reel up a soggy old boot, nya?!',
        missLine: '呸呸呸！旧皮靴才不要喵！',
        enMissLine: 'Bleh! Keep that soggy boot away!',
        flavor: '不知道哪位访客落进池塘的靴子，猫绝对不啃。',
        enFlavor: 'Definitely not edible. Instant airplane-ears trigger.',
    },
    {
        id: 'can',
        name: '空易拉罐',
        enName: 'Crushed Soda Can',
        rarity: 'trash',
        weight: 5,
        kind: 'trash',
        qteLength: 3,
        qteWindowMs: 5600,
        bodyColor: '#d9667a',
        accentColor: '#e8eef5',
        scale: 0.94,
        catLine: '当啷！这是空的易拉罐，又不能吃喵！',
        enCatLine: 'Clank! An empty soda can—you can’t trick this cat!',
        missLine: '当啷！空易拉罐滚一边去喵！',
        enMissLine: 'Clank! Empty soda can!',
        flavor: '叮铃哐啷滚了一地，环保起见还是收好吧。',
        enFlavor: 'Rattles loudly when kicked away by an offended catgirl.',
    },
    {
        id: 'sign_404',
        name: '404 漂流路牌',
        enName: 'Drifting 404 Sign',
        rarity: 'trash',
        weight: 3,
        kind: 'trash',
        qteLength: 3,
        qteWindowMs: 5600,
        bodyColor: '#6f6587',
        accentColor: '#f5eefc',
        scale: 1.06,
        catLine: '呜哇！怎么把 404 路牌从水底钓出来了喵！',
        enCatLine: 'Ack! A lost 404 signpost from the deep, nya?!',
        missLine: '呜哇！404 路牌快沉回去喵！',
        enMissLine: 'Ack! A lost 404 signpost!',
        flavor: '连迷路的页面路牌都沉到池底了，快扔回回收站。',
        enFlavor: 'Even missing-page signposts wash up in this pond.',
    },
] as const;

export const EMPTY_CATCH_ITEM: CatchItem = {
    id: 'empty',
    name: '什么也没钓上来',
    enName: 'Nothing on the Hook',
    rarity: 'empty',
    weight: 12,
    kind: 'empty',
    qteLength: 3,
    qteWindowMs: 5600,
    bodyColor: '#94a3b8',
    accentColor: '#e2e8f0',
    scale: 1.0,
    catLine: '诶？！鱼钩上光秃秃的什么也没有喵？白扑一场！',
    enCatLine: 'Huh?! An empty hook?! I pounced for nothing, nya!',
    missLine: '空军啦！连鱼鳞都没见着一片喵…',
    enMissLine: 'Empty hook! Not even a nibble stayed on, nya…',
    flavor: '鱼儿咬了一口鱼饵就溜了，钩子上只剩几滴水珠。',
    enFlavor: 'A sneaky fish nibbled the bait and bolted—just an empty hook.',
};

export const CATCH_BY_ID: Record<CatchId, CatchItem> = CATCH_CATALOG.reduce(
    (acc, item) => {
        acc[item.id as CatchId] = item;
        return acc;
    },
    {} as Record<CatchId, CatchItem>,
);

export const ROLLABLE_CATALOG: readonly CatchItem[] = [...CATCH_CATALOG, EMPTY_CATCH_ITEM];

export function getCatchItemById(id: string): CatchItem {
    if (id === 'empty') return EMPTY_CATCH_ITEM;
    return CATCH_BY_ID[id as CatchId] ?? CATCH_CATALOG[0];
}

export const RARITY_META: Record<CatchRarity, {label: string; enLabel: string; color: string}> = {
    common: {label: '常见', enLabel: 'Common', color: '#5c93c7'},
    rare: {label: '稀有', enLabel: 'Rare', color: '#e67658'},
    epic: {label: '史诗', enLabel: 'Epic', color: '#c44fb0'},
    legendary: {label: '传说', enLabel: 'Legendary', color: '#d99116'},
    special: {label: '克星', enLabel: 'Nemesis', color: '#d94038'},
    trash: {label: '整蛊', enLabel: 'Junk', color: '#847a8e'},
    empty: {label: '空军', enLabel: 'Empty', color: '#64748b'},
};

export const STALK_LINES = {
    aim: ['坐在木板凳上吹风～点击水面（栈桥底下也能钓！）抛竿喵！', '主人拿鱼竿啦！快抛进水里看看有没有大鱼～'],
    waiting: ['盯——浮漂怎么还不沉喵…', '悄悄趴在栈桥边…尾巴不许暴露…', '水面底下有影子游过去了喵！'],
    biting: ['咬钩了！！快点击轮盘或按空格突破圆环喵！！', '浮漂沉下去啦！盯紧指针逐环突破！'],
    miss_qte: ['慢了一拍鱼脱钩溜走啦…再抛一竿喵！', '差一点就拉上来了，再来一次！'],
} as const;

export const EN_STALK_LINES = {
    aim: ['Chilling on my pier bench~ Click anywhere on the water to cast!', 'Rod ready! Cast out and let’s see what bites~'],
    waiting: ['Staring from the pier… any nibbles yet?', 'Crouching low… tail stop twitching…', 'Something shiny swam past down there!'],
    biting: ['BITE!! Tap the wheel or press Space to clear the rings, nya!!', 'Bobber is under! Nail every ring and pull!'],
    miss_qte: ['It slipped off the hook! Cast again, nya~', 'So close! Give it another cast!'],
} as const;

export function todayDateString(now = new Date()): string {
    const y = now.getFullYear();
    const m = String(now.getMonth() + 1).padStart(2, '0');
    const d = String(now.getDate()).padStart(2, '0');
    return `${y}-${m}-${d}`;
}

export function isFishId(id: string): id is FishId {
    return (FISH_IDS as readonly string[]).includes(id);
}

export function isCatchId(id: string): id is CatchId {
    return Object.prototype.hasOwnProperty.call(CATCH_BY_ID, id);
}

export function emptyFishingState(today = todayDateString()): FishingStateData {
    return {
        inventoryTotal: 0,
        stolenTotal: 0,
        lifetimeStolen: 0,
        crabPinches: 0,
        trashTotal: 0,
        inventoryCounts: {},
        stolenCounts: {},
        discoveredIds: [],
        baitCount: DAILY_BAIT_REFRESH,
        baitCap: MAX_BAIT_CAP,
        baitRefreshedDate: today,
    };
}

export function loadGuestFishingState(today = todayDateString()): FishingStateData {
    try {
        const raw = localStorage.getItem(FISHING_DEX_STORAGE_KEY);
        if (!raw) return emptyFishingState(today);
        const parsed = JSON.parse(raw) as Partial<FishingStateData>;
        const inventoryCounts: Partial<Record<FishId, number>> = {};
        const stolenCounts: Partial<Record<FishId, number>> = {};
        for (const fid of FISH_IDS) {
            const invVal = Number(parsed.inventoryCounts?.[fid]);
            if (Number.isFinite(invVal) && invVal > 0) inventoryCounts[fid] = Math.floor(invVal);
            const stolenVal = Number(parsed.stolenCounts?.[fid]);
            if (Number.isFinite(stolenVal) && stolenVal > 0) stolenCounts[fid] = Math.floor(stolenVal);
        }
        const discoveredSet = new Set<CatchId>();
        if (Array.isArray(parsed.discoveredIds)) {
            for (const id of parsed.discoveredIds) {
                if (typeof id === 'string' && isCatchId(id)) discoveredSet.add(id);
            }
        }
        const inventoryTotal = Object.values(inventoryCounts).reduce((a, b) => a + (b ?? 0), 0);
        const stolenTotal = Object.values(stolenCounts).reduce((a, b) => a + (b ?? 0), 0);
        const savedBait = Number.isFinite(parsed.baitCount)
            ? Math.max(0, Math.min(MAX_BAIT_CAP, Math.floor(Number(parsed.baitCount))))
            : DAILY_BAIT_REFRESH;
        const baitRefreshedDate = typeof parsed.baitRefreshedDate === 'string' ? parsed.baitRefreshedDate : '';
        const baitCount =
            baitRefreshedDate === today ? savedBait : Math.min(MAX_BAIT_CAP, savedBait + DAILY_BAIT_REFRESH);

        return {
            inventoryTotal,
            stolenTotal,
            lifetimeStolen: Math.max(
                stolenTotal,
                Number.isFinite(parsed.lifetimeStolen) ? Math.floor(Number(parsed.lifetimeStolen)) : stolenTotal,
            ),
            crabPinches: Number.isFinite(parsed.crabPinches) ? Math.max(0, Math.floor(Number(parsed.crabPinches))) : 0,
            trashTotal: Number.isFinite(parsed.trashTotal) ? Math.max(0, Math.floor(Number(parsed.trashTotal))) : 0,
            inventoryCounts,
            stolenCounts,
            discoveredIds: [...discoveredSet],
            lastCatchId: parsed.lastCatchId && isCatchId(parsed.lastCatchId) ? parsed.lastCatchId : undefined,
            baitCount,
            baitCap: MAX_BAIT_CAP,
            baitRefreshedDate: today,
        };
    } catch {
        return emptyFishingState(today);
    }
}

export function saveGuestFishingState(state: FishingStateData): void {
    try {
        localStorage.setItem(FISHING_DEX_STORAGE_KEY, JSON.stringify(state));
    } catch {
        /* Private browsing can deny storage. */
    }
}

export function crabBonusWeight(stolenTotal = 0): number {
    if (stolenTotal >= 12) return 2;
    if (stolenTotal >= 4) return 1;
    return 0;
}

export function ringWindowMs(ringCount: number): number {
    if (ringCount <= 3) return 5600;
    if (ringCount === 4) return 7200;
    return 8800;
}

/**
 * Anti-spoiling ring-count roller mirroring the Rust server:
 * high-value catches always roll 5 rings, while common/trash/empty catches
 * randomize across 3–5 rings so players cannot infer rarity from ring count alone.
 */
export function rollChallengeProfile(
    catchId: RollableCatchId,
    random: () => number = Math.random,
): {ringCount: number; qteWindowMs: number} {
    const r = Math.max(0, Math.min(0.999999, random())) * 100;
    let ringCount: number;
    if (catchId === 'golden_tuna' || catchId === 'koi') {
        ringCount = 5;
    } else if (catchId === 'crab') {
        ringCount = r < 45 ? 4 : 5;
    } else if (catchId === 'salmon') {
        ringCount = r < 55 ? 4 : 5;
    } else if (catchId === 'mackerel') {
        ringCount = r < 30 ? 3 : r < 75 ? 4 : 5;
    } else {
        ringCount = r < 45 ? 3 : r < 80 ? 4 : 5;
    }
    return {ringCount, qteWindowMs: ringWindowMs(ringCount)};
}

export function rollCatch(random: () => number = Math.random, stolenTotal = 0): CatchItem {
    const bonus = crabBonusWeight(stolenTotal);
    const total = ROLLABLE_CATALOG.reduce((sum, item) => sum + item.weight + (item.id === 'crab' ? bonus : 0), 0);
    let cursor = Math.max(0, Math.min(0.999999, random())) * total;
    for (const item of ROLLABLE_CATALOG) {
        cursor -= item.weight + (item.id === 'crab' ? bonus : 0);
        if (cursor <= 0) return item;
    }
    return CATCH_CATALOG[0];
}

export function rollDirectionSequence(length: number, random: () => number = Math.random): Direction[] {
    const count = Math.max(3, Math.min(5, length));
    return Array.from({length: count}, () => {
        const idx = Math.floor(Math.max(0, Math.min(0.999999, random())) * DIRECTIONS.length);
        return DIRECTIONS[idx] ?? 'up';
    });
}

export interface LocalSettlementResult {
    item: CatchItem;
    outcome: CatchOutcome;
    recoveredIds: FishId[];
    nextState: FishingStateData;
}

/** Pure guest-side settlement matching the server-side fishing rules (10% miss, 0-3 crab drop). */
export function settleLocalCatch(
    prev: FishingStateData,
    item: CatchItem,
    random: () => number = Math.random,
): LocalSettlementResult {
    const inv: Partial<Record<FishId, number>> = {...prev.inventoryCounts};
    const stolen: Partial<Record<FishId, number>> = {...prev.stolenCounts};
    const discovered = new Set<CatchId>(prev.discoveredIds);
    if (item.id !== 'empty') {
        discovered.add(item.id);
    }

    let outcome: CatchOutcome;
    let lifetimeStolen = prev.lifetimeStolen;
    let crabPinches = prev.crabPinches;
    let trashTotal = prev.trashTotal;
    const recoveredIds: FishId[] = [];

    if (item.kind === 'empty') {
        outcome = 'empty';
    } else if (item.kind === 'crab') {
        outcome = 'crab_revenge';
        crabPinches += 1;
        const dropRolls = Math.floor(Math.max(0, Math.min(0.999999, random())) * 4);
        for (let i = 0; i < dropRolls; i++) {
            const available = FISH_IDS.filter(fid => (stolen[fid] ?? 0) > 0);
            if (available.length === 0) break;
            const pick = available[Math.floor(Math.max(0, Math.min(0.999999, random())) * available.length)];
            const remaining = (stolen[pick] ?? 0) - 1;
            if (remaining <= 0) delete stolen[pick];
            else stolen[pick] = remaining;
            inv[pick] = (inv[pick] ?? 0) + 1;
            recoveredIds.push(pick);
        }
    } else if (item.kind === 'trash') {
        outcome = 'trash';
        trashTotal += 1;
    } else if (random() < CAT_MISS_PROBABILITY) {
        outcome = 'escaped_to_user';
        const fid = item.id as FishId;
        inv[fid] = (inv[fid] ?? 0) + 1;
    } else {
        outcome = 'stolen';
        const fid = item.id as FishId;
        stolen[fid] = (stolen[fid] ?? 0) + 1;
        lifetimeStolen += 1;
    }

    const inventoryTotal = Object.values(inv).reduce((a, b) => a + (b ?? 0), 0);
    const stolenTotal = Object.values(stolen).reduce((a, b) => a + (b ?? 0), 0);

    return {
        item,
        outcome,
        recoveredIds,
        nextState: {
            ...prev,
            inventoryTotal,
            stolenTotal,
            lifetimeStolen,
            crabPinches,
            trashTotal,
            inventoryCounts: inv,
            stolenCounts: stolen,
            discoveredIds: [...discovered],
            lastCatchId: item.id !== 'empty' ? item.id : prev.lastCatchId,
        },
    };
}

export function pickLine(lines: readonly string[], random: () => number = Math.random): string {
    return lines[Math.floor(Math.max(0, Math.min(0.999999, random())) * lines.length)] ?? lines[0];
}
