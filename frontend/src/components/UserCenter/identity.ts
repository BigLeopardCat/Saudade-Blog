import { useEffect, useState } from 'react'
import getToken from '../../apis/getToken.tsx'
import { getProfile, ok } from '../../apis/ProfileMethods.tsx'
import { resolveApiAssetUrl } from '../../utils/runtimeApi'

/** 默认头像（`frontend/public/default-avatar.png`，由 2047×1872 的原图居中裁方 + 缩到 256）。
 *  放在 public 下走**根相对路径**：头像展示位最大 100px，256 够 2 倍屏；改图只需换这个文件。 */
export const DEFAULT_AVATAR_URL = '/default-avatar.png'

/** localStorage 键。`saudade.` 前缀与 isDarkMode/announcement_seen_id 那几个自建键同族。 */
const LAST_USER_KEY = 'saudade.lastUser'
const KNOWN_USERS_KEY = 'saudade.knownUsers'
/** 清单上限。这台机器上登录过的账号本来就是个位数；封顶是防脏数据把它们堆成无限列表。 */
const KNOWN_USERS_MAX = 8

export interface RememberedUser {
    username: string
    nickname: string
    avatar: string
    /** 记下的时刻（本地钟面字符串）——排障时能看出这份缓存有多旧 */
    at: string
}

/** 从任意来源（localStorage 解析结果）抠出规范形状；坏值一律按空字符串处理。 */
function toRememberedUser(v: unknown): RememberedUser | null {
    if (!v || typeof v !== 'object') return null
    const rec = v as Record<string, unknown>
    return {
        username: typeof rec.username === 'string' ? rec.username : '',
        nickname: typeof rec.nickname === 'string' ? rec.nickname : '',
        avatar: typeof rec.avatar === 'string' ? rec.avatar : '',
        at: typeof rec.at === 'string' ? rec.at : '',
    }
}

/** 读取本机记住的**最近那个**账号（从没用过 / 数据坏了都返回 null，调用方按"没有记录"处理）。 */
export function readRememberedUser(): RememberedUser | null {
    try {
        const raw = localStorage.getItem(LAST_USER_KEY)
        return raw ? toRememberedUser(JSON.parse(raw)) : null
    } catch {
        return null
    }
}

export function readKnownUsers(): RememberedUser[] {
    try {
        const raw = localStorage.getItem(KNOWN_USERS_KEY)
        if (raw) {
            const arr = JSON.parse(raw)
            if (Array.isArray(arr)) {
                return arr.map(toRememberedUser)
                    .filter((u): u is RememberedUser => !!u && !!u.username)
            }
        }
    } catch {
        /* 坏数据 → 落回 lastUser 那条 */
    }
    const last = readRememberedUser()
    return last && last.username ? [last] : []
}

/** 清单里按用户名找（trim + 忽略大小写）。展柜/登录页都用它做"这是本机认得的账号吗"。 */
export function findKnownUser(users: RememberedUser[], username: string): RememberedUser | null {
    const want = username.trim().toLowerCase()
    if (!want) return null
    return users.find((u) => u.username.trim().toLowerCase() === want) || null
}

/** 记下"这个浏览器上登录过谁"。每次拿到 profile 都写一遍（昵称/头像可能刚改过）。
 *  写两处：`lastUser`（最近那个，头部第②态用）与 `knownUsers` 清单（登录页按输入认人用）。 */
export function rememberUser(u: { username?: string; nickname?: string; avatar?: string | null }) {
    try {
        const d = new Date()
        const two = (n: number) => String(n).padStart(2, '0')
        const row: RememberedUser = {
            username: u.username || '',
            nickname: u.nickname || '',
            avatar: u.avatar || '',
            // **本地钟面**：全站时间约定是 +08:00 直读（`toISOString` 会是 UTC，差 8 小时）
            at: `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} `
                + `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`,
        }
        localStorage.setItem(LAST_USER_KEY, JSON.stringify(row))
        if (!row.username) return
        // 清单：同一个人只留一条（忽略大小写去重），最近的排最前 —— 昵称/头像改了就是"新的那条"
        const rest = readKnownUsers()
            .filter((x) => x.username.trim().toLowerCase() !== row.username.trim().toLowerCase())
        localStorage.setItem(KNOWN_USERS_KEY,
            JSON.stringify([row, ...rest].slice(0, KNOWN_USERS_MAX)))
    } catch {
        /* 隐私模式下 localStorage 可能不可写——头像退回默认，不影响任何请求 */
    }
}

