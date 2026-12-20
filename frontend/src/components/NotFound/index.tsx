import LanguageSwitcher from '../LanguageSwitcher';
import {t as tr, useLocale} from '../../i18n';
import SeoHelmet from '../SeoHelmet'
import {useEffect, useMemo, useRef, useState, type CSSProperties} from 'react'
import {Link} from 'react-router-dom'
import {useAutoThemeSwitch, useIsDarkMode} from '../../theme'
import {runtimeBaseURL} from '../../utils/runtimeApi'
import {reportError} from '../../utils/report'
import {getLiveAuthToken} from '../../utils/useAuthToken'
import neutral from './assets/neutral.webp'
import neutralSmall from './assets/neutral-672.webp'
import pain from './assets/pain.webp'
import painSmall from './assets/pain-672.webp'
import cry from './assets/cry.webp'
import crySmall from './assets/cry-672.webp'
import bumpSmall from './assets/bump-small.webp'
import bumpMedium from './assets/bump-medium.webp'
import bumpLarge from './assets/bump-large.webp'
import './index.sass'

const faces = [
    {name: 'neutral', full: neutral, small: neutralSmall},
    {name: 'pain', full: pain, small: painSmall},
    {name: 'cry', full: cry, small: crySmall},
]
const bumps = [
    {name: 'small', image: bumpSmall},
    {name: 'medium', image: bumpMedium},
    {name: 'large', image: bumpLarge},
]

interface NavTraceContext {
    targetPath: string
    fromPath: string
    navAt: string
    conversationId: string
    detectedFromAgent: boolean
}

function detectConversationId(): string {
    try {
        for (const store of [sessionStorage, localStorage]) {
            for (let i = 0; i < store.length; i++) {
                const key = store.key(i) || ''
                if (!/conv|conversation/i.test(key)) continue
                const raw = (store.getItem(key) || '').trim()
                if (/^\d{1,12}$/.test(raw)) return raw
                if (raw.startsWith('{')) {
                    const parsed = JSON.parse(raw) as Record<string, unknown>
                    const cid = parsed.conversation_id ?? parsed.conversationId ?? parsed.conv ?? parsed.id
                    if (typeof cid === 'number' && cid > 0) return String(cid)
                    if (typeof cid === 'string' && /^\d{1,12}$/.test(cid)) return cid
                }
            }
        }
    } catch {
        // Storage inspection is best-effort only.
    }
    return ''
}

function collectNavContext(): NavTraceContext {
    const targetPath = typeof window !== 'undefined'
        ? (window.location.pathname || '/') + (window.location.search || '')
        : '/'
    let fromPath = ''
    let navAt = ''
    let detectedFromAgent = false
    try {
        const raw = sessionStorage.getItem('saudade_last_spa_nav')
        if (raw) {
            const parsed = JSON.parse(raw) as {to?: string; from?: string; at?: string}
            if (parsed.to === targetPath || (parsed.to && targetPath.startsWith(parsed.to.split('?')[0]))) {
                fromPath = parsed.from || ''
                navAt = parsed.at || ''
                detectedFromAgent = true
            }
        }
    } catch {
        // Ignore corrupt session breadcrumb.
    }
    if (!fromPath && typeof document !== 'undefined' && document.referrer) {
        try {
            const ref = new URL(document.referrer)
            fromPath = ref.pathname + ref.search
        } catch {
            fromPath = document.referrer.slice(0, 120)
        }
    }
    return {
        targetPath,
        fromPath,
        navAt,
        conversationId: detectConversationId(),
        detectedFromAgent,
    }
}

