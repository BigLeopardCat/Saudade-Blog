import { privateApi } from './privateApi';
import { v1Request } from './v1Adapter';
import { getTodos } from './DashboardMethods';
import { getTalkList } from './TalkMethods';
import { getAnnouncements, getPinnedAnnouncements, type AnnouncementItem } from './AnnouncementMethods';
import { getQuotaRequests, ok, errMsg } from './ProfileMethods';
import {
    getNotePeriodReport,
    getNoteStatsReport,
    getSupportStatsReport,
    getUserStatsReport,
} from './NoteStatsMethods';
import type { DashboardTodo } from '../interface/DashboardType';
import type { Talk } from '../interface/TalkType';
import type {
    NoteStatsReport,
    PeriodKind,
    PeriodReport,
    SupportStatsReport,
    UserStatsReport,
} from '../interface/NoteStatsType';

export interface AdminAnnouncementRow extends AnnouncementItem {
    key: number;
    pinned: boolean;
}

export interface BoardAdminItem {
    talkKey: number;
    content: string;
    cat: string;
    v: number;
    author: string;
    createTime: string;
    userId: number;
    username: string;
    nickname: string;
    approved: number;
    ai_result?: string | null;
    rejectReason?: string | null;
    aiReason?: string | null;
}

export interface BoardAdminQuery {
    page: number;
    pageSize: number;
    asc: boolean;
    catFilter: string;
    applied: string;
}

export interface BoardAdminPage {
    items: BoardAdminItem[];
    total: number;
}

export interface QuotaAdminRow {
    id: number;
    userId: number;
    username: string;
    nickname: string;
    used: number;
    limit: number;
    reason?: string | null;
    status: number;
    note?: string | null;
    createdAt: string;
    handledAt?: string | null;
}

export interface AdminSearchItem {
    id: number;
    kind: string;
    title: string;
    snippet: string;
    status?: string | null;
    meta?: string | null;
    route: string;
}

export interface AdminSearchGroup {
    kind: string;
    label: string;
    items: AdminSearchItem[];
}

export interface AdminSearchResponse {
    query: string;
    terms: string[];
    total: number;
    counts: Record<string, number>;
    groups: AdminSearchGroup[];
}

