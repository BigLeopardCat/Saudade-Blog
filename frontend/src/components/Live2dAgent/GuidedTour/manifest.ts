import getToken from '../../../apis/getToken';
import {isAdminToken} from '../../../utils/auth';

export type TourAudience = 'visitor' | 'user' | 'admin';
export type TourPlacement = 'top' | 'bottom' | 'left' | 'right' | 'center';

export interface TourStep {
    id: string;
    route?: string;
    target?: string;
    fallbackTarget?: string;
    title: string;
    enTitle?: string;
    body: string;
    enBody?: string;
    placement?: TourPlacement;
    actionLabel?: string;
    enActionLabel?: string;
    actionEvent?: string;
    beforeEnterEvent?: string;
    afterLeaveEvent?: string;
}

export interface TourScript {
    id: string;
    version: string;
    audience: TourAudience[];
    badge: string;
    enBadge?: string;
    title: string;
    enTitle?: string;
    summary: string;
    enSummary?: string;
    steps: TourStep[];
}

export interface WhatsNewBanner {
    version: string;
    tourId: string;
    audience: TourAudience[];
    title: string;
    enTitle?: string;
    summary: string;
    enSummary?: string;
}

export interface TourManifest {
    manifestVersion: string;
    whatsNew?: WhatsNewBanner;
    tours: TourScript[];
}

export const TOUR_STORAGE_KEY = 'saudade_seen_tours_v1';
export const ACTIVE_TOUR_SESSION_KEY = 'saudade_active_tour_session_v1';

export interface ActiveTourSession {
    tourId: string;
    stepIdx: number;
    ts: number;
}

export function saveActiveTourSession(tourId: string, stepIdx: number): void {
    try {
        const payload: ActiveTourSession = {tourId, stepIdx, ts: Date.now()};
        sessionStorage.setItem(ACTIVE_TOUR_SESSION_KEY, JSON.stringify(payload));
    } catch {
        /* Ignore storage restrictions. */
    }
}

export function consumeActiveTourSession(): ActiveTourSession | null {
    try {
        const raw = sessionStorage.getItem(ACTIVE_TOUR_SESSION_KEY);
        if (!raw) return null;
        sessionStorage.removeItem(ACTIVE_TOUR_SESSION_KEY);
        const parsed = JSON.parse(raw) as Partial<ActiveTourSession>;
        if (
            typeof parsed.tourId === 'string' &&
            typeof parsed.stepIdx === 'number' &&
            typeof parsed.ts === 'number' &&
            Date.now() - parsed.ts < 6000
        ) {
            return {tourId: parsed.tourId, stepIdx: Math.max(0, Math.floor(parsed.stepIdx)), ts: parsed.ts};
        }
    } catch {
        /* Ignore malformed data. */
    }
    return null;
}

interface SeenTourStorage {
    seenVersions: string[];
    completedTours: string[];
    dismissedWelcome?: boolean;
}

