import React, {Suspense, lazy, useMemo, useState} from "react";
import {Button, Card, Collapse, Empty, Segmented, Spin, Statistic, Table, Tag, Tabs} from "antd";
import type {TabsProps} from "antd";
import type {ColumnsType} from 'antd/es/table';
import {useSearchParams} from "react-router-dom";
import CountUpDefault from "react-countup";
import { cjsDefault } from "../../../utils/cjsDefault";
import './index.sass'
import {
    useNotePeriodReportQuery,
    useNoteStatsReportQuery,
    useSupportStatsReportQuery,
    useUserStatsReportQuery,
} from "../../../apis/adminApi";
import type {
    DailyRow,
    NoteRankRow,
    NoteStatsReport,
    PeriodKind,
    PeriodReport,
    PeriodRow,
    SupportCaseSummaryRow,
    SupportCategoryCount,
    SupportDailyRow,
    SupportRatingBucket,
    SupportStatsReport,
    UserActivityRow,
    UserStatsReport,
} from "../../../interface/NoteStatsType";
import {useIsDarkMode} from "../../../theme";

// 规范化 react-countup 的 CommonJS 默认导出。
const CountUp = cjsDefault(CountUpDefault)
const TrendChart = lazy(() => import('./TrendChart'))

/** 后端字段逐个过一道类型闸。`GET` 回来的是运行时数据，直接 `.map()`
 *  会在形状不对时把整棵子树炸掉（后台页面宁可少渲染一块，也不能白屏）。 */
const asRows = (v: unknown): NoteRankRow[] =>
    (Array.isArray(v) ? v : []).filter(
        (r): r is NoteRankRow => !!r && typeof r === 'object' && typeof (r as NoteRankRow).title === 'string'
    );

const asDaily = (v: unknown): DailyRow[] =>
    (Array.isArray(v) ? v : []).filter(
        (d): d is DailyRow => !!d && typeof d === 'object' && typeof (d as DailyRow).date === 'string'
    );

const asPeriods = (v: unknown): PeriodRow[] =>
    (Array.isArray(v) ? v : []).filter(
        (p): p is PeriodRow => !!p && typeof p === 'object' && typeof (p as PeriodRow).key === 'string'
    );

const asUsers = (v: unknown): UserActivityRow[] =>
    (Array.isArray(v) ? v : []).filter(
        (u): u is UserActivityRow => !!u && typeof u === 'object' && typeof (u as UserActivityRow).id === 'number'
    );

const asSupportCategories = (v: unknown): SupportCategoryCount[] =>
    (Array.isArray(v) ? v : []).filter(
        (c): c is SupportCategoryCount => !!c && typeof c === 'object' && typeof (c as SupportCategoryCount).category === 'string'
    );

const asSupportRatings = (v: unknown): SupportRatingBucket[] =>
    (Array.isArray(v) ? v : []).filter(
        (r): r is SupportRatingBucket => !!r && typeof r === 'object' && typeof (r as SupportRatingBucket).stars === 'number'
    );

const asSupportDaily = (v: unknown): SupportDailyRow[] =>
    (Array.isArray(v) ? v : []).filter(
        (d): d is SupportDailyRow => !!d && typeof d === 'object' && typeof (d as SupportDailyRow).date === 'string'
    );

const asSupportCases = (v: unknown): SupportCaseSummaryRow[] =>
    (Array.isArray(v) ? v : []).filter(
        (c): c is SupportCaseSummaryRow => !!c && typeof c === 'object' && typeof (c as SupportCaseSummaryRow).id === 'number'
    );

const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);

/** 千分位。列表里的数字不会到百万级，但同一列宽度对齐要靠它（配 `.akRankNum` 的 tabular-nums）。 */
const fmt = (v: number): string => v.toLocaleString('en-US');

/** 粒度的可选项与默认期数。**`limit` 与后端 `Granularity::default_limit` 同值**——
 *  两边不一致时页面会"少一期"且从界面上看不出来。改一侧必须同时改另一侧。 */