export const adminApi = privateApi
    .enhanceEndpoints({
        addTagTypes: [
            'Todos',
            'AdminTalks',
            'AdminAnnouncements',
            'WebSettings',
            'AdminBoard',
            'QuotaRequests',
            'Stats',
        ],
    })
    .injectEndpoints({
        endpoints: (builder) => ({
            todos: builder.query<DashboardTodo[], void>({
                async queryFn() {
                    try {
                        const res = await getTodos();
                        if (!ok(res)) {
                            return { error: { message: errMsg(res, '待办没能读出来') } };
                        }
                        return { data: Array.isArray(res.data?.data) ? res.data.data : [] };
                    } catch {
                        return { error: { message: '待办没能读出来' } };
                    }
                },
                providesTags: ['Todos'],
            }),
            adminTalks: builder.query<Talk[], void>({
                async queryFn() {
                    try {
                        const res = await getTalkList();
                        if (res.status === 200 && res.data?.code === 200 && Array.isArray(res.data.data)) {
                            return { data: res.data.data as Talk[] };
                        }
                        return { error: { message: '获取说说失败' } };
                    } catch {
                        return { error: { message: '获取说说失败' } };
                    }
                },
                providesTags: ['AdminTalks'],
            }),
            adminAnnouncements: builder.query<AdminAnnouncementRow[], void>({
                async queryFn(_arg, { signal }) {
                    try {
                        const [res, pins] = await Promise.all([
                            getAnnouncements(),
                            getPinnedAnnouncements(signal),
                        ]);
                        if (pins.data?.code !== 200 || !Array.isArray(pins.data.data)) {
                            return { error: { message: '公告加载失败，请重试' } };
                        }
                        if (res.status !== 200 || res.data?.code !== 200 || !Array.isArray(res.data.data)) {
                            return { error: { message: res.data?.message || '公告加载失败，请重试' } };
                        }
                        const selected = new Set<number>(
                            (pins.data.data as AnnouncementItem[]).map((row) => row.id),
                        );
                        const rows: AdminAnnouncementRow[] = (res.data.data as AnnouncementItem[]).map(
                            (item) => ({
                                ...item,
                                key: item.id,
                                pinned: selected.has(item.id),
                            }),
                        );
                        return { data: rows };
                    } catch {
                        return { error: { message: '公告加载失败，请检查网络后重试' } };
                    }
                },
                providesTags: ['AdminAnnouncements'],
            }),
            webSettings: builder.query<Record<string, unknown>, void>({
                async queryFn(_arg, { signal }) {
                    try {
                        const res = await v1Request<Record<string, unknown>>({
                            url: '/api/v1/admin/settings',
                            method: 'GET',
                            signal,
                        });
                        if (res.status === 200 && res.data?.code === 200 && res.data.data && typeof res.data.data === 'object') {
                            return { data: res.data.data };
                        }
                        return { error: { message: res.data?.message || '读取站点设置失败' } };
                    } catch {
                        return { error: { message: '读取站点设置失败' } };
                    }
                },
                providesTags: ['WebSettings'],
            }),
            adminBoard: builder.query<BoardAdminPage, BoardAdminQuery>({
                async queryFn({ page, pageSize, asc, catFilter, applied }, { signal }) {
                    try {
                        const res = await v1Request<BoardAdminItem[]>({
                            url: '/api/v1/admin/board',
                            method: 'GET',
                            signal,
                            params: {
                                page,
                                page_size: pageSize,
                                order: asc ? 'asc' : 'desc',
                                ...(catFilter ? { cat: catFilter } : {}),
                                ...(applied.trim() ? { q: applied.trim() } : {}),
                            },
                        });
                        const rows = Array.isArray(res?.data?.data) ? res.data.data : [];
                        const total = typeof res?.data?.total === 'number' ? res.data.total : rows.length;
                        return { data: { items: rows, total } };
                    } catch {
                        return { error: { message: '获取留言失败' } };
                    }
                },
                providesTags: ['AdminBoard'],
            }),
            quotaRequests: builder.query<QuotaAdminRow[], 'pending' | 'all'>({
                async queryFn(status) {
                    try {
                        const res = await getQuotaRequests(status);
                        const rows = Array.isArray(res?.data?.data) ? (res.data.data as QuotaAdminRow[]) : [];
                        return { data: rows };
                    } catch {
                        return { error: { message: '获取额度申请失败' } };
                    }
                },
                providesTags: ['QuotaRequests'],
            }),
            noteStatsReport: builder.query<NoteStatsReport, void>({
                async queryFn() {
                    try {
                        const res = await getNoteStatsReport();
                        if (!ok(res)) {
                            return { error: { message: errMsg(res, '报表加载失败，请稍后再试') } };
                        }
                        return { data: res.data.data };
                    } catch {
                        return { error: { message: '网络异常，请稍后再试' } };
                    }
                },
                providesTags: ['Stats'],
            }),
            notePeriodReport: builder.query<PeriodReport, { kind: PeriodKind; limit: number }>({
                async queryFn({ kind, limit }) {
                    try {
                        const res = await getNotePeriodReport(kind, limit);
                        if (!ok(res)) {
                            return { error: { message: errMsg(res, '分期报表加载失败，请稍后再试') } };
                        }
                        return { data: res.data.data };
                    } catch {
                        return { error: { message: '网络异常，请稍后再试' } };
                    }
                },
                providesTags: ['Stats'],
            }),
            userStatsReport: builder.query<UserStatsReport, void>({
                async queryFn() {
                    try {
                        const res = await getUserStatsReport();
                        if (!ok(res)) {
                            return { error: { message: errMsg(res, '用户报表加载失败，请稍后再试') } };
                        }
                        return { data: res.data.data };
                    } catch {
                        return { error: { message: '网络异常，请稍后再试' } };
                    }
                },
                providesTags: ['Stats'],
            }),
            supportStatsReport: builder.query<SupportStatsReport, void>({
                async queryFn() {
                    try {
                        const res = await getSupportStatsReport();
                        if (!ok(res)) {
                            return { error: { message: errMsg(res, '工单报表加载失败，请稍后再试') } };
                        }
                        return { data: res.data.data };
                    } catch {
                        return { error: { message: '网络异常，请稍后再试' } };
                    }
                },
                providesTags: ['Stats'],
            }),
            adminSearch: builder.query<AdminSearchResponse, { q: string; kind?: string; limit?: number }>({
                async queryFn({ q, kind, limit = 6 }) {
                    const cleaned = q.trim();
                    if (!cleaned) {
                        return { data: { query: '', terms: [], total: 0, counts: {}, groups: [] } };
                    }
                    try {
                        const res = await v1Request<AdminSearchResponse>({
                            url: '/api/v1/admin/search',
                            method: 'GET',
                            params: {
                                q: cleaned,
                                limit,
                                ...(kind && kind !== 'all' ? { kind } : {}),
                            },
                        });
                        if (res.data?.code !== 200 || !res.data.data) {
                            return { error: { message: res.data?.message || '后台搜索失败，请稍后再试' } };
                        }
                        return { data: res.data.data };
                    } catch {
                        return { error: { message: '后台搜索请求失败，请稍后再试' } };
                    }
                },
                keepUnusedDataFor: 30,
            }),
        }),
    });

export const {
    useTodosQuery,
    useAdminTalksQuery,
    useAdminAnnouncementsQuery,
    useWebSettingsQuery,
    useAdminBoardQuery,
    useQuotaRequestsQuery,
    useNoteStatsReportQuery,
    useNotePeriodReportQuery,
    useUserStatsReportQuery,
    useSupportStatsReportQuery,
    useLazyAdminSearchQuery,
} = adminApi;