export const FALLBACK_TOUR_MANIFEST: TourManifest = {
    manifestVersion: '2026.12.25',
    whatsNew: {
        version: '2026.12.25-tour-fishing',
        tourId: 'whats-new-latest',
        audience: ['visitor', 'user', 'admin'],
        title: '泠月喵互动导览 & 钓鱼抢鱼上线啦！',
        enTitle: 'Lingyue Spotlight Tour & Fishing Game are live!',
        summary: '新增交互式聚光灯导览、钓鱼抢鱼小游戏（方向键 QTE + 螃蟹复仇 + 全站排行）与帮助中心私密通知。',
        enSummary: 'Interactive spotlight tour, Fishing Mini-Game (QTE + Crab Revenge + Leaderboard), and private Support notifications.',
    },
    tours: [
        {
            id: 'onboarding-visitor',
            version: '1',
            audience: ['visitor', 'user', 'admin'],
            badge: '新手导览',
            enBadge: 'Site Tour',
            title: '30 秒逛遍博客',
            enTitle: '30-Second Blog Tour',
            summary: '带第一次来访的朋友认识导航栏、全站搜索、昼夜主题、泠月喵助手、钓鱼小游戏与帮助中心。',
            enSummary: 'Meet navigation, search, themes, Lingyue AI assistant, Fishing Game, and Help Center.',
            steps: [
                {
                    id: 'v-nav',
                    route: '/',
                    target: "[data-tour='nav-links']",
                    title: '欢迎来到 Sereno da Saudade！',
                    enTitle: 'Welcome to Sereno da Saudade!',
                    body: '我是看板娘「泠月喵」～顶部导航栏可以一键逛遍文章归档、分类、碎碎念说说、河灯留言板和帮助中心。',
                    enBody: "I'm Lingyue! Use the top navigation bar to jump across Archives, Categories, Talks, Lantern Guestbook, and Help.",
                    placement: 'bottom',
                },
                {
                    id: 'v-search',
                    route: '/',
                    target: "[data-tour='nav-search']",
                    title: '全站聚合搜索',
                    enTitle: 'Unified Site Search',
                    body: '想找特定技术文章、标签或说说？点这里可以一次检索全站内容并直达目标页面。',
                    enBody: 'Looking for a specific post, tag, or talk? Click here to search across the entire blog instantly.',
                    placement: 'bottom',
                },
                {
                    id: 'v-theme',
                    route: '/',
                    target: "[data-tour='nav-theme']",
                    title: '昼夜主题与氛围场景',
                    enTitle: 'Day/Night Theme & Atmosphere',
                    body: '支持一键切换日间 / 夜间模式，旁边的场景图标还能换雨雪樱花特效；也可以直接跟泠月喵说「切夜间模式」或「下樱花」哦！',
                    enBody: 'Switch day/night mode here or pick ambient scenes nearby—you can also ask Lingyue to switch themes or trigger petals!',
                    placement: 'bottom',
                },
                {
                    id: 'v-chat',
                    route: '/',
                    target: '#waifu-tool-hitokoto',
                    fallbackTarget: '#waifu-toggle, #waifu',
                    title: '随时唤醒泠月喵 AI 助手',
                    enTitle: 'Chat with Lingyue AI',
                    body: '点这里打开对话框！我可以帮你搜文章、总结长文、跳页面、查站内服务，或者单纯陪你聊聊天～',
                    enBody: 'Open chat here! I can search articles, summarize long reads, navigate pages, explain site services, or just chat~',
                    placement: 'left',
                },
                {
                    id: 'v-fishing',
                    route: '/',
                    target: '#waifu-tool-fishing',
                    fallbackTarget: '#waifu-toggle, #waifu',
                    title: '隐藏小游戏：陪泠月喵钓鱼抢鱼',
                    enTitle: 'Mini-Game: Fishing with Lingyue',
                    body: '点击鱼钩就能甩竿垂钓！按方向键提竿，小心本喵从栈桥飞扑抢鱼——钓到大螃蟹还能夹哭我把私房鱼甩回你的鱼篓！',
                    enBody: 'Tap the hook to cast! Hit arrow QTEs to reel, watch out for my pounce, and hook a red crab to shake stolen fish back into your bag!',
                    placement: 'left',
                    actionLabel: '立刻去试一竿',
                    enActionLabel: 'Try Fishing Now',
                    actionEvent: 'saudade-fishing-start',
                },
                {
                    id: 'v-support',
                    route: '/',
                    target: "[data-tour='nav-support']",
                    title: '帮助与支持中心',
                    enTitle: 'Help & Support Center',
                    body: '常见问题、工具下载指引和站内扩展服务申请都在这里。随时点击看板娘侧栏的指南针图标，就能再次唤出本导览！',
                    enBody: 'Find FAQs, download guides, and private service tickets here. Click the compass button on the mascot toolbar anytime to replay this tour!',
                    placement: 'bottom',
                },
            ],
        },
        {
            id: 'onboarding-user',
            version: '2',
            audience: ['user', 'admin'],
            badge: '用户指南',
            enBadge: 'Member Guide',
            title: '登录用户与个人中心',
            enTitle: 'Member & User Center',
            summary: '介绍个人中心六大面板（设置/收藏/私密通知/站内信/对话额度）、管理员双击头像进后台、助手进阶与工单中心。',
            enSummary: 'Explore User Center tabs, private notices, quota, admin quick-entry, assistant perks, and Support tickets.',
            steps: [
                {
                    id: 'u-avatar',
                    route: '/',
                    target: "[data-tour='nav-avatar']",
                    title: '右上角头像与快捷入口',
                    enTitle: 'Avatar Menu & Shortcuts',
                    body: '有未读通知或站内信时头像右上角会亮红点，悬停点「设置」打开个人中心；如果你是管理员，直接双击头像就能一键直达管理后台！',
                    enBody: 'A red dot shows unread notices or messages. Hover and click Settings for User Center—and admins can double-click the avatar to jump straight to Dashboard!',
                    placement: 'bottom',
                },
                {
                    id: 'u-center',
                    route: '/',
                    target: "[data-tour='uc-tabs']",
                    beforeEnterEvent: 'saudade-open-user-center',
                    afterLeaveEvent: 'saudade-close-user-center',
                    title: '个人中心六大功能区',
                    enTitle: 'User Center Hub',
                    body: '这里集中管理：改昵称头像密码、查看收藏文章与留言记录、查收公告与私密通知（含 AI 不可读私密标签）、收发站内信箱，以及查看/申请重置 AI 对话额度。',
                    enBody: 'Manage your profile, saved articles, comments, notices (with AI-unreadable private tags), inbox messages, and AI chat quota resets all in one place.',
                    placement: 'bottom',
                },
                {
                    id: 'u-chat',
                    route: '/',
                    target: '#waifu-tool-hitokoto',
                    fallbackTarget: '#waifu-toggle, #waifu',
                    title: '你的专属站内助手',
                    enTitle: 'Your Personal Site Assistant',
                    body: '工具栏第一个按钮就是对话入口！我可以帮你查站内信和收藏、申请额度、提交客服工单；钓鱼没鱼饵了还能来向本喵撒娇讨鱼饵喵！',
                    enBody: 'The first toolbar button opens chat! I can check your inbox, bookmarks, tickets, and even gift extra fishing bait if you ask nicely!',
                    placement: 'left',
                },
                {
                    id: 'u-fishing',
                    route: '/',
                    target: '#waifu-tool-fishing',
                    fallbackTarget: '#waifu-toggle, #waifu',
                    title: '全站垂钓排行榜',
                    enTitle: 'Global Fishing Leaderboards',
                    body: '登录用户的渔获会安全记入服务器账本，参与「背包榜 / 被抢榜 / 螃蟹复仇榜」三大榜单角逐，每日还会自动刷新 20 个鱼饵。',
                    enBody: 'Your catches sync to your account and compete across Top Bag, Most Snatched, and Crab Revenge leaderboards with 20 daily baits.',
                    placement: 'left',
                },
                {
                    id: 'u-support-nav',
                    route: '/',
                    target: "[data-tour='nav-support']",
                    title: '帮助与支持入口',
                    enTitle: 'Help & Support Entry',
                    body: '遇到使用问题或想申请站内扩展服务？点击顶部导航栏的「帮助与支持」即可进入，下一步本喵带你进去逛逛！',
                    enBody: 'Need help or want to request an extension service? Click "Help & Support" in the top nav—let’s step inside next!',
                    placement: 'bottom',
                },
                {
                    id: 'u-support',
                    route: '/support',
                    target: "[data-tour='support-hero']",
                    title: '帮助与工单中心',
                    enTitle: 'Help & Ticket Center',
                    body: '这就是「帮助与支持」页！这里可以按关键词搜常见问题、一键发起私有工单，并在处理完成后给服务打分。',
                    enBody: 'Here is Help & Support! Search FAQs, submit private tickets, track progress, and rate resolutions here.',
                    placement: 'bottom',
                },
            ],
        },
        {
            id: 'onboarding-admin',
            version: '2',
            audience: ['admin'],
            badge: '站长后台',
            enBadge: 'Admin Tour',
            title: '管理后台全功能速览',
            enTitle: 'Admin Dashboard Walkthrough',
            summary: '全面覆盖后台自适应侧栏、文章/图库管理、数据报表、客服工单审批、用户审核、双击头像快捷入口与站长级泠月喵。',
            enSummary: 'Full tour of the admin sidebar, notes, gallery, analytics, support approval desk, user moderation, and admin AI tools.',
            steps: [
                {
                    id: 'a-sidebar',
                    route: '/dashboard',
                    target: "[data-tour='dashboard-sidebar']",
                    title: '二级自适应后台侧栏 & 快捷入口',
                    enTitle: 'Adaptive Admin Sidebar & Shortcut',
                    body: '主人好！小技巧：在前台任意页面双击右上角头像就能一键进后台。侧栏平时折叠为图标栏，鼠标悬浮自动展开，点顶部箭头可固定。',
                    enBody: 'Tip: double-click your top-right avatar on any public page to jump here! Hover the collapsed sidebar to expand, or pin it open at the top.',
                    placement: 'right',
                },
                {
                    id: 'a-notes',
                    route: '/dashboard',
                    target: "[data-tour='dashboard-nav-notes']",
                    fallbackTarget: "[data-tour='dashboard-sidebar']",
                    title: '文章、分类与标签管理',
                    enTitle: 'Articles, Categories & Tags',
                    body: '在这里新建与编辑 Markdown 文章、设置封面和置顶推荐，也能统一维护全站分类与标签目录。',
                    enBody: 'Draft and edit Markdown articles, toggle pinned posts, and organize blog categories and tags here.',
                    placement: 'right',
                },
                {
                    id: 'a-albums',
                    route: '/dashboard',
                    target: "[data-tour='dashboard-nav-albums']",
                    fallbackTarget: "[data-tour='dashboard-sidebar']",
                    title: '图库相册与 AI 生图',
                    enTitle: 'Gallery & AI Image Studio',
                    body: '支持按分类文件夹管理站点图片、查看 R2 云存储迁移任务，也能直接调用 AI 生图并一键入库。',
                    enBody: 'Organize gallery folders, inspect R2 storage transfers, and generate AI images directly into your library.',
                    placement: 'right',
                },
                {
                    id: 'a-users',
                    route: '/dashboard',
                    target: "[data-tour='dashboard-nav-users']",
                    fallbackTarget: "[data-tour='dashboard-sidebar']",
                    title: '用户、评论与额度审核',
                    enTitle: 'Users, Comments & Quotas',
                    body: '在这里统一审核待审评论、处理用户 AI 对话额度重置申请，以及调整账号角色与风控状态。',
                    enBody: 'Moderate pending comments, approve AI chat quota resets, and manage user account permissions here.',
                    placement: 'right',
                },
                {
                    id: 'a-analytics',
                    route: '/dashboard',
                    target: "[data-tour='dashboard-nav-analytics']",
                    fallbackTarget: "[data-tour='dashboard-sidebar']",
                    title: '数据板与工单趋势',
                    enTitle: 'Analytics & Ticket Metrics',
                    body: '这里汇总了文章阅读、互动趋势以及客服工单数据，方便一眼掌握站点整体运营健康度。',
                    enBody: 'Track views, engagement trends, and support ticket metrics all in one analytics dashboard.',
                    placement: 'right',
                },
                {
                    id: 'a-support',
                    route: '/dashboard',
                    target: "[data-tour='dashboard-nav-support']",
                    fallbackTarget: "[data-tour='dashboard-sidebar']",
                    title: '帮助与支持 · 工单审批台',
                    enTitle: 'Support & Approval Desk',
                    body: '集中处理用户咨询与扩展业务申请；扩展类工单支持「批准/驳回」，审批后会自动触发站内私密通知履约。',
                    enBody: 'Review user inquiries and approve/reject extension service requests with automatic private notification delivery.',
                    placement: 'right',
                },
                {
                    id: 'a-agent',
                    route: '/dashboard',
                    target: '#waifu-tool-hitokoto',
                    fallbackTarget: '#waifu-toggle, #waifu',
                    title: '站长级泠月喵与运营记忆',
                    enTitle: 'Admin Lingyue & Ops Memory',
                    body: '在管理员会话里，我可以帮你写文章、管图库、审工单、跑定时任务，并读写跨会话运营记忆（高危操作会自动弹人工确认卡）。',
                    enBody: 'In admin sessions, I can draft articles, manage albums, triage tickets, schedule jobs, and share cross-session ops memory.',
                    placement: 'left',
                },
            ],
        },
        {
            id: 'whats-new-latest',
            version: '2026.12.25-tour-fishing',
            audience: ['visitor', 'user', 'admin'],
            badge: '最新上线',
            enBadge: "What's New",
            title: '最新功能巡览',
            enTitle: 'Latest Features Tour',
            summary: '带你看本次上新的钓鱼抢鱼小游戏、交互式聚光灯导览与帮助中心私密通知升级。',
            enSummary: 'Highlights: Fishing Mini-Game, Interactive Spotlight Tour, and upgraded private Support notifications.',
            steps: [
                {
                    id: 'n-fishing',
                    route: '/',
                    target: '#waifu-tool-fishing',
                    fallbackTarget: '#waifu-toggle, #waifu',
                    title: '上新①：陪泠月喵钓鱼抢鱼！',
                    enTitle: 'New #1: Fishing Mini-Game!',
                    body: '点击鱼钩图标即可在页面底部开钓！支持方向键 QTE、9 种图鉴、空军彩蛋、大螃蟹夹嘴甩鱼入篓以及带头像的三维排行榜。',
                    enBody: 'Click the hook to fish right on the page! Features directional QTEs, 9 species dex, empty-hook surprises, crab revenge drops, and leaderboards.',
                    placement: 'left',
                    actionLabel: '马上去钓一竿',
                    enActionLabel: 'Play Fishing Now',
                    actionEvent: 'saudade-fishing-start',
                },
                {
                    id: 'n-tour',
                    route: '/',
                    target: '#waifu-tool-tour',
                    fallbackTarget: '#waifu-toggle, #waifu',
                    title: '上新②：交互式聚光灯导览',
                    enTitle: 'New #2: Interactive Spotlight Tour',
                    body: '随时点这个指南针按钮，或在对话框对泠月喵说「带我逛逛 / 最近有什么新功能」，本喵就能打聚光灯带你一步步体验站点功能！',
                    enBody: "Click this compass anytime—or ask Lingyue in chat for a tour or what's new—for a guided spotlight walkthrough!",
                    placement: 'left',
                },
                {
                    id: 'n-support',
                    route: '/',
                    target: "[data-tour='nav-support']",
                    title: '上新③：帮助中心 & 私密通知升级',
                    enTitle: 'New #3: Help Center & Private Notices',
                    body: '帮助与支持入口已移至顶部导航，结构化 FAQ 阅读更清爽；含敏感信息的通知会标注「私密（内容AI不可读）」并在头像亮红点提醒。',
                    enBody: 'Help & Support now lives in the top nav with cleaner structured FAQs, plus AI-unreadable private notice badges and unread avatar dots.',
                    placement: 'bottom',
                },
            ],
        },
    ],
};