/** 三态 → 头像地址（纯函数，便于单测与排障）。
 *  `myAvatar` 只在**真拿到过自己的资料**时才有值（null = 未登录或令牌已失效）：
 *  拿不到就退到本机记住的那个账号——这正是"退出登录但账号还挂着"要的效果。 */
export function selectAvatar(myAvatar: string | null, rememberedAvatar: string | null): string {
    return resolveApiAssetUrl(myAvatar || rememberedAvatar || '') || DEFAULT_AVATAR_URL
}

export function selectLoginAvatar(
    viewerAvatar: string,
    knownUsers: RememberedUser[],
    typedAccount: string,
): string {
    if (!typedAccount.trim()) return viewerAvatar
    const hit = findKnownUser(knownUsers, typedAccount)
    return hit ? (resolveApiAssetUrl(hit.avatar || '') || DEFAULT_AVATAR_URL) : DEFAULT_AVATAR_URL
}

/** 三态 → 昵称（纯函数）。与 `selectAvatar` 同一条链，只是少了"默认值"这一档：
 *  昵称**没有**合理的默认值——编不出来就如实给空串，由调用方决定回落到什么
 *  （后台侧栏回落到站点作者名，签名则整块不渲染）。 */
export function selectNickname(myNickname: string | null, rememberedNickname: string | null): string {
    return (myNickname || rememberedNickname || '').trim()
}

/** "此刻看这个页面的人是谁"（展示用，绝不参与鉴权）。 */
export interface ViewerProfile {
    avatar: string
    nickname: string
}


/** 本人资料（`null` = 未登录 / 令牌失效 / 还没拉回来）——store 内部状态，组件别直接读 */
let mine: { avatar: string; nickname: string } | null = null
/** 本机记住的**最近那个**账号（三态里的第 ② 态）。与 `mine` 一并在 `refreshViewer` 里更新 */
let remembered: RememberedUser | null = readRememberedUser()
/** 派生态：三态 → 头像/昵称。**值没变就不换引用**（订阅者把它写进 state） */
let snap: ViewerProfile = derive()
/** 活着的消费者数：0 时一次请求都不发（没人在看头像，拉它干嘛） */
let active = 0
/** 去重：同一时刻只发一次 GET（换账号那一刻 storage 与 visibility 可能一起到） */
let inflight: Promise<void> | null = null
const subs = new Set<() => void>()

/** 三态 → 快照（纯函数，两个 selector 的唯一出口） */
function derive(): ViewerProfile {
    return {
        avatar: selectAvatar(mine?.avatar ?? null, remembered?.avatar ?? null),
        nickname: selectNickname(mine?.nickname ?? null, remembered?.nickname ?? null),
    }
}

function emit(): void {
    subs.forEach((fn) => { try { fn() } catch { /* 一个订阅者抛错不该拖垮其余 */ } })
}

/** 换快照：**值没变就不换引用、不发通知**（理由同 unread.ts 的 setSnap：内容相同的新
 *  引用会被 React 判成"变了"而白渲染一轮）。 */
function setSnap(next: ViewerProfile): void {
    if (next.avatar === snap.avatar && next.nickname === snap.nickname) return
    snap = next
    emit()
}

/** 订阅本 store（组件不要直接调，走 `useViewerProfile`） */
function subscribe(fn: () => void): () => void {
    subs.add(fn)
    return () => { subs.delete(fn) }
}

/**
 * 拉一次本人资料（并发去重 + 未登录即退回"本机记住的那个账号"）。
 *
 * 失败**不改动已有身份**（保住上一次的，界面不闪）——与 unread/favorites 同一条纪律：
 * 读不到不是"没有账号"。未登录是**事实**不是失败 ⇒ 退回三态的第 ② 态。
 */