const KINDS: { value: PeriodKind; label: string; limit: number; unit: string }[] = [
    {value: 'week', label: '周报', limit: 12, unit: '周'},
    {value: 'month', label: '月报', limit: 12, unit: '月'},
    {value: 'year', label: '年报', limit: 5, unit: '年'},
];

/** 排行榜一块：HTML 列表，不是图表。条宽按本块最大值归一 —— 四块各归各的，
 *  阅读量与点赞量本来就不在一个量级上，共用一把尺子会让点赞全成一条线。 */
const rankPanel = (
    title: string,
    rows: NoteRankRow[],
    metric: 'views' | 'likes' | 'favorites' | 'comments',
    accent: string,
    accentDark: string,
) => {
    const max = rows.reduce((m, r) => Math.max(m, num(r[metric])), 0)
    return (
        <div className="akPanel" style={{"--ak-accent": accent, "--ak-accent-dark": accentDark} as React.CSSProperties}>
            <h3>{title}</h3>
            {rows.length === 0 ? (
                <Empty description="还没有数据" image={Empty.PRESENTED_IMAGE_SIMPLE}/>
            ) : (
                    <ol className="akRank">
                        {rows.map((r, i) => (
                            <li key={r.noteId}>
                                <span className={`akRankNo${i < 3 ? ` is-top-${i + 1}` : ''}`}>{i + 1}</span>
                                <span className="akRankBody">
                                <a className="akRankTitle" href={`/article/${r.noteId}`} target="_blank"
                                   rel="noreferrer" title={r.title}>{r.title}</a>
                                <span className="akRankBar">
                                    <span className="akRankBarFill"
                                          style={{width: max > 0 ? `${Math.max(2, (num(r[metric]) / max) * 100)}%` : '2%'}}/>
                                </span>
                            </span>
                            <span className="akRankNum">{fmt(num(r[metric]))}</span>
                        </li>
                    ))}
                </ol>
            )}
        </div>
    )
}

const errText = (error: unknown, fallback: string): string =>
    error && typeof error === 'object' && 'message' in error && typeof error.message === 'string'
        ? error.message : fallback;

