import { useMemo } from 'react';
import { Empty, Segmented, Spin, Tag } from 'antd';
import { t as tr, useLocale } from '../../i18n';
import { highlightParts } from '../AggregateSearch/highlight';
import type { FavoriteItem, Mailbox, MessageDraft, MessageItem, MyTalk, NotificationItem } from '../../interface/ProfileType';
import { fmtMinute, snippet, TALK_STATUS } from './format';

export type UcSearchScope = 'all' | 'favorites' | 'talks' | 'notices' | 'mailbox' | 'drafts';

interface UcSearchHit {
    key: string;
    scope: Exclude<UcSearchScope, 'all'>;
    badge: string;
    title: string;
    body: string;
    meta?: string;
    status?: { label: string; color?: string };
    sensitive?: boolean;
    onSelect: () => void;
}

interface UserCenterSearchProps {
    query: string;
    scope: UcSearchScope;
    onScopeChange: (next: UcSearchScope) => void;
    loading: boolean;
    favorites: FavoriteItem[] | null;
    talks: MyTalk[];
    notices: NotificationItem[] | null;
    mailbox: Mailbox | null;
    drafts: MessageDraft[] | null;
    onOpenArticle: (noteId: number) => void;
    onOpenTalk: () => void;
    onOpenNotice: (notice: NotificationItem) => void;
    onOpenMail: (msg: MessageItem, outgoing: boolean) => void;
    onOpenDraft: (draft: MessageDraft) => void;
}

function matchesAllTerms(terms: string[], fields: (string | null | undefined)[]): boolean {
    if (!terms.length) return false;
    const haystack = fields.filter(Boolean).join(' ').toLowerCase();
    return terms.every(term => haystack.includes(term));
}

