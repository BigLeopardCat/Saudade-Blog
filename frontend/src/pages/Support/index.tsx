import {Fragment, useEffect, useState, type FormEvent, type ReactNode} from 'react';
import {Link} from 'react-router-dom';
import SeoHelmet from '../../components/SeoHelmet';
import {t, useLocale} from '../../i18n';
import HoneypotField from '../../components/HoneypotField';
import {useAuthToken} from '../../utils/useAuthToken';
import {useSupportTopicsQuery} from '../../store/publicContentApi';
import {useOptionalQueryParam} from '../../utils/useOptionalQueryParam';
import {runtimeBaseURL} from '../../utils/runtimeApi';
import {useRead, useWrite, type Action, type CaseKind, type Detail, type Entry, type Page, type Status, type Ticket} from './api';
import './support.css';

const states: Record<Status, string> = {waiting_staff: '待客服回复', waiting_user: '待用户回复', resolved: '已解决'};
const kinds: Record<CaseKind, string> = {question: '问题咨询', ticket: '工单'};
const sender: Record<Entry['sender'], string> = {staff: '站点客服', customer: '用户', assistant: '泠月喵客服'};
const actions: Record<Entry['action'], string> = {
    open_question: '发起咨询', open_ticket: '提交工单', reply: '回复', escalate: '转为工单',
    resolve: '标记已解决', approve: '批准通过', reject: '驳回', reopen: '重新打开', rate: '服务评分',
};
const formatStars = (score: number) => '★'.repeat(score) + '☆'.repeat(Math.max(0, 5 - score));
const openChatHelper = (message: string) => {
    window.dispatchEvent(new CustomEvent('saudade-chat-prompt', {detail: {message, autoSend: false}}));
};
const date = (value: string, locale: string) => new Date(value).toLocaleString(locale);