/* * 页签一：文章数据 */
const NoteData = () => {
    const isDarkMode = useIsDarkMode()
    const [kind, setKind] = useState<PeriodKind>('week')
    const limit = KINDS.find((k) => k.value === kind)?.limit ?? 12

    const reportQuery = useNoteStatsReportQuery()
    const periodQuery = useNotePeriodReportQuery({ kind, limit })

    const report = useMemo<NoteStatsReport | null>(() => {
        const d = reportQuery.data
        if (!d) return null
        return {
            generatedAt: typeof d.generatedAt === 'string' ? d.generatedAt : '',
            totalViews: num(d.totalViews),
            totalLikes: num(d.totalLikes),
            totalFavorites: num(d.totalFavorites),
            totalComments: num(d.totalComments),
            topViewed: asRows(d.topViewed),
            topLiked: asRows(d.topLiked),
            topFavorited: asRows(d.topFavorited),
            topCommented: asRows(d.topCommented),
            daily: asDaily(d.daily),
            dailyWindow: d.dailyWindow,
        }
    }, [reportQuery.data])

    const periods = useMemo<PeriodReport | null>(() => {
        const d = periodQuery.data
        if (!d) return null
        return {
            generatedAt: typeof d.generatedAt === 'string' ? d.generatedAt : '',
            kind,
            since: typeof d.since === 'string' ? d.since : null,
            periods: asPeriods(d.periods).map((p) => ({...p, topNotes: asRows(p.topNotes)})),
        }
    }, [periodQuery.data, kind])

    const loading = reportQuery.isFetching
    const err = reportQuery.isError && !report ? errText(reportQuery.error, '报表加载失败，请稍后再试') : ''
    const pLoading = periodQuery.isFetching
    const pErr = periodQuery.isError && !periods ? errText(periodQuery.error, '分期报表加载失败，请稍后再试') : ''
    const load = () => { void reportQuery.refetch(); void periodQuery.refetch() }

    const trendData = (report?.daily ?? []).flatMap((d) => [
        {date: d.date, type: '阅读量', value: num(d.views)},
        {date: d.date, type: '点赞量', value: num(d.likes)},
        {date: d.date, type: '收藏量', value: num(d.favorites)},
        {date: d.date, type: '讨论量', value: num(d.comments)},
    ])

    return (
        <div className="akPane">
            <div className="akHead">
                <div className="akHeadMeta">
                    {report?.generatedAt && <span>统计时间：{report.generatedAt}</span>}
                    <Tag color="blue">只统计当前可见文章</Tag>
                    <Button size="small" onClick={load} loading={loading}>刷新</Button>
                </div>
            </div>

            {err ? (
                <div className="akErr">
                    <p>{err}</p>
                    <Button size="small" onClick={load}>重试</Button>
                </div>
            ) : loading && !report ? (
                <div className="akLoading"><Spin/></div>
            ) : (
                <>
                    <div className="akSummary">
                        <Card className="akCard" style={{"--ak-bg": '#dbe7f5', "--ak-bg-dark": 'rgba(120, 170, 230, 0.16)'} as React.CSSProperties}>
                            <Statistic title="总阅读量" value={report?.totalViews ?? 0}
                                       formatter={(v) => <CountUp end={Number(v)} separator=","/>}/>
                        </Card>
                        <Card className="akCard" style={{"--ak-bg": '#fbcbd5', "--ak-bg-dark": 'rgba(251, 203, 213, 0.16)'} as React.CSSProperties}>
                            <Statistic title="总点赞量" value={report?.totalLikes ?? 0}
                                       formatter={(v) => <CountUp end={Number(v)} separator=","/>}/>
                        </Card>
                        <Card className="akCard" style={{"--ak-bg": '#e6e0c4', "--ak-bg-dark": 'rgba(226, 214, 160, 0.16)'} as React.CSSProperties}>
                            <Statistic title="总收藏量" value={report?.totalFavorites ?? 0}
                                       formatter={(v) => <CountUp end={Number(v)} separator=","/>}/>
                        </Card>
                        <Card className="akCard" style={{"--ak-bg": '#d9ecec', "--ak-bg-dark": 'rgba(140, 215, 215, 0.16)'} as React.CSSProperties}>
                            <Statistic title="总讨论量" value={report?.totalComments ?? 0}
                                       formatter={(v) => <CountUp end={Number(v)} separator=","/>}/>
                        </Card>
                    </div>

                    <div className="akPanels">
                        {rankPanel('阅读量 Top 10', report?.topViewed ?? [], 'views', '#4a54b8', '#a9b1f0')}
                        {rankPanel('点赞量 Top 10', report?.topLiked ?? [], 'likes', '#b03a63', '#f2a6c0')}
                        {rankPanel('收藏量 Top 10', report?.topFavorited ?? [], 'favorites', '#8a6a1f', '#e0c98a')}
                        {rankPanel('讨论量 Top 10', report?.topCommented ?? [], 'comments', '#1f7a6a', '#7fd4c4')}
                    </div>

                    <div className="akPanel akPanelWide">
                        <h3>最近 30 天趋势{report?.dailyWindow && (
                            <small>（{report.dailyWindow.start} 至 {report.dailyWindow.end}）</small>
                        )}</h3>
                        {(report?.daily ?? []).length > 0 && (
                            <div className="akChartPills">
                                <span>30 日合计</span>
                                <span>阅读 {fmt((report?.daily ?? []).reduce((s, d) => s + num(d.views), 0))}</span>
                                <span>点赞 {fmt((report?.daily ?? []).reduce((s, d) => s + num(d.likes), 0))}</span>
                                <span>收藏 {fmt((report?.daily ?? []).reduce((s, d) => s + num(d.favorites), 0))}</span>
                                <span>讨论 {fmt((report?.daily ?? []).reduce((s, d) => s + num(d.comments), 0))}</span>
                            </div>
                        )}
                        <div className="akChart">
                            {trendData.length === 0
                                ? <div className="akChartEmpty"><Empty description="还没有数据" image={Empty.PRESENTED_IMAGE_SIMPLE}/></div>
                                : (
                                    <Suspense fallback={<div className="akLoading"><Spin/></div>}>
                                        <TrendChart data={trendData} isDarkMode={isDarkMode}/>
                                    </Suspense>
                                )}
                        </div>
                    </div>

                    <div className="akPanel akPanelWide akPeriods">
                        <div className="akPeriodsHead">
                            <h3>周报 / 月报 / 年报</h3>
                            <Segmented
                                size="small"
                                value={kind}
                                onChange={(v) => setKind(v as PeriodKind)}
                                options={KINDS.map((k) => ({value: k.value, label: k.label}))}
                            />
                        </div>
                        {pErr ? (
                            <div className="akErr">
                                <p>{pErr}</p>
                                <Button size="small" onClick={() => { void periodQuery.refetch() }}>重试</Button>
                            </div>
                        ) : pLoading && !periods ? (
                            <div className="akLoading"><Spin/></div>
                        ) : !periods || periods.periods.length === 0 ? (
                            // 与"本期没有数据"分开说：这里是**一行记录都还没有**
                            <Empty
                                image={Empty.PRESENTED_IMAGE_SIMPLE}
                                description={periods?.since
                                    ? `统计从 ${periods.since} 开始，还没有满一${KINDS.find((k) => k.value === kind)?.unit}`
                                    : '还没有统计数据'}
                            />
                        ) : (
                            <Collapse
                                ghost
                                className="akPeriodList"
                                items={periods.periods.map((p) => ({
                                    key: p.key,
                                    label: (
                                        <span className="akPeriodRow">
                                            <span className="akPeriodLabel">
                                                {p.label}
                                                {p.partial && <Tag color="orange" className="akPartial">部分统计</Tag>}
                                            </span>
                                            <span className="akPeriodNums">
                                                <span>阅读 {fmt(p.views)}</span>
                                                <span>点赞 {fmt(p.likes)}</span>
                                                <span>收藏 {fmt(p.favorites)}</span>
                                                <span>讨论 {fmt(p.comments)}</span>
                                            </span>
                                        </span>
                                    ),
                                    children: p.topNotes.length === 0 ? (
                                        <Empty
                                            image={Empty.PRESENTED_IMAGE_SIMPLE}
                                            description={`这一${KINDS.find((k) => k.value === kind)?.unit}没有数据`}
                                        />
                                    ) : (
                                        <ol className="akRank">
                                            {p.topNotes.map((r, i) => (
                                                <li key={r.noteId}>
                                                    <span className="akRankNo">{i + 1}</span>
                                                    <span className="akRankBody">
                                                        <a className="akRankTitle" href={`/article/${r.noteId}`}
                                                           target="_blank" rel="noreferrer" title={r.title}>{r.title}</a>
                                                    </span>
                                                    <span className="akRankNums">
                                                        <span>阅读 {fmt(num(r.views))}</span>
                                                        <span>点赞 {fmt(num(r.likes))}</span>
                                                        <span>收藏 {fmt(num(r.favorites))}</span>
                                                        <span>讨论 {fmt(num(r.comments))}</span>
                                                    </span>
                                                </li>
                                            ))}
                                        </ol>
                                    ),
                                }))}
                            />
                        )}
                    </div>
                </>
            )}
        </div>
    )
}

