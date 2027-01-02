import { useEffect, useMemo, useRef, useState } from 'react';
import { Empty, Modal, Spin, Tag } from 'antd';
import { CloseOutlined, SearchOutlined } from '@ant-design/icons';
import { useLazyAdminSearchQuery, type AdminSearchItem } from '../../apis/adminApi';
import { highlightParts } from '../AggregateSearch/highlight';
import './index.scss';

interface QuickEntry {
    id: string;
    title: string;
    desc: string;
    route: string;
    keywords: string[];
}

const ADMIN_QUICK_ENTRIES: QuickEntry[] = [
    { id: 'nav-home', title: '控制台首页 / 后台待办', desc: '站内总览、待办清单与最近更新', route: '/dashboard', keywords: ['首页', '控制台', '待办', 'todo', 'home', 'dashboard'] },
    { id: 'nav-analytics-notes', title: '数据统计 · 文章数据', desc: '阅读量、点赞、收藏趋势分析', route: '/dashboard/analytics?tab=notes', keywords: ['统计', '数据', '阅读量', '报表', 'analytics', 'stats'] },
    { id: 'nav-analytics-users', title: '数据统计 · 用户活跃', desc: '活跃用户与对话额度分布', route: '/dashboard/analytics?tab=users', keywords: ['用户统计', '活跃', 'analytics', 'users'] },
    { id: 'nav-analytics-support', title: '数据统计 · 工单报表', desc: '客服工单满意度与响应趋势', route: '/dashboard/analytics?tab=support', keywords: ['工单统计', '评分', 'support', 'analytics'] },
    { id: 'nav-notes', title: '文章管理', desc: '查看、筛选、发布或编辑全部文章与草稿', route: '/dashboard/notes', keywords: ['文章', '草稿', '私密', '公开', 'notes', 'articles'] },
    { id: 'nav-newnote', title: '写新文章', desc: '打开 Markdown 编辑器创作新文章', route: '/dashboard/notes/newnote', keywords: ['写文章', '新建文章', '编辑器', 'newnote', 'write'] },
    { id: 'nav-categories', title: '分类管理', desc: '维护文章分类名称、路径、图标与配色', route: '/dashboard/notes/allcategorize', keywords: ['分类', '栏目', 'category', 'categories'] },
    { id: 'nav-tags', title: '标签管理', desc: '维护一级主标签与二级子标签及配色', route: '/dashboard/notes/alltags', keywords: ['标签', 'tag', 'tags'] },
    { id: 'nav-talks', title: '说说管理', desc: '发布与管理站内日常动态说说', route: '/dashboard/comments', keywords: ['说说', '动态', '碎碎念', 'talk', 'talks'] },
    { id: 'nav-albums', title: '图库与相册 / AI 生图', desc: '管理本地与 R2 图片、相册目录与 AI 生图任务', route: '/dashboard/albums', keywords: ['图库', '相册', '图片', '封面', 'ai生图', 'gallery', 'albums', 'r2'] },
    { id: 'nav-announcement', title: '站点公告管理', desc: '发布、编辑、置顶与删除全站公告', route: '/dashboard/announcement', keywords: ['公告', '置顶公告', 'announcement'] },
    { id: 'nav-users', title: '用户账号管理', desc: '创建账号、调整角色、重置密码、冻结/禁言', route: '/dashboard/users?tab=accounts', keywords: ['用户', '账号', '角色', '冻结', '禁言', 'users', 'accounts'] },
    { id: 'nav-board', title: '河灯留言审核', desc: '审核、驳回或管理河灯留言板内容', route: '/dashboard/users?tab=review', keywords: ['河灯', '留言', '留言审核', 'board', 'guestbook'] },
    { id: 'nav-comment', title: '文章评论审核', desc: '审核、删除评论及调整风控阈值', route: '/dashboard/users?tab=comment', keywords: ['评论', '评论审核', '风控', 'comment', 'comments'] },
    { id: 'nav-quota', title: '对话额度申请', desc: '审批用户提交的对话额度重置申请', route: '/dashboard/users?tab=quota', keywords: ['额度', '配额', '额度申请', 'quota'] },
    { id: 'nav-support', title: '客服工作台 / 工单队列', desc: '处理用户咨询与人工介入工单', route: '/dashboard/support', keywords: ['客服', '工单', '咨询', 'support', 'ticket'] },
    { id: 'nav-settings-site', title: '站点设置 · 站点信息', desc: '修改博客标题、简介、作者名、ICP 备案与版权', route: '/dashboard/usercontrol?tab=1', keywords: ['设置', '站点信息', '标题', '备案', 'icp', 'settings'] },
    { id: 'nav-settings-social', title: '站点设置 · 社交媒体', desc: '配置 GitHub、Bilibili、Email、QQ 社交链接', route: '/dashboard/usercontrol?tab=2', keywords: ['社交', 'github', 'bilibili', 'email', 'qq', 'social'] },
    { id: 'nav-settings-r2', title: '站点设置 · 图库 R2 存储', desc: '查看与配置 Cloudflare R2 对象存储用量', route: '/dashboard/usercontrol?tab=4', keywords: ['存储', 'r2', '对象存储', 'cloudflare', 'storage'] },
];