export function getCurrentTourAudience(): TourAudience {
    const token = getToken();
    if (!token) return 'visitor';
    return isAdminToken(token) ? 'admin' : 'user';
}

export function filterToursForAudience(manifest: TourManifest, audience: TourAudience): TourScript[] {
    return manifest.tours.filter(tour => tour.audience.includes(audience));
}

export function resolveTourById(
    manifest: TourManifest,
    requestedId: string | undefined,
    audience: TourAudience,
    currentPath = typeof window !== 'undefined' ? window.location.pathname || '/' : '/',
): TourScript {
    const eligible = filterToursForAudience(manifest, audience);
    const pool = eligible.length > 0 ? eligible : manifest.tours;
    const key = (requestedId ?? '').trim().toLowerCase();

    if (!key || key === 'auto' || key === 'onboarding') {
        const onDashboard = currentPath.startsWith('/dashboard');
        const preferred =
            audience === 'admin' && onDashboard
                ? 'onboarding-admin'
                : audience === 'user' || audience === 'admin'
                  ? 'onboarding-user'
                  : 'onboarding-visitor';
        return pool.find(t => t.id === preferred) ?? pool[0];
    }

    const aliasMap: Record<string, string> = {
        visitor: 'onboarding-visitor',
        guest: 'onboarding-visitor',
        user: 'onboarding-user',
        member: 'onboarding-user',
        admin: 'onboarding-admin',
        dashboard: 'onboarding-admin',
        'whats-new': manifest.whatsNew?.tourId ?? 'whats-new-latest',
        whats_new: manifest.whatsNew?.tourId ?? 'whats-new-latest',
        new: manifest.whatsNew?.tourId ?? 'whats-new-latest',
        latest: manifest.whatsNew?.tourId ?? 'whats-new-latest',
        fishing: manifest.whatsNew?.tourId ?? 'whats-new-latest',
    };

    const resolvedId = aliasMap[key] ?? key;
    return pool.find(t => t.id === resolvedId) ?? pool[0];
}