/** 用户活动明细的列。**定在组件外面**：写在 JSX 里每轮渲染都会新建一份数组，
 *  而 antd 的 Table 会因此认定列变了（本页数据量小，但同页的趋势图已经在盯着渲染次数）。 */
const USER_COLUMNS: ColumnsType<UserActivityRow> = [
    {title: '用户', dataIndex: 'name', ellipsis: true},
    {title: '角色', dataIndex: 'role', width: 110},
    {title: '会话数', dataIndex: 'conversations', width: 100, align: 'right', render: (v: number) => fmt(num(v))},
    {title: '消息数', dataIndex: 'messages', width: 100, align: 'right', render: (v: number) => fmt(num(v))},
    {title: '讨论数', dataIndex: 'comments', width: 100, align: 'right', render: (v: number) => fmt(num(v))},
    {
        title: '最近活动', dataIndex: 'lastActiveAt', width: 170,
        // null = 既无会话也无消息。**显示「无活动」而不是空白**：
        // 空白会被读成"渲染坏了"（stats.rs 的口径原话）
        render: (v: string | null) => v ?? <span className="akMuted">无活动</span>,
    },
]

/* * 页签二：用户活跃 */
const UserActivity = () => {
    const query = useUserStatsReportQuery()
    const data = useMemo<UserStatsReport | null>(() => {
        const d = query.data
        if (!d) return null
        return {
            generatedAt: typeof d.generatedAt === 'string' ? d.generatedAt : '',
            roleCounts: Array.isArray(d.roleCounts) ? d.roleCounts : [],
            totalUsers: num(d.totalUsers),
            totalConversations: num(d.totalConversations),
            totalMessages: num(d.totalMessages),
            totalExecutions: num(d.totalExecutions),
            totalComments: num(d.totalComments),
            activeUsers7d: num(d.activeUsers7d),
            activeUsers30d: num(d.activeUsers30d),
            listedUsers: num(d.listedUsers),
            users: asUsers(d.users),
        }
    }, [query.data])
    const loading = query.isFetching
    const err = query.isError && !data ? errText(query.error, '用户报表加载失败，请稍后再试') : ''
    const load = () => { void query.refetch() }

    const cards: { title: string; value: number; bg: string; bgDark: string }[] = [
        {title: '活跃用户（7 天）', value: data?.activeUsers7d ?? 0, bg: '#d8ecd6', bgDark: 'rgba(150, 220, 150, 0.16)'},
        {title: '活跃用户（30 天）', value: data?.activeUsers30d ?? 0, bg: '#dbe7f5', bgDark: 'rgba(120, 170, 230, 0.16)'},
        {title: '用户总数', value: data?.totalUsers ?? 0, bg: '#fbcbd5', bgDark: 'rgba(251, 203, 213, 0.16)'},
        {title: '总会话数', value: data?.totalConversations ?? 0, bg: '#e9dcf5', bgDark: 'rgba(190, 150, 240, 0.16)'},
        {title: '总消息数', value: data?.totalMessages ?? 0, bg: '#e6e0c4', bgDark: 'rgba(226, 214, 160, 0.16)'},
        {title: '总执行数', value: data?.totalExecutions ?? 0, bg: '#d5ecf0', bgDark: 'rgba(130, 210, 225, 0.16)'},
        {title: '总讨论数', value: data?.totalComments ?? 0, bg: '#d9ecec', bgDark: 'rgba(140, 215, 215, 0.16)'},
    ]

    return (
        <div className="akPane">
            <div className="akHead">
                <div className="akHeadMeta">
                    {data?.generatedAt && <span>统计时间：{data.generatedAt}</span>}
                    <Tag color="blue">活跃 = 最近有会话或消息</Tag>
                    <Button size="small" onClick={load} loading={loading}>刷新</Button>
                </div>
            </div>

            {err ? (
                <div className="akErr">
                    <p>{err}</p>
                    <Button size="small" onClick={load}>重试</Button>
                </div>
            ) : loading && !data ? (
                <div className="akLoading"><Spin/></div>
            ) : (
                <>
                    <div className="akSummary">
                        {cards.map((c) => (
                            <Card key={c.title} className="akCard"
                                  style={{"--ak-bg": c.bg, "--ak-bg-dark": c.bgDark} as React.CSSProperties}>
                                <Statistic title={c.title} value={c.value}
                                           formatter={(v) => <CountUp end={Number(v)} separator=","/>}/>
                            </Card>
                        ))}
                    </div>

                    <div className="akPanel akPanelWide">
                        <h3>角色分布</h3>
                        {(data?.roleCounts ?? []).length === 0
                            ? <Empty description="还没有数据" image={Empty.PRESENTED_IMAGE_SIMPLE}/>
                            : (
                                <div className="akRoles">
                                    {(data?.roleCounts ?? []).map((r) => (
                                        <Tag key={r.role}>{r.role}：{fmt(num(r.count))}</Tag>
                                    ))}
                                </div>
                            )}
                    </div>

                    <div className="akPanel akPanelWide">
                        <h3>用户活动明细</h3>
                        <Table<UserActivityRow>
                            size="small"
                            rowKey="id"
                            // 明细是"有活动的人"，不是全部账号——列名与总数分开说，
                            // 免得看的人拿 rows.length 去对"用户总数"
                            pagination={false}
                            dataSource={data?.users ?? []}
                            locale={{emptyText: <Empty description="还没有用户活动" image={Empty.PRESENTED_IMAGE_SIMPLE}/>}}
                            scroll={{y: 420}}
                            columns={USER_COLUMNS}
                        />
                    </div>
                </>
            )}
        </div>
    )
}