export function refreshViewer(): Promise<void> {
    if (typeof window === 'undefined' || !active) return Promise.resolve()
    if (!getToken()) {
        // 退出登录：不请求，直接用本机记住的那个账号（缓存由上面的 rememberUser 维护）。
        // ⚠️ 顺手把**在途的那一次读取作废**：不摘掉的话，紧接着换账号登录会因为
        // "有在途请求"直接复用它 ⇒ 头像永远停在退登前那个账号（这正是本条要修的病）。
        inflight = null
        mine = null
        remembered = readRememberedUser()
        setSnap(derive())
        return Promise.resolve()
    }
    if (inflight) return inflight
    // 这一份读数属于**哪一次登录**。期间换过账号（另一个标签页登录/退出、别处改了密码
    // 使令牌换代）⇒ 结果作废——晚到的旧回包不许把旧账号写回 `mine`。
    const tokenAtRequest = getToken()
    const p: Promise<void> = getProfile()
        .then((res) => {
            if (getToken() !== tokenAtRequest) return
            if (!ok(res) || !res.data.data) return
            const d = res.data.data
            mine = { avatar: d.avatar || '', nickname: d.nickname || '' }
            // 本机那份同步成刚拿到的最新值（昵称/头像可能刚改过），同 rememberUser
            remembered = {
                username: d.username || '',
                nickname: d.nickname || '',
                avatar: d.avatar || '',
                at: '',
            }
            setSnap(derive())
            rememberUser(d)
        })
        .catch(() => {
            /* 令牌过期/网络异常：保住本机记住的那份，界面不闪 */
        })
        .finally(() => { if (inflight === p) inflight = null })
    inflight = p
    return p
}

// 全局监听在**模块加载时**挂一次（任何一个调用点引用本模块即生效）。要不要真去拉，
// 由 `refreshViewer` 里的 active 判据决定——挂载点不该由"这一刻谁在显示头像"决定。
if (typeof window !== 'undefined') {
    const onOwnChange = () => { refreshViewer() }   // 本标签页里登录/退出/改资料
    window.addEventListener('auth-change', onOwnChange)
    window.addEventListener('profile-change', onOwnChange)
    // ★ 别的标签页换了账号 —— 本标签页唯一的感知通道（见上面那段 store 说明）。
    // ⚠️ **必须把本模块自己会写的那两把键排除掉**：`refreshViewer` 里的 `rememberUser`
    // 每次都回写 `lastUser`（`at` 是秒级钟面，隔一秒写两次就是"值变了"）⇒ 不排除的话
    // 两个标签页会互相触发，ping-pong 永不停。
    window.addEventListener('storage', (e) => {
        if (e.key === LAST_USER_KEY || e.key === KNOWN_USERS_KEY) return
        refreshViewer()
    })
    // 回到本标签页时补一次（后台标签页里事件可能被降频/迟到；也顺带补上
    // "别人在另一个标签页改了昵称/头像"这种令牌没变的改动）。
    document.addEventListener('visibilitychange', () => {
        if (!document.hidden) refreshViewer()
    })
}

/**
 * 登记一个"此刻真的在看这个头像"的消费者（`useViewerProfile` 挂载时调用），返回取消登记
 * 的函数。0 个消费者时事件照收、但一次请求都不发。
 */
export function retainViewer(): () => void {
    active += 1
    refreshViewer()
    return () => { active = Math.max(0, active - 1) }
}

export function useViewerProfile(): ViewerProfile {
    const [seen, setSeen] = useState<ViewerProfile>(() => snap)

    useEffect(() => subscribe(() => { setSeen(snap) }), [])
    // 登记消费者（0 → 1 时拉一次；走光之后事件不再触发请求）
    useEffect(() => retainViewer(), [])

    return seen
}

/** 供测试与排障：当前快照、几个消费者、几个订阅者 */
export function viewerDebug(): {
    profile: ViewerProfile; active: number; subscribers: number
} {
    return { profile: snap, active, subscribers: subs.size }
}

/** 只要头像的那一支（头部用它；与 `useViewerProfile` 同一份实现，别各写一遍）。 */
export function useViewerAvatar(): string {
    return useViewerProfile().avatar
}