const STATUS_STYLE: Record<string, { label: string; color?: string }> = {
    public: { label: '公开', color: 'green' },
    published: { label: '公开', color: 'green' },
    private: { label: '私密', color: 'purple' },
    draft: { label: '草稿', color: 'default' },
    approved: { label: '已通过', color: 'green' },
    pending: { label: '待审核', color: 'gold' },
    rejected: { label: '未通过', color: 'red' },
    deleted: { label: '已删除', color: 'default' },
    frozen: { label: '已冻结', color: 'red' },
    waiting_staff: { label: '待处理', color: 'gold' },
    waiting_user: { label: '待回复', color: 'blue' },
    resolved: { label: '已解决', color: 'green' },
    open: { label: '进行中', color: 'processing' },
    done: { label: '已完成', color: 'success' },
    folder: { label: '相册', color: 'cyan' },
    image: { label: '图片', color: 'blue' },
};

interface FlatRow {
    key: string;
    groupLabel: string;
    groupKind: string;
    title: string;
    snippet: string;
    status?: string | null;
    meta?: string | null;
    route: string;
}

interface AdminSearchModalProps {
    open: boolean;
    initialQuery?: string;
    isDark: boolean;
    onClose: () => void;
    onNavigate: (route: string) => void;
}

export default function AdminSearchModal({
    open,
    initialQuery = '',
    isDark,
    onClose,
    onNavigate,
}: AdminSearchModalProps) {
    const [keyword, setKeyword] = useState(initialQuery);
    const [selectedKind, setSelectedKind] = useState<string>('all');
    const [activeIndex, setActiveIndex] = useState(0);
    const [composing, setComposing] = useState(false);
    const [debouncedQuery, setDebouncedQuery] = useState('');
    const [trigger, result] = useLazyAdminSearchQuery();
    const inputRef = useRef<HTMLInputElement>(null);
    const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
    const reqRef = useRef<ReturnType<typeof trigger> | null>(null);

    useEffect(() => {
        if (!open) return;
        if (initialQuery) setKeyword(initialQuery);
        setSelectedKind('all');
        setActiveIndex(0);
        const focusTimer = window.setTimeout(() => inputRef.current?.focus(), 40);
        return () => window.clearTimeout(focusTimer);
    }, [open, initialQuery]);

    const query = keyword.trim();

    useEffect(() => {
        if (!open || !query || composing) {
            setDebouncedQuery('');
            return;
        }
        timerRef.current = setTimeout(() => {
            timerRef.current = null;
            setDebouncedQuery(query);
            reqRef.current = trigger({ q: query, limit: 8 }, true);
        }, 200);
        return () => {
            if (timerRef.current !== null) clearTimeout(timerRef.current);
            timerRef.current = null;
            reqRef.current?.abort();
        };
    }, [open, query, composing, trigger]);

    const navMatches = useMemo<FlatRow[]>(() => {
        if (!query) return [];
        const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
        return ADMIN_QUICK_ENTRIES.filter(entry => {
            const hay = `${entry.title} ${entry.desc} ${entry.keywords.join(' ')} ${entry.route}`.toLowerCase();
            return terms.every(t => hay.includes(t));
        }).map(entry => ({
            key: entry.id,
            groupKind: 'navigation',
            groupLabel: '页面与设置',
            title: entry.title,
            snippet: entry.desc,
            route: entry.route,
        }));
    }, [query]);

    const serverData = result.currentData && result.currentData.query === query ? result.currentData : undefined;
    const serverGroups = useMemo(() => serverData?.groups ?? [], [serverData]);
    const debouncePending = query.length > 0 && debouncedQuery !== query;

    const tabs = useMemo(() => {
        const list: { kind: string; label: string; count: number }[] = [];
        const serverTotal = serverData?.total ?? 0;
        list.push({ kind: 'all', label: '全部', count: navMatches.length + serverTotal });
        if (navMatches.length > 0) {
            list.push({ kind: 'navigation', label: '页面与设置', count: navMatches.length });
        }
        for (const g of serverGroups) {
            if (g.items.length > 0) {
                list.push({ kind: g.kind, label: g.label, count: g.items.length });
            }
        }
        return list;
    }, [navMatches.length, serverData, serverGroups]);

    const flatRows = useMemo<FlatRow[]>(() => {
        const rows: FlatRow[] = [];
        if (selectedKind === 'all' || selectedKind === 'navigation') {
            rows.push(...navMatches);
        }
        for (const g of serverGroups) {
            if (selectedKind !== 'all' && selectedKind !== g.kind) continue;
            for (const item of g.items as AdminSearchItem[]) {
                rows.push({
                    key: `${g.kind}-${item.id}-${item.route}`,
                    groupKind: g.kind,
                    groupLabel: g.label,
                    title: item.title,
                    snippet: item.snippet,
                    status: item.status,
                    meta: item.meta,
                    route: item.route,
                });
            }
        }
        return rows;
    }, [navMatches, serverGroups, selectedKind]);

    const safeIndex = flatRows.length ? Math.min(activeIndex, flatRows.length - 1) : 0;
    const marks = serverData?.terms?.length ? serverData.terms : query.split(/\s+/).filter(Boolean);
    const highlight = (text: string) =>
        highlightParts(text, marks).map((p, i) => (p.match ? <mark key={i}>{p.text}</mark> : p.text));

    useEffect(() => {
        if (!open || !flatRows.length) return;
        document.getElementById(`admin-search-row-${safeIndex}`)?.scrollIntoView?.({ block: 'nearest' });
    }, [open, safeIndex, flatRows.length]);

    const handleSelect = (route: string) => {
        onClose();
        onNavigate(route);
    };

    const fetching = !!query && (composing || result.isFetching);

    return (
        <Modal
            open={open}
            onCancel={onClose}
            footer={null}
            closable={false}
            focusTriggerAfterClose={false}
            width="min(92vw, 760px)"
            rootClassName={`adminSearchModal${isDark ? ' isDark' : ''}`}
            styles={{ body: { padding: 0 } }}
            destroyOnClose={false}
        >
            <div className="adminSearchBox" role="dialog" aria-label="后台全局搜索">
                <div className="adminSearchHeader">
                    <SearchOutlined className="adminSearchIcon" />
                    <input
                        ref={inputRef}
                        type="text"
                        className="adminSearchInput"
                        placeholder="搜索后台全部内容：文章、草稿、说说、评论、留言、用户、标签、公告、工单、图库、设置…"
                        maxLength={120}
                        value={keyword}
                        onChange={(e) => {
                            setKeyword(e.target.value);
                            setSelectedKind('all');
                            setActiveIndex(0);
                        }}
                        onCompositionStart={() => setComposing(true)}
                        onCompositionEnd={() => setComposing(false)}
                        onKeyDown={(e) => {
                            if (e.nativeEvent.isComposing || composing) return;
                            if (e.key === 'ArrowDown' && flatRows.length) {
                                e.preventDefault();
                                setActiveIndex((safeIndex + 1) % flatRows.length);
                            } else if (e.key === 'ArrowUp' && flatRows.length) {
                                e.preventDefault();
                                setActiveIndex((safeIndex + flatRows.length - 1) % flatRows.length);
                            } else if (e.key === 'Enter' && flatRows[safeIndex]) {
                                e.preventDefault();
                                handleSelect(flatRows[safeIndex].route);
                            }
                        }}
                    />
                    {fetching && <Spin size="small" />}
                    {keyword && (
                        <button
                            type="button"
                            className="adminSearchClear"
                            aria-label="清空后台搜索"
                            onClick={() => {
                                setKeyword('');
                                setSelectedKind('all');
                                setActiveIndex(0);
                                inputRef.current?.focus();
                            }}
                        >
                            <CloseOutlined />
                        </button>
                    )}
                    <button type="button" className="adminSearchEsc" onClick={onClose}>
                        ESC
                    </button>
                </div>

                {query && tabs.length > 1 && (
                    <div className="adminSearchChips" role="tablist" aria-label="按内容类型筛选">
                        {tabs.map(t => (
                            <button
                                key={t.kind}
                                type="button"
                                role="tab"
                                aria-selected={selectedKind === t.kind}
                                className={`adminSearchChip${selectedKind === t.kind ? ' isActive' : ''}`}
                                onClick={() => {
                                    setSelectedKind(t.kind);
                                    setActiveIndex(0);
                                }}
                            >
                                {t.label} <span>{t.count}</span>
                            </button>
                        ))}
                    </div>
                )}

                <div className="adminSearchBody">
                    {!query ? (
                        <div className="adminSearchQuick">
                            <div className="adminSearchSectionTitle">快捷入口（输入任意关键词或 ID 搜索后台全部内容）</div>
                            <div className="adminSearchQuickGrid">
                                {ADMIN_QUICK_ENTRIES.slice(0, 12).map(item => (
                                    <button
                                        key={item.id}
                                        type="button"
                                        className="adminQuickCard"
                                        onClick={() => handleSelect(item.route)}
                                    >
                                        <span className="adminQuickTitle">{item.title}</span>
                                        <span className="adminQuickDesc">{item.desc}</span>
                                    </button>
                                ))}
                            </div>
                        </div>
                    ) : result.isError && !fetching && !debouncePending && flatRows.length === 0 ? (
                        <div className="adminSearchEmpty">
                            <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="搜索服务暂时不可用，请重试" />
                        </div>
                    ) : flatRows.length === 0 && !fetching && !debouncePending ? (
                        <div className="adminSearchEmpty">
                            <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={`后台未找到与「${query}」相关的内容`} />
                        </div>
                    ) : (
                        <div className="adminSearchList" role="listbox" aria-label="后台搜索结果">
                            {flatRows.map((row, idx) => {
                                const st = row.status ? STATUS_STYLE[row.status] ?? { label: row.status } : null;
                                return (
                                    <button
                                        key={row.key}
                                        id={`admin-search-row-${idx}`}
                                        type="button"
                                        role="option"
                                        aria-selected={idx === safeIndex}
                                        className={`adminSearchRow${idx === safeIndex ? ' isSelected' : ''}`}
                                        onMouseEnter={() => setActiveIndex(idx)}
                                        onClick={() => handleSelect(row.route)}
                                    >
                                        <div className="adminSearchRowTop">
                                            <span className={`adminSearchKind is-${row.groupKind}`}>{row.groupLabel}</span>
                                            <span className="adminSearchRowTitle">{highlight(row.title)}</span>
                                            {st && <Tag color={st.color} style={{ marginInlineEnd: 0 }}>{st.label}</Tag>}
                                            {row.meta && <span className="adminSearchRowMeta">{row.meta}</span>}
                                        </div>
                                        {row.snippet && (
                                            <div className="adminSearchRowSnippet">{highlight(row.snippet)}</div>
                                        )}
                                    </button>
                                );
                            })}
                        </div>
                    )}
                </div>

                <div className="adminSearchFooter">
                    <span><kbd>↑</kbd><kbd>↓</kbd> 选择</span>
                    <span><kbd>Enter</kbd> 直达</span>
                    <span><kbd>Esc</kbd> 关闭</span>
                    <span><kbd>Ctrl</kbd>+<kbd>K</kbd> 唤起</span>
                    {query && serverData && (
                        <span className="adminSearchCount">共命中 {navMatches.length + serverData.total} 条</span>
                    )}
                </div>
            </div>
        </Modal>
    );
}