const NotFound = () => {
    useLocale();
    useAutoThemeSwitch()
    const isDark = useIsDarkMode()
    const [run, setRun] = useState(0)
    const [decodedFaces, setDecodedFaces] = useState<string[]>([])
    const [reduced, setReduced] = useState(false)
    const [hits, setHits] = useState(0)
    const [expression, setExpression] = useState('neutral')
    const timer = useRef<ReturnType<typeof setTimeout>>()
    const ready = decodedFaces.includes('neutral')
    const visibleFace = decodedFaces.includes(expression) ? expression : 'neutral'

    const navCtx = useMemo(() => collectNavContext(), [])
    const [showExtra, setShowExtra] = useState(false)
    const [promptNote, setPromptNote] = useState('')
    const [manualConvId, setManualConvId] = useState(navCtx.conversationId)
    const [fbBusy, setFbBusy] = useState(false)
    const [fbDone, setFbDone] = useState<string | null>(null)
    const [fbError, setFbError] = useState('')

    const decodeFace = (face: string, image: HTMLImageElement) => {
        void image.decode().then(() => {
            setDecodedFaces(current => current.includes(face) ? current : [...current, face])
        }).catch(() => {})
    }

    useEffect(() => {
        const media = window.matchMedia('(prefers-reduced-motion: reduce)')
        const sync = () => setReduced(media.matches)
        sync()
        media.addEventListener('change', sync)
        return () => media.removeEventListener('change', sync)
    }, [])

    useEffect(() => {
        clearTimeout(timer.current)
        setHits(reduced ? 3 : 0)
        setExpression(reduced ? 'cry' : 'neutral')
        return () => clearTimeout(timer.current)
    }, [run, reduced])

    const impact = (index: number) => {
        clearTimeout(timer.current)
        setHits(index + 1)
        setExpression('pain')
        timer.current = setTimeout(() => setExpression(index === 2 ? 'cry' : 'neutral'), 360)
    }

    const submitAgentFeedback = async () => {
        if (fbBusy || fbDone) return
        setFbBusy(true)
        setFbError('')
        const convId = manualConvId.trim() || navCtx.conversationId || 'unknown'
        const note = promptNote.trim()
        const ts = new Date().toISOString()
        const traceSummary = [
            `target=${navCtx.targetPath}`,
            `from=${navCtx.fromPath || 'direct'}`,
            `conv_id=${convId}`,
            `spa_nav=${navCtx.detectedFromAgent ? 'yes' : 'no'}`,
            navCtx.navAt ? `nav_at=${navCtx.navAt}` : '',
            note ? `prompt=${note.slice(0, 300)}` : '',
        ].filter(Boolean).join(' | ')

        const token = getLiveAuthToken()
        const headers: Record<string, string> = {'Content-Type': 'application/json'}
        if (token) headers.Authorization = `Bearer ${token}`

        try {
            reportError({
                type: 'agent_feedback',
                url: navCtx.targetPath,
                message: traceSummary,
                stack: `404 agent misnavigation reported at ${ts}`,
            })

            let ticketId: number | null = null
            if (token) {
                const bodyLines = [
                    '【404 页面一键反馈：Agent 误导跳转】',
                    `- 错误页面路径：${navCtx.targetPath}`,
                    `- 来源页面：${navCtx.fromPath || '（未知/直接访问）'}`,
                    `- 对话会话 ID：${convId}`,
                    `- 检测到站内 SPA 跳转：${navCtx.detectedFromAgent ? '是' : '否'}${navCtx.navAt ? `（${navCtx.navAt}）` : ''}`,
                    `- 上报时间：${ts}`,
                    note ? `- 用户补充（当时提问/经过）：${note}` : '',
                ].filter(Boolean).join('\n')
                const tRes = await fetch(runtimeBaseURL + '/api/v1/me/support/cases', {
                    method: 'POST',
                    headers: {
                        ...headers,
                        'Idempotency-Key': `fb404-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`,
                    },
                    body: JSON.stringify({
                        kind: 'ticket',
                        category: 'agent_feedback',
                        subject: `Agent 错误跳转反馈：${navCtx.targetPath}`.slice(0, 120),
                        body: bodyLines,
                    }),
                })
                if (tRes.ok) {
                    const parsed = await tRes.json().catch(() => null) as {data?: {id?: number}} | null
                    if (parsed?.data?.id) ticketId = parsed.data.id
                }
            }

            setFbDone(
                ticketId
                    ? tr('已一键提交溯源反馈并生成工单 #{0}，感谢帮助我们改进泠月喵！', {'0': ticketId})
                    : tr('已一键上报本次错误路径与溯源信息，感谢帮助我们改进泠月喵！'),
            )
        } catch {
            setFbError(tr('网络异常，反馈未能发出，请稍后重试。'))
        } finally {
            setFbBusy(false)
        }
    }

    return <main className={`mascot-error${isDark ? ' frontDark' : ''}`} aria-labelledby="mascot-error-title">
        <SeoHelmet title={tr("页面不存在")} noindex /><LanguageSwitcher standalone />
        <div className="mascot-error__scene" data-ready={ready} data-reduced={reduced}
             data-expression={expression} aria-hidden="true">
            <div className="mascot-error__shadow" />
            <div className="mascot-error__character">
                {faces.map(face => <img key={face.name}
                    srcSet={`${face.small} 672w, ${face.full} 960w`}
                    sizes="(max-width: 700px) calc(100vw - 40px), 660px" src={face.full} alt=""
                    width="960" height="640" decoding="async" draggable={false}
                    fetchPriority={face.name === 'neutral' ? 'high' : 'low'}
                    onLoad={event => decodeFace(face.name, event.currentTarget)}
                    className={`mascot-error__sprite${visibleFace === face.name ? ' is-visible' : ''}`} />)}
                {bumps.map((size, index) => <span key={`${run}-${size.name}`}
                    className={`mascot-error__bump mascot-error__bump--${size.name}${hits > index ? ' is-visible' : ''}`}
                    style={{backgroundImage: `url(${size.image})`}} />)}
            </div>
            {['4', '0', '4'].map((digit, index) => <span key={`${run}-${index}`}
                className={`mascot-error__digit mascot-error__digit--${index}`}
                style={{'--drop-delay': `${550 + index * 950}ms`} as CSSProperties}
                onAnimationEnd={event => {
                    if (event.animationName === 'mascotDigitFall') impact(index)
                }}><span>{digit}</span></span>)}
        </div>
        <div className="mascot-error__copy">
            <p className="mascot-error__eyebrow">404 · PAGE NOT FOUND</p>
            <h1 id="mascot-error-title">{tr("呜…页面不见了")}</h1>
            <p>{tr("找遍了这里，也没找到你要的那一页。")}<br />{tr("陪泠月喵回首页看看吧。")}</p>
            <div className="mascot-error__actions">
                <Link to="/" className="mascot-error__home">{tr("带她回首页")}</Link>
                {!reduced && <button type="button" disabled={!ready || expression !== 'cry'}
                    onClick={() => setRun(value => value + 1)}>{tr("再看一次")}</button>}
            </div>

            <aside className="mascot-error__feedback" aria-label={tr("Agent 错误跳转反馈")}>
                <p className="mascot-error__feedback-tip">
                    {tr("如果是「泠月喵」助手错误把你带到这个页面，请点击下方一键反馈，系统会自动附带错误路径与溯源信息。")}
                </p>
                <div className="mascot-error__feedback-meta">
                    <span>{tr("错误路径")}：<code>{navCtx.targetPath}</code></span>
                    {navCtx.fromPath && <span>{tr("来源页")}：<code>{navCtx.fromPath}</code></span>}
                    {manualConvId && <span>{tr("会话")}：<code>#{manualConvId}</code></span>}
                </div>
                {fbDone ? (
                    <p className="mascot-error__feedback-done" role="status">{fbDone}</p>
                ) : (
                    <>
                        {showExtra && (
                            <div className="mascot-error__feedback-fields">
                                <input
                                    type="text"
                                    maxLength={240}
                                    placeholder={tr("可选：刚才问了泠月喵什么？（例如：带我看看站内信）")}
                                    value={promptNote}
                                    onChange={e => setPromptNote(e.target.value)}
                                />
                                {!navCtx.conversationId && (
                                    <input
                                        type="text"
                                        maxLength={24}
                                        placeholder={tr("可选：会话编号（如知晓）")}
                                        value={manualConvId}
                                        onChange={e => setManualConvId(e.target.value)}
                                    />
                                )}
                            </div>
                        )}
                        <div className="mascot-error__feedback-btns">
                            <button
                                type="button"
                                className="mascot-error__feedback-submit"
                                disabled={fbBusy}
                                onClick={() => void submitAgentFeedback()}
                            >
                                {fbBusy ? tr("正在提交溯源信息…") : tr("一键反馈 Agent 误导")}
                            </button>
                            <button
                                type="button"
                                className="mascot-error__feedback-more"
                                onClick={() => setShowExtra(v => !v)}
                            >
                                {showExtra ? tr("收起补充") : tr("补充提问经过（可选）")}
                            </button>
                        </div>
                        {fbError && <p className="mascot-error__feedback-err" role="alert">{fbError}</p>}
                    </>
                )}
            </aside>
        </div>
    </main>
}

export default NotFound