export default function UserCenterSearch({
    query,
    scope,
    onScopeChange,
    loading,
    favorites,
    talks,
    notices,
    mailbox,
    drafts,
    onOpenArticle,
    onOpenTalk,
    onOpenNotice,
    onOpenMail,
    onOpenDraft,
}: UserCenterSearchProps) {
    useLocale();
    const terms = useMemo(
        () => query.trim().toLowerCase().split(/\s+/).filter(Boolean),
        [query],
    );

    const highlight = (text: string) =>
        highlightParts(text, terms).map((part, idx) =>
            part.match ? <mark key={idx}>{part.text}</mark> : part.text,
        );

    const { hits, counts } = useMemo(() => {
        const list: UcSearchHit[] = [];
        const c = { favorites: 0, talks: 0, notices: 0, mailbox: 0, drafts: 0 };

        for (const f of favorites ?? []) {
            if (matchesAllTerms(terms, [f.title, String(f.noteId)])) {
                c.favorites += 1;
                list.push({
                    key: `fav-${f.noteId}`,
                    scope: 'favorites',
                    badge: tr("收藏"),
                    title: f.title,
                    body: f.status && f.status !== 'public' ? tr("文章当前未公开") : tr("点击阅读收藏文章"),
                    meta: fmtMinute(f.createdAt),
                    onSelect: () => onOpenArticle(f.noteId),
                });
            }
        }

        for (const t of talks) {
            if (matchesAllTerms(terms, [t.content, t.cat, t.rejectReason])) {
                c.talks += 1;
                const st = TALK_STATUS[t.approved] ?? TALK_STATUS[0];
                list.push({
                    key: `talk-${t.id}`,
                    scope: 'talks',
                    badge: tr("留言"),
                    title: t.cat ? `[${t.cat}] ${snippet(t.content)}` : snippet(t.content),
                    body: snippet(t.content),
                    meta: fmtMinute(t.createdAt),
                    status: { label: tr(st.text), color: st.color },
                    onSelect: onOpenTalk,
                });
            }
        }

        for (const n of notices ?? []) {
            const fields = n.isSensitive ? [n.title] : [n.title, n.content];
            if (matchesAllTerms(terms, fields)) {
                c.notices += 1;
                list.push({
                    key: `notice-${n.id}`,
                    scope: 'notices',
                    badge: n.type === 'announcement' ? tr("公告") : tr("通知"),
                    title: n.title || tr("（无标题）"),
                    body: n.isSensitive ? tr("私密内容，点击查看详情") : snippet(n.content),
                    meta: fmtMinute(n.createdAt),
                    status: !n.isRead ? { label: tr("未读"), color: 'magenta' } : n.isImportant ? { label: tr("重要"), color: 'gold' } : undefined,
                    sensitive: !!n.isSensitive,
                    onSelect: () => onOpenNotice(n),
                });
            }
        }

        for (const m of mailbox?.inbox ?? []) {
            const fields = m.isSensitive ? [m.peerName, m.title] : [m.peerName, m.title, m.content];
            if (matchesAllTerms(terms, fields)) {
                c.mailbox += 1;
                list.push({
                    key: `in-${m.id}`,
                    scope: 'mailbox',
                    badge: tr("收件箱"),
                    title: m.title || tr("（无标题）"),
                    body: m.isSensitive ? tr("私密内容，点击查看详情") : snippet(m.content),
                    meta: `${tr("来自 {0}", { "0": m.peerName })} · ${fmtMinute(m.createdAt)}`,
                    status: !m.isRead ? { label: tr("未读"), color: 'magenta' } : m.isImportant ? { label: tr("重要"), color: 'gold' } : undefined,
                    sensitive: !!m.isSensitive,
                    onSelect: () => onOpenMail(m, false),
                });
            }
        }

        for (const m of mailbox?.outbox ?? []) {
            const fields = m.isSensitive ? [m.peerName, m.title] : [m.peerName, m.title, m.content];
            if (matchesAllTerms(terms, fields)) {
                c.mailbox += 1;
                list.push({
                    key: `out-${m.id}`,
                    scope: 'mailbox',
                    badge: tr("发件箱"),
                    title: m.title || tr("（无标题）"),
                    body: m.isSensitive ? tr("私密内容，点击查看详情") : snippet(m.content),
                    meta: `${tr("发给 {0}", { "0": m.peerName })} · ${fmtMinute(m.createdAt)}`,
                    sensitive: !!m.isSensitive,
                    onSelect: () => onOpenMail(m, true),
                });
            }
        }

        for (const d of drafts ?? []) {
            if (matchesAllTerms(terms, [d.toUsername, d.title, d.content])) {
                c.drafts += 1;
                list.push({
                    key: `draft-${d.id}`,
                    scope: 'drafts',
                    badge: tr("草稿箱"),
                    title: d.title || tr("（无标题）"),
                    body: snippet(d.content),
                    meta: `${d.toUsername ? tr("发给 {0}", { "0": d.toUsername }) : tr("（还没填收件人）")} · ${fmtMinute(d.updatedAt)}`,
                    onSelect: () => onOpenDraft(d),
                });
            }
        }

        return { hits: list, counts: c };
    }, [terms, favorites, talks, notices, mailbox, drafts, onOpenArticle, onOpenTalk, onOpenNotice, onOpenMail, onOpenDraft]);

    const visibleHits = scope === 'all' ? hits : hits.filter(h => h.scope === scope);
    const total = hits.length;

    return (
        <div className="ucPane ucSearchResults" role="region" aria-label={tr("个人中心搜索结果")}>
            <div className="ucSearchScopeBar">
                <Segmented
                    size="small"
                    value={scope}
                    onChange={v => onScopeChange(v as UcSearchScope)}
                    options={[
                        { value: 'all', label: `${tr("全部")} (${total})` },
                        { value: 'favorites', label: `${tr("收藏")} (${counts.favorites})` },
                        { value: 'talks', label: `${tr("留言")} (${counts.talks})` },
                        { value: 'notices', label: `${tr("通知")} (${counts.notices})` },
                        { value: 'mailbox', label: `${tr("信箱")} (${counts.mailbox})` },
                        { value: 'drafts', label: `${tr("草稿箱")} (${counts.drafts})` },
                    ]}
                />
                {loading && <Spin size="small" />}
            </div>

            {visibleHits.length === 0 ? (
                <Empty
                    image={Empty.PRESENTED_IMAGE_SIMPLE}
                    description={loading ? tr("正在读取结果…") : tr("没有找到匹配的个人记录")}
                />
            ) : (
                <div className="ucSearchList" role="list">
                    {visibleHits.map(hit => (
                        <button
                            key={hit.key}
                            type="button"
                            className="ucSearchRow"
                            onClick={hit.onSelect}
                        >
                            <div className="ucSearchRowTop">
                                <span className={`ucSearchBadge is-${hit.scope}`}>{hit.badge}</span>
                                <span className="ucSearchRowTitle">{highlight(hit.title)}</span>
                                {hit.status && (
                                    <Tag color={hit.status.color} style={{ marginInlineEnd: 0 }}>
                                        {hit.status.label}
                                    </Tag>
                                )}
                                {hit.meta && <span className="ucSearchRowMeta">{hit.meta}</span>}
                            </div>
                            <div className={`ucSearchRowBody${hit.sensitive ? ' isSensitive' : ''}`}>
                                {hit.sensitive ? hit.body : highlight(hit.body)}
                            </div>
                        </button>
                    ))}
                </div>
            )}
        </div>
    );
}