const SUPPORT_STATUS_META: Record<string, {label: string; color: string}> = {
    waiting_staff: {label: '待客服回复', color: 'orange'},
    waiting_user: {label: '待用户回复', color: 'blue'},
    resolved: {label: '已解决', color: 'green'},
};

const SUPPORT_KIND_LABEL: Record<string, string> = {
    ticket: '工单',
    question: '咨询',
};

const SUPPORT_COLUMNS: ColumnsType<SupportCaseSummaryRow> = [
    {title: '#', dataIndex: 'id', width: 64, render: (v: number) => `#${v}`},
    {title: '主题', dataIndex: 'subject', ellipsis: true},
    {
        title: '类型', dataIndex: 'kind', width: 76,
        render: (v: string) => <Tag>{SUPPORT_KIND_LABEL[v] || v}</Tag>,
    },
    {
        title: '分类', dataIndex: 'category', width: 130, ellipsis: true,
        render: (v: string) => <Tag color="purple">{v === 'general' ? '通用' : v}</Tag>,
    },
    {
        title: '状态', dataIndex: 'status', width: 108,
        render: (v: string) => {
            const meta = SUPPORT_STATUS_META[v] || {label: v, color: 'default'};
            return <Tag color={meta.color}>{meta.label}</Tag>;
        },
    },
    {title: '提交人', dataIndex: 'ownerName', width: 110, ellipsis: true},
    {
        title: '评分', dataIndex: 'rating', width: 84, align: 'right',
        render: (v: number | null) => (typeof v === 'number' && v >= 1 ? `${v} ★` : <span className="akMuted">未评</span>),
    },
    {title: '最近更新', dataIndex: 'updatedAt', width: 150},
];

