import http from '../apis/axios';
import { catalogApi } from './catalogApi';
import { getPinnedAnnouncements, type AnnouncementItem } from '../apis/AnnouncementMethods';
import { getNoteFeed, searchNotes } from '../apis/NoteMethods';
import { listComments } from '../apis/CommentMethods';
import { ok } from '../apis/ProfileMethods';
import { parseNoteTags } from '../utils/noteTags';
import type { NoteType } from '../interface/NoteType';
import type { CommentItem, CommentSort } from '../interface/CommentType';
import type { Topic } from '../apis/supportApi';

export interface ArchiveItem {
    noteKey: number;
    noteTitle: string;
    createTime: string;
}

export interface PublicTalk {
    talkKey: number;
    talkTitle: string;
    content: string;
    nickname: string;
    avatar: string | null;
    createTime: string;
    updateTime: string;
}

interface FeedPage<T> {
    items: T[];
    nextCursor: string | null;
    total?: number;
}

async function readPage<T>(path: string, limit: number, cursor: string | null,
                           signal: AbortSignal, requireTotal = false): Promise<FeedPage<T>> {
    const response = await http({ url: path, method: 'GET', params: { limit, cursor }, signal });
    const page = response.data?.data;
    if (response.status !== 200 || response.data?.code !== 200 || !page ||
        !Array.isArray(page.items) || (page.nextCursor !== null && typeof page.nextCursor !== 'string') ||
        (requireTotal && (!Number.isSafeInteger(page.total) || page.total < 0))) {
        throw new Error('公开内容暂时无法读取');
    }
    return page;
}

export const publicContentApi = catalogApi.injectEndpoints({
    endpoints: build => ({
        archiveFeed: build.infiniteQuery<FeedPage<ArchiveItem>, void, string | null>({
            infiniteQueryOptions: {
                initialPageParam: null,
                getNextPageParam: page => page.nextCursor ?? undefined,
            },
            async queryFn({ pageParam }, { signal }) {
                try {
                    return { data: await readPage<ArchiveItem>('/api/public/archive', 50, pageParam, signal, true) };
                } catch {
                    return { error: { message: '归档加载失败，请重试' } };
                }
            },
        }),
        talkFeed: build.infiniteQuery<FeedPage<PublicTalk>, void, string | null>({
            infiniteQueryOptions: {
                initialPageParam: null,
                getNextPageParam: page => page.nextCursor ?? undefined,
            },
            async queryFn({ pageParam }, { signal }) {
                try {
                    return { data: await readPage<PublicTalk>('/api/public/talk/feed', 20, pageParam, signal) };
                } catch {
                    return { error: { message: '说说加载失败，请重试' } };
                }
            },
        }),
        publicTalk: build.query<PublicTalk, number>({
            async queryFn(id, { signal }) {
                try {
                    const response = await http({ url: `/api/public/talk/${id}`, method: 'GET', signal });
                    if (response.status !== 200 || response.data?.code !== 200 ||
                        response.data.data?.talkKey !== id) {
                        return { error: { message: '这条说说不存在或暂时无法读取' } };
                    }
                    return { data: response.data.data };
                } catch {
                    return { error: { message: '这条说说不存在或暂时无法读取' } };
                }
            },
        }),
        pinnedAnnouncements: build.query<AnnouncementItem[], void>({
            async queryFn(_arg, { signal }) {
                try {
                    const { data } = await getPinnedAnnouncements(signal);
                    if (data?.code !== 200 || !Array.isArray(data.data)) {
                        return { error: { message: '置顶公告加载失败' } };
                    }
                    return { data: data.data as AnnouncementItem[] };
                } catch {
                    return { error: { message: '置顶公告加载失败' } };
                }
            },
            providesTags: ['Announcements'],
        }),
        categoryNotes: build.query<NoteType[], string>({
            async queryFn(categoryTitle, { signal }) {
                try {
                    const res = await searchNotes({ categories: categoryTitle, status: 'public' }, signal);
                    if (!ok(res) || !Array.isArray(res.data.data)) {
                        return { error: { message: '文章列表加载失败' } };
                    }
                    return { data: res.data.data as NoteType[] };
                } catch {
                    return { error: { message: '文章列表加载失败' } };
                }
            },
            providesTags: ['Search'],
        }),
        recentNoteFeed: build.query<NoteType[], number>({
            async queryFn(limit, { signal }) {
                try {
                    const res = await getNoteFeed({ limit }, signal);
                    const raw = res?.data?.data?.items;
                    if (!Array.isArray(raw)) {
                        return { error: { message: '最新文章加载失败' } };
                    }
                    return {
                        data: raw.map((item: NoteType & { noteTags?: string | number[] }) => ({
                            ...item,
                            noteTags: parseNoteTags(item.noteTags),
                        })),
                    };
                } catch {
                    return { error: { message: '最新文章加载失败' } };
                }
            },
            providesTags: ['Search'],
        }),
        noteComments: build.query<CommentItem[], { noteId: string; sort: CommentSort }>({
            async queryFn({ noteId, sort }) {
                try {
                    const res = await listComments(noteId, sort);
                    if (!ok(res)) {
                        return { error: { message: '评论加载失败' } };
                    }
                    return { data: (res.data.data || []) as CommentItem[] };
                } catch {
                    return { error: { message: '评论加载失败' } };
                }
            },
            providesTags: (_data, _error, arg) => [{ type: 'NoteComments', id: arg.noteId }],
            keepUnusedDataFor: 120,
        }),
        supportTopics: build.query<Topic[], void>({
            async queryFn(_arg, { signal }) {
                try {
                    const res = await http({ url: '/api/public/support/topics', method: 'GET', signal });
                    if (res.status !== 200 || res.data?.code !== 200 || !Array.isArray(res.data.data)) {
                        return { error: { message: res.data?.message || '常见问题暂不可用' } };
                    }
                    return { data: res.data.data as Topic[] };
                } catch {
                    return { error: { message: '常见问题暂不可用' } };
                }
            },
            providesTags: ['SupportTopics'],
            keepUnusedDataFor: 300,
        }),
    }),
});

export const {
    useArchiveFeedInfiniteQuery,
    useTalkFeedInfiniteQuery,
    usePublicTalkQuery,
    usePinnedAnnouncementsQuery,
    useCategoryNotesQuery,
    useRecentNoteFeedQuery,
    useNoteCommentsQuery,
    useSupportTopicsQuery,
} = publicContentApi;
