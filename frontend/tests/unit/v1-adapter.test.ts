import { describe, expect, it, vi, beforeEach } from 'vitest';

const mockRequest = vi.fn();

vi.mock('../../src/apis/axios.tsx', () => ({
    default: {
        request: (...args: unknown[]) => mockRequest(...args),
    },
}));

import { v1Request } from '../../src/apis/v1Adapter';
import {
    addFavorite,
    applyQuotaReset,
    deleteMessage,
    deleteNotification,
    errMsg,
    getMyQuota,
    getQuotaRequests,
    getUnreadSummary,
    ok,
    readMessages,
    readNotifications,
    removeFavorite,
    reviewQuotaRequest,
} from '../../src/apis/ProfileMethods';
import { getTodos, saveTodos } from '../../src/apis/DashboardMethods';
import { createTalk, delTalkById, updateTalkById } from '../../src/apis/TalkMethods';
import { createAnnouncement, deleteAnnouncement, pinAnnouncement, updateAnnouncement } from '../../src/apis/AnnouncementMethods';
import { delAllNotes, delNote } from '../../src/apis/NoteMethods';
import { addCategory, delAllCategory, delCategory, updateCategory } from '../../src/apis/CategoryMethods';
import { addTagOne, addTagTwo, delTag, updateTagOne, updateTagTwo } from '../../src/apis/TagMethods';