export function readSeenTourStorage(): SeenTourStorage {
    try {
        const raw = localStorage.getItem(TOUR_STORAGE_KEY);
        if (!raw) return {seenVersions: [], completedTours: []};
        const parsed = JSON.parse(raw) as Partial<SeenTourStorage>;
        return {
            seenVersions: Array.isArray(parsed.seenVersions)
                ? parsed.seenVersions.filter((v): v is string => typeof v === 'string')
                : [],
            completedTours: Array.isArray(parsed.completedTours)
                ? parsed.completedTours.filter((v): v is string => typeof v === 'string')
                : [],
            dismissedWelcome: Boolean(parsed.dismissedWelcome),
        };
    } catch {
        return {seenVersions: [], completedTours: []};
    }
}

export function writeSeenTourStorage(next: SeenTourStorage): void {
    try {
        localStorage.setItem(TOUR_STORAGE_KEY, JSON.stringify(next));
    } catch {
        /* Storage can be unavailable in private browsing. */
    }
}

export function markTourVersionSeen(version: string): void {
    if (!version) return;
    const state = readSeenTourStorage();
    if (!state.seenVersions.includes(version)) {
        state.seenVersions.push(version);
    }
    state.dismissedWelcome = true;
    writeSeenTourStorage(state);
}

export function markTourCompleted(tourId: string, version?: string): void {
    const state = readSeenTourStorage();
    if (tourId && !state.completedTours.includes(tourId)) {
        state.completedTours.push(tourId);
    }
    if (version && !state.seenVersions.includes(version)) {
        state.seenVersions.push(version);
    }
    state.dismissedWelcome = true;
    writeSeenTourStorage(state);
}

let cachedManifest: TourManifest | null = null;
let inflightManifest: Promise<TourManifest> | null = null;

export async function loadTourManifest(force = false): Promise<TourManifest> {
    if (!force && cachedManifest) return cachedManifest;
    if (!force && inflightManifest) return inflightManifest;
    inflightManifest = (async () => {
        try {
            const resp = await fetch('/site-tours.json', {cache: 'no-cache'});
            if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
            const parsed = (await resp.json()) as Partial<TourManifest>;
            if (Array.isArray(parsed.tours) && parsed.tours.length > 0) {
                cachedManifest = {
                    manifestVersion: String(parsed.manifestVersion || FALLBACK_TOUR_MANIFEST.manifestVersion),
                    whatsNew: parsed.whatsNew ?? FALLBACK_TOUR_MANIFEST.whatsNew,
                    tours: parsed.tours,
                };
                return cachedManifest;
            }
        } catch {
            /* Graceful fallback to embedded manifest. */
        } finally {
            inflightManifest = null;
        }
        cachedManifest = FALLBACK_TOUR_MANIFEST;
        return FALLBACK_TOUR_MANIFEST;
    })();
    return inflightManifest;
}