const INLINE_RE = /(\[([^\]]+)\]\((https?:\/\/[^\s)]+|\/[^\s)]*)\)|`([^`]+)`|\*\*([^*]+)\*\*)/g;

function renderInline(text: string): ReactNode[] {
    const out: ReactNode[] = [];
    let last = 0;
    let idx = 0;
    for (const match of text.matchAll(INLINE_RE)) {
        const start = match.index ?? 0;
        if (start > last) out.push(<Fragment key={`t-${idx++}`}>{text.slice(last, start)}</Fragment>);
        const [, , linkLabel, linkHref, codeText, boldText] = match;
        if (linkLabel && linkHref) {
            if (/^\/(?!\/)/.test(linkHref)) {
                out.push(<Link key={`l-${idx++}`} to={linkHref} className="support-inline-link">{linkLabel}</Link>);
            } else if (/^https?:\/\//i.test(linkHref)) {
                out.push(
                    <a key={`a-${idx++}`} href={linkHref} target="_blank" rel="noopener noreferrer" className="support-inline-link">
                        {linkLabel}
                    </a>,
                );
            } else {
                out.push(<Fragment key={`u-${idx++}`}>{linkLabel}</Fragment>);
            }
        } else if (codeText) {
            out.push(<code key={`c-${idx++}`} className="support-code">{codeText}</code>);
        } else if (boldText) {
            out.push(<strong key={`b-${idx++}`}>{boldText}</strong>);
        }
        last = start + match[0].length;
    }
    if (last < text.length) out.push(<Fragment key={`e-${idx}`}>{text.slice(last)}</Fragment>);
    return out;
}

const SAFE_ATTACHMENT_RE =
    /!\[([^\]]*)\]\((\/api\/(?:v1\/me\/support\/attachments|protect\/download\/support-feedback)\/[A-Za-z0-9_.-]+)\)/g;

function normalizeAttachmentPath(rawUrl: string): string {
    const legacyPrefix = '/api/protect/download/support-feedback/';
    if (rawUrl.startsWith(legacyPrefix)) {
        return `/api/v1/me/support/attachments/${rawUrl.slice(legacyPrefix.length)}`;
    }
    return rawUrl;
}

function PrivateAttachmentImage({url, alt, token}: {url: string; alt: string; token: string}) {
    const [blobUrl, setBlobUrl] = useState<string | null>(null);
    const [failed, setFailed] = useState(false);

    useEffect(() => {
        let active = true;
        let createdUrl: string | null = null;
        const controller = new AbortController();
        const apiUrl = runtimeBaseURL + normalizeAttachmentPath(url);
        const headers: Record<string, string> = {};
        if (token) headers.Authorization = 'Bearer ' + token;

        fetch(apiUrl, {headers, credentials: 'same-origin', signal: controller.signal})
            .then(res => {
                if (!res.ok) throw new Error(`HTTP ${res.status}`);
                return res.blob();
            })
            .then(blob => {
                if (!active) return;
                createdUrl = URL.createObjectURL(blob);
                setBlobUrl(createdUrl);
                setFailed(false);
            })
            .catch(() => {
                if (active && !controller.signal.aborted) setFailed(true);
            });

        return () => {
            active = false;
            controller.abort();
            if (createdUrl) URL.revokeObjectURL(createdUrl);
        };
    }, [url, token]);

    if (failed) {
        return <span className="support-muted">[{alt || t('截图加载失败')}]</span>;
    }
    if (!blobUrl) {
        return <span className="support-muted">{t('截图加载中…')}</span>;
    }
    return (
        <a href={blobUrl} target="_blank" rel="noopener noreferrer" className="support-event-shot">
            <img src={blobUrl} alt={alt} loading="lazy" />
        </a>
    );
}

function EventBody({text, token}: {text: string; token: string}) {
    const attachments: Array<{alt: string; url: string}> = [];
    const stripped = text.replace(SAFE_ATTACHMENT_RE, (_m, alt: string, url: string) => {
        attachments.push({alt: alt || '截图', url});
        return '';
    }).replace(/\n{3,}/g, '\n\n').trim();
    return (
        <div className="support-event-body">
            {stripped && <p>{stripped}</p>}
            {attachments.length > 0 && (
                <div className="support-event-attachments">
                    {attachments.map((img, i) => (
                        <PrivateAttachmentImage key={`${img.url}-${i}`} url={img.url} alt={img.alt} token={token} />
                    ))}
                </div>
            )}
        </div>
    );
}

function RichFaqBody({text}: {text: string}) {
    const blocks = text.replace(/\r\n/g, '\n').split(/\n\s*\n/).map(b => b.trim()).filter(Boolean);
    return (
        <div className="support-faq-body">
            {blocks.map((block, bIdx) => {
                const lines = block.split('\n').map(l => l.trim()).filter(Boolean);
                if (!lines.length) return null;
                let heading: string | null = null;
                let rest = lines;
                if (lines[0].startsWith('【') && lines[0].includes('】')) {
                    heading = lines[0];
                    rest = lines.slice(1);
                }
                const allBullets = rest.length > 0 && rest.every(l => /^[-•*]\s+/.test(l));
                const allNumbered = rest.length > 0 && rest.every(l => /^\d+\.\s+/.test(l));
                return (
                    <div key={bIdx} className="support-faq-block">
                        {heading && <h4 className="support-faq-heading">{heading}</h4>}
                        {allBullets ? (
                            <ul className="support-faq-list">
                                {rest.map((line, i) => <li key={i}>{renderInline(line.replace(/^[-•*]\s+/, ''))}</li>)}
                            </ul>
                        ) : allNumbered ? (
                            <ol className="support-faq-steps">
                                {rest.map((line, i) => <li key={i}>{renderInline(line.replace(/^\d+\.\s+/, ''))}</li>)}
                            </ol>
                        ) : (
                            rest.map((line, i) => <p key={i}>{renderInline(line)}</p>)
                        )}
                    </div>
                );
            })}
        </div>
    );
}

interface DraftPreset {
    kind: CaseKind;
    category: string;
    subject: string;
}

function Knowledge({canApply, onApplyCategory}: {canApply: boolean; onApplyCategory?: (preset: DraftPreset) => void}) {
    const [filter, setFilter] = useState('');
    const topicsQuery = useSupportTopicsQuery();
    const topics = topicsQuery.isFetching && topicsQuery.data === undefined && !topicsQuery.isError
        ? undefined
        : {
            data: topicsQuery.data,
            error: topicsQuery.isError
                ? (topicsQuery.error && 'message' in topicsQuery.error ? topicsQuery.error.message : '常见问题暂不可用')
                : undefined,
        };
    const matches = topics?.data?.filter(topic => {
        const needle = filter.trim().toLowerCase();
        if (!needle) return true;
        const hay = `${t(topic.question)} ${t(topic.answer)} ${topic.category || ''} ${(topic.keywords || []).join(' ')}`.toLowerCase();
        return hay.includes(needle);
    });
    return (
        <section className="support-panel support-faq-panel" aria-labelledby="support-faq">
            <div className="support-panel-head">
                <div>
                    <h2 id="support-faq">{t('常见问题')}</h2>
                    <p className="support-subtitle">{t('先搜索自助解答与软件下载指引，仍需协助可直接问泠月喵或提交私有工单。')}</p>
                </div>
                <button type="button" className="support-primary" onClick={() => openChatHelper(filter.trim() ? `请帮我解答关于「${filter.trim()}」的问题` : '请结合当前帮助与支持页帮我解答一下问题')}>
                    {t('在对话框问泠月喵')}
                </button>
            </div>
            <div className="support-search-row">
                <input
                    type="search"
                    aria-label={t('搜索常见问题')}
                    placeholder={t('输入关键词筛选（如：账号、额度、工单、反馈…）')}
                    value={filter}
                    onChange={e => setFilter(e.target.value)}
                />
                {filter && <button type="button" onClick={() => setFilter('')}>{t('清空')}</button>}
            </div>
            {topics?.error && <p role="alert" className="support-alert">{t(topics.error)} <button onClick={() => { void topicsQuery.refetch(); }}>{t('重试')}</button></p>}
            {!topics && <p role="status" className="support-muted">{t('加载中')}</p>}
            <div className="support-faq-cards">
                {matches?.map(topic => (
                    <details key={topic.id} className="support-faq-card" open={!!topic.category && filter.trim().length > 0}>
                        <summary>
                            <span className="support-faq-q">{t(topic.question)}</span>
                            {topic.category && <span className="support-pill support-pill-cat">{topic.category}</span>}
                        </summary>
                        <div className="support-faq-content">
                            <RichFaqBody text={t(topic.answer)} />
                            <div className="support-faq-foot">
                                {topic.href !== '/support' && <Link to={topic.href} className="support-btn-link">{t('前往相关页面')}</Link>}
                                {topic.category && canApply && onApplyCategory && (
                                    <button
                                        type="button"
                                        className="support-primary"
                                        onClick={() => onApplyCategory({
                                            kind: 'ticket',
                                            category: topic.category!,
                                            subject: t(topic.question).replace(/[？?].*$/, '').trim().slice(0, 60) || '扩展服务申请',
                                        })}
                                    >
                                        {t('发起此类工单')}
                                    </button>
                                )}
                                <button
                                    type="button"
                                    onClick={() => openChatHelper(`我想咨询「${t(topic.question)}」`)}
                                >
                                    {t('向泠月喵继续咨询')}
                                </button>
                            </div>
                        </div>
                    </details>
                ))}
            </div>
            {matches?.length === 0 && <p className="support-muted">{t('没有匹配的问题，可以提交咨询或直接问泠月喵。')}</p>}
        </section>
    );
}

function Compose({token, base, compact, preset, done, cancel}: {
    token: string; base: string; compact: boolean; preset?: DraftPreset | null; done: (id: number) => void; cancel: () => void;
}) {
    const [kind, setKind] = useState<CaseKind>(preset?.kind ?? 'question');
    const [category, setCategory] = useState(preset?.category ?? '');
    const [subject, setSubject] = useState(preset?.subject ?? '');
    const [body, setBody] = useState('');
    const [trap, setTrap] = useState('');
    const write = useWrite(token);

    useEffect(() => {
        if (!preset) return;
        setKind(preset.kind);
        setCategory(preset.category);
        setSubject(preset.subject);
    }, [preset]);

    async function submit(e: FormEvent) {
        e.preventDefault();
        const title = compact ? Array.from(body.trim().split('\n', 1)[0]).slice(0, 80).join('') : subject.trim();
        const payload: Record<string, unknown> = {kind, subject: title, body: body.trim()};
        if (category.trim()) payload.category = category.trim().toLowerCase();
        if (trap) payload.website_url = trap;
        const item = await write.send(base, payload);
        if (item) done(item.id);
    }
    return (
        <form className="support-panel support-form" onSubmit={submit}>
            <div className="support-panel-head">
                <h2>{t('新建咨询或工单')}</h2>
                {category && <span className="support-pill support-pill-cat">category: {category}</span>}
            </div>
            <label>{t('类型')}
                <select value={kind} onChange={e => setKind(e.target.value as CaseKind)}>
                    <option value="question">{t(kinds.question)}</option>
                    <option value="ticket">{t(kinds.ticket)}</option>
                </select>
            </label>
            {!compact && <label>{t('主题')}<input required maxLength={120} value={subject} onChange={e => setSubject(e.target.value)}/></label>}
            <label>{t('问题描述')}<textarea required maxLength={4000} rows={5} placeholder={t('请说明详细情况、用途或设备名，以便站方快速处理…')} value={body} onChange={e => setBody(e.target.value)}/></label>
            <HoneypotField value={trap} onChange={setTrap}/>
            {write.error && <p role="alert" className="support-alert">{t(write.error)}</p>}
            <div className="support-actions">
                <button className="support-primary" disabled={write.busy || !body.trim() || (!compact && !subject.trim())}>{t('提交')}</button>
                <button type="button" disabled={write.busy} onClick={cancel}>{t('取消')}</button>
            </div>
        </form>
    );
}

function Thread({token, base, id, staff, compact, back}: {token: string; base: string; id: number; staff: boolean; compact: boolean; back: () => void}) {
    const locale = useLocale();
    const [revision, refresh] = useState(0);
    const [before, setBefore] = useState<number | null>(null);
    const [reply, setReply] = useState('');
    const [reviewNote, setReviewNote] = useState('');
    const [rating, setRating] = useState<number>(5);
    const [ratingComment, setRatingComment] = useState('');
    const result = useRead<Detail>(base + '/' + id + (before ? '?before=' + before : ''), token, revision, before === null ? (compact ? 3000 : 10000) : 0);
    const write = useWrite(token);
    const record = result?.data?.case;
    const latest = () => {setBefore(null); refresh(r => r + 1);};
    async function submit(action: Action, extra?: {body?: string; rating?: number; ratingComment?: string}) {
        if (!record) return;
        const bodyVal = extra?.body !== undefined ? extra.body : (action === 'reply' ? reply.trim() : '');
        const payload: Record<string, unknown> = {action, version: record.version, body: bodyVal};
        if (extra?.rating) payload.rating = extra.rating;
        if (extra?.ratingComment) payload.ratingComment = extra.ratingComment;
        const item = await write.send(base + '/' + id + '/action', payload, latest);
        if (item) {
            if (action === 'reply') setReply('');
            if (action === 'approve' || action === 'reject') setReviewNote('');
            if (action === 'rate' || extra?.rating) setRatingComment('');
            latest();
        }
    }
    return (
        <section className="support-panel support-thread">
            <div className="support-actions">
                <button onClick={back}>← {t('返回列表')}</button>
                <button onClick={latest}>{t('刷新记录')}</button>
            </div>
            {!result && <p role="status" className="support-muted">{t('加载中')}</p>}
            {result?.error && <p role="alert" className="support-alert">{t(result.error)}</p>}
            {record && result?.data && (
                <>
                    <div className="support-thread-head">
                        <div className="support-thread-title-row">
                            <h2><span className="support-id-badge">#{record.id}</span> {record.subject}</h2>
                            <div className="support-badges">
                                <span className={`support-pill support-pill-${record.status}`}>{t(states[record.status])}</span>
                                <span className="support-pill">{t(kinds[record.kind])}</span>
                                {record.category && <span className="support-pill support-pill-cat">{record.category}</span>}
                                {staff && <span className="support-pill">UID #{record.ownerId}</span>}
                            </div>
                        </div>
                        {typeof record.rating === 'number' && record.rating >= 1 && (
                            <p className="support-rating-badge">
                                {t('服务评分')}：{formatStars(record.rating)}（{record.rating}/5）{record.ratingComment ? ` · ${record.ratingComment}` : ''}
                            </p>
                        )}
                    </div>

                    <div className="support-actions">
                        {result.data.events.nextBefore && <button onClick={() => setBefore(result.data!.events.nextBefore)}>{t('更早的记录')}</button>}
                        {before && <button onClick={latest}>{t('返回最新记录')}</button>}
                    </div>

                    <ol className="support-events">
                        {result.data.events.items.map(event => (
                            <li key={event.id} className={`support-event support-event-${event.sender}`}>
                                <div className="support-event-meta">
                                    <strong>{t(sender[event.sender])}</strong>
                                    <span className="support-event-action">{t(actions[event.action] || event.action)}</span>
                                    <time dateTime={event.createdAt}>{date(event.createdAt, locale)}</time>
                                </div>
                                {event.body && <EventBody text={event.body} token={token} />}
                            </li>
                        ))}
                    </ol>

                    {!before && result.data.guidance && (
                        <aside className="support-guidance" aria-label={t('首次咨询参考')}>
                            <strong>{t('泠月喵在线答疑')}</strong>
                            {result.data.guidance.topic ? (
                                <>
                                    <RichFaqBody text={t(result.data.guidance.topic.answer)} />
                                    {result.data.guidance.topic.href !== '/support' && <Link to={result.data.guidance.topic.href}>{t('前往相关页面')}</Link>}
                                </>
                            ) : (
                                <p>{t('未匹配到公开解答，已转人工跟进。')}</p>
                            )}
                        </aside>
                    )}

                    {record.kind === 'question' && record.status === 'waiting_staff' && !before && (
                        <p className="support-status" role="status">{t('你可以直接在对话框与泠月喵沟通，或点击下方转为人工工单。')}</p>
                    )}

                    {!before && staff && record.status !== 'resolved' && Boolean(record.supportsApproval) && (
                        <div className="support-approve-bar">
                            <div className="support-approve-head">
                                <strong>{t('业务申请审核')}</strong>
                                {record.category ? (
                                    <span className="support-muted">
                                        {t('申请分类')} <code className="support-inline-code">{record.category}</code> · {t('批准通过后将触发对应履约或协作回执并通知申请人。')}
                                    </span>
                                ) : (
                                    <span className="support-muted">
                                        {t('实时协作申请：批准或驳回结果将自动回流到申请人对话与通知。')}
                                    </span>
                                )}
                            </div>
                            <input
                                maxLength={300}
                                placeholder={t('可选：填写批准备注或驳回原因…')}
                                value={reviewNote}
                                onChange={e => setReviewNote(e.target.value)}
                            />
                            <div className="support-actions">
                                <button
                                    type="button"
                                    className="support-btn-approve"
                                    disabled={write.busy}
                                    onClick={() => void submit('approve', {body: reviewNote.trim()})}
                                >
                                    {t('批准通过')}
                                </button>
                                <button
                                    type="button"
                                    className="support-btn-reject"
                                    disabled={write.busy}
                                    onClick={() => void submit('reject', {body: reviewNote.trim()})}
                                >
                                    {t('驳回')}
                                </button>
                                <button
                                    type="button"
                                    disabled={write.busy}
                                    onClick={() => void submit('resolve')}
                                >
                                    {t(actions.resolve)}
                                </button>
                            </div>
                        </div>
                    )}

                    {!before && (
                        <>
                            <div className="support-actions">
                                {record.status !== 'resolved' && record.kind === 'question' && (
                                    <button disabled={write.busy} onClick={() => void submit('escalate')}>{t(actions.escalate)}</button>
                                )}
                                {(!staff || record.status === 'resolved' || !record.supportsApproval) && (
                                    <button disabled={write.busy} onClick={() => void submit(record.status === 'resolved' ? 'reopen' : 'resolve')}>
                                        {t(record.status === 'resolved' ? actions.reopen : actions.resolve)}
                                    </button>
                                )}
                            </div>
                            {!staff && (record.status !== 'resolved' || !record.rating) && (
                                <div className="support-rating-box">
                                    <strong>{t(record.status === 'resolved' ? '为泠月喵的服务打分' : '确认已解决并为泠月喵打分')}</strong>
                                    <div className="support-stars" role="radiogroup" aria-label={t('五星评分')}>
                                        {[1, 2, 3, 4, 5].map(score => (
                                            <button
                                                key={score}
                                                type="button"
                                                role="radio"
                                                aria-checked={rating === score}
                                                aria-label={`${score}星`}
                                                className={'support-star' + (score <= rating ? ' active' : '')}
                                                onClick={() => setRating(score)}
                                            >★</button>
                                        ))}
                                        <span>{rating}/5</span>
                                    </div>
                                    <input maxLength={500} placeholder={t('写一句评价或建议（可选）')} value={ratingComment} onChange={e => setRatingComment(e.target.value)}/>
                                    <button
                                        type="button"
                                        className="support-primary"
                                        disabled={write.busy}
                                        onClick={() => void submit(record.status === 'resolved' ? 'rate' : 'resolve', {rating, ratingComment: ratingComment.trim() || undefined})}
                                    >
                                        {t(record.status === 'resolved' ? '提交五星评分' : '确认已解决并打分')}
                                    </button>
                                </div>
                            )}
                            {record.status !== 'resolved' && (
                                <form className="support-form" onSubmit={e => {e.preventDefault(); void submit('reply');}}>
                                    <label>{t('回复内容')}<textarea required rows={3} maxLength={4000} value={reply} onChange={e => setReply(e.target.value)}/></label>
                                    <button className="support-primary" disabled={write.busy || !reply.trim()}>{t('发送回复')}</button>
                                </form>
                            )}
                        </>
                    )}
                </>
            )}
            {write.error && <p role="alert" className="support-alert">{t(write.error)}</p>}
        </section>
    );
}

export function Desk({staff, token, compact = false, draftPreset, onClearPreset}: {
    staff: boolean; token: string; compact?: boolean; draftPreset?: DraftPreset | null; onClearPreset?: () => void;
}) {
    const locale = useLocale();
    const base = staff ? '/api/v1/admin/support/cases' : '/api/v1/me/support/cases';
    const rawCaseId = useOptionalQueryParam('caseId');
    const urlCaseId = /^\d+$/.test(rawCaseId) && Number(rawCaseId) > 0 ? Number(rawCaseId) : null;
    const [selected, select] = useState<number | null>(urlCaseId);
    const [compose, setCompose] = useState(false);
    const [status, setStatus] = useState('');
    const [cursors, setCursors] = useState<number[]>([]);
    const [revision, refresh] = useState(0);

    useEffect(() => {
        if (urlCaseId !== null) {
            select(urlCaseId);
            setCompose(false);
        }
    }, [urlCaseId]);

    useEffect(() => {
        if (draftPreset && !staff) {
            setSelectedSafe();
        }
        function setSelectedSafe() {
            select(null);
            setCompose(true);
        }
    }, [draftPreset, staff]);

    const before = cursors[cursors.length - 1];
    const query = new URLSearchParams();
    if (status) query.set('status', status);
    if (before) query.set('before', String(before));
    const result = useRead<Page<Ticket>>(base + '?' + query, token, revision);

    if (selected) {
        return <Thread key={selected} token={token} base={base} id={selected} staff={staff} compact={compact} back={() => {select(null); refresh(r => r + 1);}}/>;
    }
    if (compose) {
        return (
            <Compose
                token={token}
                base={base}
                compact={compact}
                preset={draftPreset}
                done={id => {setCompose(false); onClearPreset?.(); select(id);}}
                cancel={() => {setCompose(false); onClearPreset?.();}}
            />
        );
    }

    const filterTabs: Array<{key: string; label: string}> = [
        {key: '', label: t('全部状态')},
        {key: 'waiting_staff', label: t(states.waiting_staff)},
        {key: 'waiting_user', label: t(states.waiting_user)},
        {key: 'resolved', label: t(states.resolved)},
    ];

    return (
        <section className="support-panel">
            <div className="support-panel-head">
                <div>
                    <h2>{t(staff ? '工单审核队列' : '我的咨询与工单')}</h2>
                    <p className="support-subtitle">
                        {t(staff ? '点击工单查看对话详情，可直接回复、批准通过（触发自动履约）或驳回。' : '查看已提交的咨询与工单进度，或发起新的站方协助请求。')}
                    </p>
                </div>
                <div className="support-actions" style={{margin: 0}}>
                    {!staff && <button className="support-primary" onClick={() => {onClearPreset?.(); setCompose(true);}}>{t('新建咨询或工单')}</button>}
                    <button onClick={() => refresh(r => r + 1)}>{t('刷新')}</button>
                </div>
            </div>

            <div className="support-chips" role="tablist" aria-label={t('按状态筛选')}>
                {filterTabs.map(tab => (
                    <button
                        key={tab.key || 'all'}
                        type="button"
                        role="tab"
                        aria-selected={status === tab.key}
                        className={'support-chip' + (status === tab.key ? ' is-active' : '')}
                        onClick={() => {setStatus(tab.key); setCursors([]);}}
                    >
                        {tab.label}
                    </button>
                ))}
            </div>

            {!result && <p role="status" className="support-muted">{t('加载中')}</p>}
            {result?.error && <p role="alert" className="support-alert">{t(result.error)}</p>}
            {result?.data?.items.length === 0 && <p className="support-empty">{t('当前筛选条件下暂无工单记录')}</p>}

            <ul className="support-list">
                {result?.data?.items.map(row => (
                    <li key={row.id}>
                        <button className="support-ticket-card" onClick={() => select(row.id)}>
                            <div className="support-ticket-top">
                                <strong><span className="support-id-badge">#{row.id}</span> {row.subject}</strong>
                                <span className={`support-pill support-pill-${row.status}`}>{t(states[row.status])}</span>
                            </div>
                            <div className="support-ticket-meta">
                                <span>{t(kinds[row.kind])}</span>
                                {row.category && <span className="support-pill support-pill-cat">{row.category}</span>}
                                {staff && <span>UID #{row.ownerId}</span>}
                                {typeof row.rating === 'number' && row.rating >= 1 && <span className="support-stars-mini">{formatStars(row.rating)}</span>}
                                <time>{date(row.updatedAt, locale)}</time>
                            </div>
                        </button>
                    </li>
                ))}
            </ul>

            {(before || result?.data?.nextBefore) && (
                <div className="support-actions">
                    {before && <button onClick={() => setCursors(v => v.slice(0, -1))}>{t('上一页')}</button>}
                    {result?.data?.nextBefore && <button onClick={() => setCursors(v => [...v, result.data!.nextBefore!])}>{t('下一页')}</button>}
                </div>
            )}
        </section>
    );
}

export default function Support({staff = false}: {staff?: boolean}) {
    useLocale();
    const token = useAuthToken();
    const [draftPreset, setDraftPreset] = useState<DraftPreset | null>(null);
    return (
        <main className={'support-center' + (staff ? ' support-admin' : '')}>
            <SeoHelmet
                title={t(staff ? '帮助与支持 · 后台工单工作台' : '帮助与支持')}
                description={t(staff
                    ? '集中处理访客咨询、扩展业务审批与服务满意度跟进。'
                    : '常见问题自助指南、常用工具下载与私有工单协助中心。')}
                noindex={staff}
            />
            <header className="support-hero" data-tour="support-hero">
                <h1>{t(staff ? '帮助与支持 · 后台工单工作台' : '帮助与支持')}</h1>
                <p className="support-hero-desc">
                    {t(staff
                        ? '集中处理访客咨询、扩展业务审批与服务满意度跟进。'
                        : '常见问题自助指南、常用工具下载与私有工单协助中心。')}
                </p>
                <div className="support-actions" style={{marginTop: 10}}>
                    <button
                        type="button"
                        className="support-primary"
                        onClick={() =>
                            window.dispatchEvent(
                                new CustomEvent('saudade-tour-start', {
                                    detail: {tourId: staff ? 'onboarding-admin' : 'auto'},
                                }),
                            )
                        }
                    >
                        {t(staff ? '启动后台互动导览' : '让泠月喵带我逛一遍')}
                    </button>
                </div>
            </header>
            {!staff && (
                <Knowledge
                    canApply={!!token}
                    onApplyCategory={preset => {
                        setDraftPreset(preset);
                        document.getElementById('support-desk-anchor')?.scrollIntoView({behavior: 'smooth', block: 'start'});
                    }}
                />
            )}
            <div id="support-desk-anchor">
                {token ? (
                    <Desk staff={staff} token={token} draftPreset={draftPreset} onClearPreset={() => setDraftPreset(null)} />
                ) : (
                    <section className="support-panel support-login-card">
                        <h2>{t('我的咨询与工单')}</h2>
                        <p className="support-muted">{t('登录后可发起私有工单、跟踪处理进度，并在个人中心「通知」查收私密审批结果。')}</p>
                        <div className="support-actions">
                            <Link className="support-btn-primary" to="/login?returnTo=support">{t('前往登录')}</Link>
                        </div>
                    </section>
                )}
            </div>
        </main>
    );
}