describe('v1Adapter and Batch 1 /api/v1/* frontend migrations', () => {
    beforeEach(() => {
        mockRequest.mockReset();
    });

    it('adapts 201 success, attaches Idempotency-Key on mutations, and maps 409 error cleanly', async () => {
        mockRequest.mockResolvedValueOnce({
            status: 201,
            data: { data: { id: 12 } },
        });
        const okRes = await applyQuotaReset('need more turns');
        expect(ok(okRes)).toBe(true);
        const callCfg = mockRequest.mock.calls[0][0];
        expect(callCfg.url).toBe('/api/v1/me/quota/apply');
        expect(callCfg.method).toBe('POST');
        expect(callCfg.headers['Idempotency-Key']).toBeTruthy();

        mockRequest.mockResolvedValueOnce({
            status: 409,
            data: { error: { code: 'duplicate', message: '你已经有一份待处理的申请了' } },
        });
        const errRes = await applyQuotaReset('dup');
        expect(ok(errRes)).toBe(false);
        expect(errRes.status).toBe(409);
        expect(errMsg(errRes)).toBe('你已经有一份待处理的申请了');
    });

    it('maps /api/v1/me/quota and /api/v1/admin/quota-requests snake_case payloads', async () => {
        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: {
                data: {
                    used: 15,
                    limit: 20,
                    remaining: 5,
                    unlimited: false,
                    pending_request: {
                        id: 9,
                        reason: 'review',
                        created_at: '2026-12-25T10:00:00',
                    },
                },
            },
        });
        const quota = await getMyQuota();
        expect(ok(quota)).toBe(true);
        expect(quota.data.data.pendingRequest).toEqual({
            id: 9,
            reason: 'review',
            createdAt: '2026-12-25T10:00:00',
        });

        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: {
                data: [
                    {
                        id: 9,
                        user_id: 7,
                        username: 'alice',
                        nickname: 'Alice',
                        used: 20,
                        limit: 20,
                        reason: 'more',
                        status: 0,
                        note: null,
                        created_at: '2026-12-25T10:00:00',
                        handled_at: null,
                    },
                ],
            },
        });
        const list = await getQuotaRequests('pending');
        expect(ok(list)).toBe(true);
        expect(list.data.data[0].userId).toBe(7);
        expect(list.data.data[0].createdAt).toBe('2026-12-25T10:00:00');
    });

    const lastCall = () => mockRequest.mock.calls[mockRequest.mock.calls.length - 1]?.[0];

    it('routes favorites, quota review, todos, announcements, and talks through /api/v1/*', async () => {
        mockRequest.mockResolvedValue({ status: 200, data: { data: [] } });

        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: { data: { owner_user_id: 7, article_id: 42, favorited: true, changed: true } },
        });
        const added = await addFavorite(42);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/me/favorites/42',
            method: 'POST',
        });
        expect(added.data.data).toEqual({
            ownerUserId: 7,
            noteId: 42,
            isFavorite: true,
            changed: true,
        });

        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: { data: { owner_user_id: 7, article_id: 42, favorited: false, changed: true } },
        });
        const removed = await removeFavorite(42);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/me/favorites/42',
            method: 'DELETE',
        });
        expect(removed.data.data).toEqual({
            ownerUserId: 7,
            noteId: 42,
            isFavorite: false,
            changed: true,
        });

        await reviewQuotaRequest(9, true, '');
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/quota-requests/9/review',
            method: 'POST',
            data: { approved: true, reason: '' },
        });

        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: { data: [{ id: 1, text: 'Ship v1', done: false, due_date: '2026-12-30' }] },
        });
        const todos = await getTodos();
        expect(todos.data.data).toEqual([{ text: 'Ship v1', done: false, date: '2026-12-30' }]);

        await createAnnouncement({ title: 'Notice', content: 'Body' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/announcements',
            method: 'POST',
        });

        await deleteAnnouncement([3, 4]);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/announcements',
            method: 'DELETE',
            data: { ids: [3, 4] },
        });

        await createTalk({ talkKey: 0, talkTitle: 'Hi', content: 'World', createTime: new Date(), updateTime: new Date() });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/talks',
            method: 'POST',
            data: { title: 'Hi', content: 'World' },
        });

        await updateTalkById({ talkTitle: 'Hi2', content: 'World2', updateTime: '' }, 8);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/talks/8',
            method: 'PATCH',
            data: { title: 'Hi2', content: 'World2' },
        });

        await delTalkById(8);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/talks',
            method: 'DELETE',
            data: { ids: [8] },
        });

        // GET requests do not attach Idempotency-Key
        await v1Request({ url: '/api/v1/me/quota', method: 'GET' });
        expect(lastCall().headers['Idempotency-Key']).toBeUndefined();
    });

    it('routes Batch 2 note deletions and taxonomy CRUD through /api/v1/*', async () => {
        mockRequest.mockResolvedValue({ status: 200, data: { data: { affected: 1 } } });

        await delNote(101);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/articles/actions',
            method: 'POST',
            data: { action: 'delete', article_ids: [101] },
        });

        await delAllNotes([101, 102]);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/articles/actions',
            method: 'POST',
            data: { action: 'delete', article_ids: [101, 102] },
        });

        await delCategory(13);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/category/13',
            method: 'DELETE',
        });

        await addTagOne({ title: 'Rust', color: '#ff5500' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/tag',
            method: 'POST',
            data: { name: 'Rust', color: '#ff5500' },
        });

        await addTagTwo({ title: 'Tokio', color: '#00aaff', fatherTag: 14 });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/tag',
            method: 'POST',
            data: { name: 'Tokio', color: '#00aaff', parent_id: 14 },
        });
    });

    it('routes Batch 3 notification and message read markers through /api/v1/me/*', async () => {
        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: { data: { affected: 2, unread_count: 3, scope: 'selected' } },
        });
        const noticeRes = await readNotifications({ ids: [10, 11] });
        expect(ok(noticeRes)).toBe(true);
        expect(noticeRes.data.data).toEqual({ affected: 2, unreadCount: 3, scope: 'selected' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/me/notifications/read',
            method: 'POST',
            data: { ids: [10, 11], all: false },
        });
        expect(lastCall().headers['Idempotency-Key']).toBeTruthy();

        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: { data: { affected: 5, unread_count: 0, scope: 'all_unread' } },
        });
        const mailRes = await readMessages({ all: true });
        expect(ok(mailRes)).toBe(true);
        expect(mailRes.data.data).toEqual({ affected: 5, unreadCount: 0, scope: 'all_unread' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/me/messages/read',
            method: 'POST',
            data: { ids: [], all: true },
        });
        expect(lastCall().headers['Idempotency-Key']).toBeTruthy();
    });

    it('routes Batch 4 announcement updates/pins and full category/tag CRUD through /api/v1/*', async () => {
        mockRequest.mockResolvedValue({ status: 200, data: { data: { id: 7 } } });

        await updateAnnouncement(7, { title: 'Updated', content: 'Body' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/announcements/7',
            method: 'PATCH',
            data: { title: 'Updated', content: 'Body' },
        });

        await pinAnnouncement(7, true);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/announcements/7',
            method: 'PATCH',
            data: { pinned: true },
        });

        await addCategory({ categoryTitle: 'Tech', color: '#112233', introduce: 'Notes', icon: 'fa-code', pathName: 'tech' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/category',
            method: 'POST',
            data: { name: 'Tech', color: '#112233', path_name: 'tech', introduce: 'Notes', icon: 'fa-code' },
        });

        await updateCategory({ categoryTitle: 'Eng', color: '#112233', introduce: 'Notes', icon: 'fa-code', pathName: 'tech' }, 11);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/category/11',
            method: 'PATCH',
            data: { name: 'Eng', color: '#112233', path_name: 'tech', introduce: 'Notes', icon: 'fa-code' },
        });

        await delAllCategory([11, 12]);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/category',
            method: 'DELETE',
            data: { ids: [11, 12] },
        });

        await delTag('two', [4, 5]);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/tag',
            method: 'DELETE',
            data: { level: 'two', ids: [4, 5] },
        });

        await updateTagOne(1, { title: 'Backend', color: '#336699' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/tag/1',
            method: 'PATCH',
            data: { level: 'one', name: 'Backend', color: '#336699' },
        });

        await updateTagTwo(2, { title: 'Rust', color: '#ff5500' });
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/taxonomy/tag/2',
            method: 'PATCH',
            data: { level: 'two', name: 'Rust', color: '#ff5500' },
        });
    });

    it('routes Batch 5 todos replace, unread summary, and personal inbox deletions through /api/v1/*', async () => {
        mockRequest.mockResolvedValueOnce({
            status: 200,
            data: { data: [{ id: 1, text: 'Ship v1', done: false, due_date: '2026-12-31' }] },
        });
        const saved = await saveTodos([{ text: 'Ship v1', done: false, date: '2026-12-31' }]);
        expect(ok(saved)).toBe(true);
        expect(saved.data.data).toEqual([{ text: 'Ship v1', done: false, date: '2026-12-31' }]);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/admin/todos',
            method: 'PUT',
            data: { todos: [{ text: 'Ship v1', done: false, date: '2026-12-31' }] },
        });

        const summary = { notifications: 2, messages: 1, total: 3, pendingReview: 0, pendingQuota: 0, pendingComments: 0 };
        mockRequest.mockResolvedValueOnce({ status: 200, data: { data: summary } });
        const sumRes = await getUnreadSummary();
        expect(sumRes.data.data).toEqual(summary);
        expect(lastCall()).toMatchObject({ url: '/api/v1/me/notifications/summary', method: 'GET' });

        mockRequest.mockResolvedValueOnce({ status: 200, data: { data: { affected: 1, unread: summary } } });
        const delNotif = await deleteNotification(42);
        expect(delNotif.data.data).toEqual(summary);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/me/notifications',
            method: 'DELETE',
            data: { ids: [42] },
        });

        mockRequest.mockResolvedValueOnce({ status: 200, data: { data: { affected: 1, unread: summary } } });
        const delMsg = await deleteMessage(9, 'outbox');
        expect(delMsg.data.data).toEqual(summary);
        expect(lastCall()).toMatchObject({
            url: '/api/v1/me/messages/9',
            method: 'DELETE',
            params: { folder: 'outbox' },
        });
    });
});