/* * 页签三：工单报表 */
const SupportReport = () => {
    const isDarkMode = useIsDarkMode()
    const query = useSupportStatsReportQuery()
    const data = useMemo<SupportStatsReport | null>(() => {
        const d = query.data
        if (!d) return null
        return {
            generatedAt: typeof d.generatedAt === 'string' ? d.generatedAt : '',
            totalCases: num(d.totalCases),
            openCases: num(d.openCases),
            waitingStaff: num(d.waitingStaff),
            waitingUser: num(d.waitingUser),
            resolvedCases: num(d.resolvedCases),
            ticketsCount: num(d.ticketsCount),
            questionsCount: num(d.questionsCount),
            cases7d: num(d.cases7d),
            cases30d: num(d.cases30d),
            ratedCount: num(d.ratedCount),
            avgRating: typeof d.avgRating === 'number' && Number.isFinite(d.avgRating) ? d.avgRating : null,
            categoryCounts: asSupportCategories(d.categoryCounts),
            ratingDistribution: asSupportRatings(d.ratingDistribution),
            daily: asSupportDaily(d.daily),
            recentCases: asSupportCases(d.recentCases),
        }
    }, [query.data])
    const loading = query.isFetching
    const err = query.isError && !data ? errText(query.error, '工单报表加载失败，请稍后再试') : ''
    const load = () => { void query.refetch() }

    const cards: { title: string; value: number | string; bg: string; bgDark: string; isText?: boolean }[] = [
        {title: '工单总数', value: data?.totalCases ?? 0, bg: '#dbe7f5', bgDark: 'rgba(120, 170, 230, 0.16)'},
        {title: '待客服处理', value: data?.waitingStaff ?? 0, bg: '#fde2c4', bgDark: 'rgba(245, 170, 90, 0.18)'},
        {title: '处理中合计', value: data?.openCases ?? 0, bg: '#fbcbd5', bgDark: 'rgba(251, 203, 213, 0.16)'},
        {title: '已解决', value: data?.resolvedCases ?? 0, bg: '#d8ecd6', bgDark: 'rgba(150, 220, 150, 0.16)'},
        {title: '近 7 天新增', value: data?.cases7d ?? 0, bg: '#e9dcf5', bgDark: 'rgba(190, 150, 240, 0.16)'},
        {
            title: '平均评分',
            value: data?.avgRating != null ? `${data.avgRating.toFixed(2)} ★` : '暂无',
            bg: '#e6e0c4',
            bgDark: 'rgba(226, 214, 160, 0.16)',
            isText: true,
        },
    ]

    const trendData = (data?.daily ?? []).flatMap((d) => [
        {date: d.date, type: '新建工单', value: num(d.created)},
        {date: d.date, type: '已解决', value: num(d.resolved)},
    ])

    const maxCat = (data?.categoryCounts ?? []).reduce((m, c) => Math.max(m, num(c.count)), 0)

    return (
        <div className="akPane">
            <div className="akHead">
                <div className="akHeadMeta">
                    {data?.generatedAt && <span>统计时间：{data.generatedAt}</span>}
                    <Tag color="purple">工单 {fmt(data?.ticketsCount ?? 0)} / 咨询 {fmt(data?.questionsCount ?? 0)}</Tag>
                    <Button size="small" onClick={load} loading={loading}>刷新</Button>
                </div>
            </div>

            {err ? (
                <div className="akErr">
                    <p>{err}</p>
                    <Button size="small" onClick={load}>重试</Button>
                </div>
            ) : loading && !data ? (
                <div className="akLoading"><Spin/></div>
            ) : (
                <>
                    <div className="akSummary">
                        {cards.map((c) => (
                            <Card key={c.title} className="akCard"
                                  style={{"--ak-bg": c.bg, "--ak-bg-dark": c.bgDark} as React.CSSProperties}>
                                {c.isText ? (
                                    <Statistic title={c.title} value={c.value} />
                                ) : (
                                    <Statistic title={c.title} value={Number(c.value)}
                                               formatter={(v) => <CountUp end={Number(v)} separator=","/>}/>
                                )}
                            </Card>
                        ))}
                    </div>

                    <div className="akPanels">
                        <div className="akPanel" style={{"--ak-accent": '#6b4cb8', "--ak-accent-dark": '#c8b2ff'} as React.CSSProperties}>
                            <h3>业务分类分布</h3>
                            {(data?.categoryCounts ?? []).length === 0 ? (
                                <Empty description="还没有工单数据" image={Empty.PRESENTED_IMAGE_SIMPLE}/>
                            ) : (
                                <ol className="akRank">
                                    {(data?.categoryCounts ?? []).map((c, i) => (
                                        <li key={c.category}>
                                            <span className="akRankNo">{i + 1}</span>
                                            <span className="akRankBody">
                                                <span className="akRankTitle" title={c.category}>
                                                    {c.category === 'general' ? '通用咨询/工单' : c.category}
                                                    <span className="akMuted">（待处理 {fmt(c.open)} / 已解决 {fmt(c.resolved)}）</span>
                                                </span>
                                                <span className="akRankBar">
                                                    <span className="akRankBarFill"
                                                          style={{width: maxCat > 0 ? `${Math.max(4, (num(c.count) / maxCat) * 100)}%` : '4%'}}/>
                                                </span>
                                            </span>
                                            <span className="akRankNum">{fmt(num(c.count))}</span>
                                        </li>
                                    ))}
                                </ol>
                            )}
                        </div>

                        <div className="akPanel" style={{"--ak-accent": '#c98828', "--ak-accent-dark": '#f0b85c'} as React.CSSProperties}>
                            <h3>服务满意度分布<small>（已评 {fmt(data?.ratedCount ?? 0)} 条）</small></h3>
                            {(data?.ratedCount ?? 0) === 0 ? (
                                <Empty description="暂无用户评分" image={Empty.PRESENTED_IMAGE_SIMPLE}/>
                            ) : (
                                <ol className="akRank akRatingRank">
                                    {[...(data?.ratingDistribution ?? [])].reverse().map((b) => {
                                        const count = num(b.count)
                                        const pct = (data?.ratedCount ?? 0) > 0 ? Math.round((count / (data?.ratedCount ?? 1)) * 100) : 0
                                        return (
                                            <li key={b.stars}>
                                                <span className="akStarLabel">{'★'.repeat(b.stars)}</span>
                                                <span className="akRankBody">
                                                    <span className="akRankBar">
                                                        <span className="akRankBarFill" style={{width: `${Math.max(count > 0 ? 4 : 0, pct)}%`}}/>
                                                    </span>
                                                </span>
                                                <span className="akRankNum">{fmt(count)} <small className="akMuted">({pct}%)</small></span>
                                            </li>
                                        )
                                    })}
                                </ol>
                            )}
                        </div>
                    </div>

                    <div className="akPanel akPanelWide">
                        <h3>最近 30 天工单趋势</h3>
                        {(data?.daily ?? []).length > 0 && (
                            <div className="akChartPills">
                                <span>30 日合计</span>
                                <span>新建 {fmt((data?.daily ?? []).reduce((s, d) => s + num(d.created), 0))}</span>
                                <span>已解决 {fmt((data?.daily ?? []).reduce((s, d) => s + num(d.resolved), 0))}</span>
                            </div>
                        )}
                        <div className="akChart">
                            {trendData.length === 0
                                ? <div className="akChartEmpty"><Empty description="还没有数据" image={Empty.PRESENTED_IMAGE_SIMPLE}/></div>
                                : (
                                    <Suspense fallback={<div className="akLoading"><Spin/></div>}>
                                        <TrendChart data={trendData} isDarkMode={isDarkMode}/>
                                    </Suspense>
                                )}
                        </div>
                    </div>

                    <div className="akPanel akPanelWide">
                        <h3>近期工单明细（最近 20 条）</h3>
                        <Table<SupportCaseSummaryRow>
                            size="small"
                            rowKey="id"
                            pagination={false}
                            dataSource={data?.recentCases ?? []}
                            locale={{emptyText: <Empty description="还没有工单记录" image={Empty.PRESENTED_IMAGE_SIMPLE}/>}}
                            scroll={{y: 420}}
                            columns={SUPPORT_COLUMNS}
                        />
                    </div>
                </>
            )}
        </div>
    )
}

const Analytice = () => {
    const [searchParams, setSearchParams] = useSearchParams()
    const rawTab = searchParams.get('tab')
    const tab = rawTab === 'users' || rawTab === 'support' ? rawTab : 'notes'
    const handleTabChange = (next: string) => {
        setSearchParams(prev => {
            const updated = new URLSearchParams(prev)
            if (next === 'notes') updated.delete('tab')
            else updated.set('tab', next)
            return updated
        }, { replace: true })
    }
    const items: TabsProps['items'] = [
        {key: 'notes', label: <h3>文章数据</h3>, children: <NoteData/>},
        {key: 'users', label: <h3>用户活跃</h3>, children: <UserActivity/>},
        {key: 'support', label: <h3>工单报表</h3>, children: <SupportReport/>},
    ]
    return (
        <div className='analyticsBody'>
            <h2 className="akTitle">数据统计</h2>
            <Tabs activeKey={tab} onChange={handleTabChange} items={items}/>
        </div>
    );
};

export default Analytice
