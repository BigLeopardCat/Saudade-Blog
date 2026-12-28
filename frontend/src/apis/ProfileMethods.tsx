import { v1Request } from "./v1Adapter";
import getToken from "./getToken";
import { getUidFromToken } from "../utils/auth";
import type {
    FavoriteItem,
    Mailbox,
    MessageDraft,
    MessageItem,
    MyTalk,
    NotificationItem,
    NotificationList,
    ProfileInfo,
    QuotaInfo,
    QuotaRequestRow,
    UnreadSummary,
} from "../interface/ProfileType";

/** 后端信封（ApiResponse<T>）：code=200 才是成功 */
export interface Envelope<T> {
    code: number;
    message: string;
    data: T;
}

/** 是否成功（code 口径，不是 HTTP 状态码——见文件头） */
export const ok = (res: { status: number; data: Envelope<unknown> }): boolean =>
    res.status === 200 && res.data?.code === 200;

/** 失败原因（后端的中文 message；拿不到就给一句兜底，绝不编具体原因） */
export const errMsg = (res: { data?: Envelope<unknown> }, fallback = "操作失败，请稍后再试"): string =>
    (res?.data?.message || "").trim() || fallback;

// 用户设置

function getProfile() {
    return v1Request<ProfileInfo>({
        url: "/api/v1/me/profile",
        method: "GET",
    });
}

function updateNickname(nickname: string) {
    return v1Request<ProfileInfo>({
        url: "/api/v1/me/profile",
        method: "PATCH",
        data: { nickname },
    });
}

function changePassword(oldPassword: string, newPassword: string) {
    return v1Request<{ token: string }>({
        url: "/api/v1/me/password",
        method: "PUT",
        data: { oldPassword, newPassword },
    });
}

/** 上传**裁切后**的头像。字段名 avatar 与后端 multipart 解析的字段名一致。 */
function uploadAvatar(file: File) {
    const form = new FormData();
    form.append("avatar", file, file.name || "avatar.jpg");
    return v1Request<{ avatar: string }>({
        url: "/api/v1/me/avatar",
        method: "POST",
        data: form,
        // 2MiB 上限由后端判；15s 默认超时对慢速上传偏紧，这里放宽
        timeout: 30000,
    });
}

// 收藏的文章

function getFavorites(signal?: AbortSignal) {
    return v1Request<FavoriteItem[]>({
        url: "/api/v1/me/favorites",
        method: "GET",
        signal,
    });
}

export type FavoriteState = { ownerUserId: number; noteId: number; isFavorite: boolean }

function getFavoriteState(noteId: number, signal?: AbortSignal) {
    return v1Request<FavoriteState>({
        url: `/api/v1/me/favorites/${noteId}`,
        method: "GET",
        signal,
    });
}

export type FavoriteMutation = { ownerUserId: number; noteId: number; isFavorite: boolean; changed: boolean }

interface V1FavoriteMutation {
    owner_user_id?: number;
    article_id: number;
    favorited: boolean;
    changed?: boolean;
}

function addFavorite(noteId: number) {
    const fallbackOwner = getUidFromToken(getToken()) ?? 0;
    return v1Request<V1FavoriteMutation, FavoriteMutation>({
        url: `/api/v1/me/favorites/${noteId}`,
        method: "POST",
        map: (raw) => ({
            ownerUserId: raw?.owner_user_id ?? fallbackOwner,
            noteId: raw?.article_id ?? noteId,
            isFavorite: raw?.favorited ?? true,
            changed: raw?.changed ?? true,
        }),
    });
}

function removeFavorite(noteId: number) {
    const fallbackOwner = getUidFromToken(getToken()) ?? 0;
    return v1Request<V1FavoriteMutation, FavoriteMutation>({
        url: `/api/v1/me/favorites/${noteId}`,
        method: "DELETE",
        map: (raw) => ({
            ownerUserId: raw?.owner_user_id ?? fallbackOwner,
            noteId: raw?.article_id ?? noteId,
            isFavorite: raw?.favorited ?? false,
            changed: raw?.changed ?? true,
        }),
    });
}

// 公告与通知（红点）

interface V1InboxDeleteResult {
    affected: number;
    unread: UnreadSummary;
}

function getUnreadSummary(signal?: AbortSignal) {
    return v1Request<UnreadSummary>({
        url: "/api/v1/me/notifications/summary",
        method: "GET",
        signal,
    });
}

function getNotifications() {
    return v1Request<NotificationList>({
        url: "/api/v1/me/notifications",
        method: "GET",
    });
}

function getPendingAnnouncement() {
    return v1Request<NotificationItem | null>({
        url: "/api/v1/me/notifications/announcement",
        method: "GET",
    });
}

function deleteNotification(id: number) {
    return v1Request<V1InboxDeleteResult, UnreadSummary>({
        url: "/api/v1/me/notifications",
        method: "DELETE",
        data: { ids: [id] },
        map: (raw) => raw.unread,
    });
}

function deleteMessage(id: number, folder: 'inbox' | 'outbox') {
    return v1Request<V1InboxDeleteResult, UnreadSummary>({
        url: `/api/v1/me/messages/${id}`,
        method: "DELETE",
        params: { folder },
        map: (raw) => raw.unread,
    });
}

export interface ReadMarkReceipt {
    affected: number;
    unreadCount: number;
    scope: 'selected' | 'all_unread';
}

interface V1ReadMarkResult {
    affected: number;
    unread_count: number;
    scope?: string;
}

function mapReadMarkResult(raw: V1ReadMarkResult | undefined, fallbackAll: boolean): ReadMarkReceipt {
    return {
        affected: raw?.affected ?? 0,
        unreadCount: raw?.unread_count ?? 0,
        scope: raw?.scope === 'selected' ? 'selected' : fallbackAll ? 'all_unread' : 'selected',
    };
}

/** 标记已读：传具体 ids、all=true 或 announcementId，走 `/api/v1/me/notifications/read`。 */
function readNotifications(payload: { ids?: number[]; all?: boolean; announcementId?: number }) {
    const all = payload.all ?? false;
    return v1Request<V1ReadMarkResult, ReadMarkReceipt>({
        url: "/api/v1/me/notifications/read",
        method: "POST",
        data: {
            ids: payload.ids ?? [],
            ...(payload.announcementId != null ? { announcement_id: payload.announcementId } : { all }),
        },
        map: (raw) => mapReadMarkResult(raw, all),
    });
}

/** 批量更新通知状态（已读/未读/重要），走 `/api/v1/me/notifications/state`。 */
function updateNotificationsState(payload: { ids: number[]; isRead?: boolean; isImportant?: boolean }) {
    return v1Request<V1ReadMarkResult, ReadMarkReceipt>({
        url: "/api/v1/me/notifications/state",
        method: "POST",
        data: {
            ids: payload.ids,
            ...(payload.isRead !== undefined ? { is_read: payload.isRead } : {}),
            ...(payload.isImportant !== undefined ? { is_important: payload.isImportant } : {}),
        },
        map: (raw) => mapReadMarkResult(raw, false),
    });
}

/** 批量更新站内信状态（已读/未读/重要），走 `/api/v1/me/messages/state`。 */
function updateMessagesState(payload: {
    ids: number[];
    isRead?: boolean;
    isImportant?: boolean;
    folder?: 'inbox' | 'outbox';
}) {
    return v1Request<V1ReadMarkResult, ReadMarkReceipt>({
        url: "/api/v1/me/messages/state",
        method: "POST",
        data: {
            ids: payload.ids,
            ...(payload.isRead !== undefined ? { is_read: payload.isRead } : {}),
            ...(payload.isImportant !== undefined ? { is_important: payload.isImportant } : {}),
            ...(payload.folder ? { folder: payload.folder } : {}),
        },
        map: (raw) => mapReadMarkResult(raw, false),
    });
}

// 站内信箱

function getMailbox() {
    return v1Request<Mailbox>({
        url: "/api/v1/me/messages",
        method: "GET",
    });
}

function sendMessage(toUsername: string, title: string, content: string) {
    return v1Request<MessageItem>({
        url: "/api/v1/me/messages",
        method: "POST",
        data: { toUsername, title, content },
    });
}

/** 标记站内信已读：传具体 ids 或 all=true，走 `/api/v1/me/messages/read`。 */
function readMessages(payload: { ids?: number[]; all?: boolean }) {
    const all = payload.all ?? false;
    return v1Request<V1ReadMarkResult, ReadMarkReceipt>({
        url: "/api/v1/me/messages/read",
        method: "POST",
        data: { ids: payload.ids ?? [], all },
        map: (raw) => mapReadMarkResult(raw, all),
    });
}


function getDrafts() {
    return v1Request<MessageDraft[]>({
        url: "/api/v1/me/messages/drafts",
        method: "GET",
    });
}

/** 存草稿。**带 id 是改、不带是新建**——调用方必须把返回值的 id 接住，
 *  否则一次写信里点两次「存草稿」会攒出两条内容相同的草稿（后端只认 id）。 */
function saveDraft(payload: { id?: number; toUsername?: string; title?: string; content: string }) {
    return v1Request<MessageDraft>({
        url: "/api/v1/me/messages/drafts",
        method: "POST",
        data: {
            id: payload.id,
            toUsername: payload.toUsername ?? "",
            title: payload.title ?? "",
            content: payload.content,
        },
    });
}

/** 删草稿（幂等：没这条也回成功） */
function deleteDraft(id: number) {
    return v1Request<string>({
        url: `/api/v1/me/messages/drafts/${id}`,
        method: "DELETE",
    });
}

// 我的留言记录

function getMyTalks() {
    return v1Request<MyTalk[]>({
        url: "/api/v1/me/talks",
        method: "GET",
    });
}


interface V1MyQuotaResponse {
    used: number;
    limit: number;
    remaining: number;
    unlimited: boolean;
    pending_request?: {
        id: number;
        reason?: string | null;
        created_at: string;
    } | null;
}

interface V1AdminQuotaRequestDto {
    id: number;
    user_id: number;
    username: string;
    nickname: string;
    used: number;
    limit: number;
    reason?: string | null;
    status: number;
    note?: string | null;
    created_at: string;
    handled_at?: string | null;
}

/** 我的额度现状（个人中心「对话额度」页签），走 `/api/v1/me/quota` 统一契约。 */
function getMyQuota() {
    return v1Request<V1MyQuotaResponse, QuotaInfo>({
        url: "/api/v1/me/quota",
        method: "GET",
        map: (raw) => ({
            used: raw.used,
            limit: raw.limit,
            remaining: raw.remaining,
            unlimited: raw.unlimited,
            pendingRequest: raw.pending_request
                ? {
                      id: raw.pending_request.id,
                      reason: raw.pending_request.reason ?? null,
                      createdAt: raw.pending_request.created_at,
                  }
                : null,
        }),
    });
}

/** 提交一份额度重置申请，走 `/api/v1/me/quota/apply`（自动附带 Idempotency-Key）。 */
function applyQuotaReset(reason: string) {
    return v1Request<unknown, string>({
        url: "/api/v1/me/quota/apply",
        method: "POST",
        data: { reason },
        map: () => "ok",
    });
}

/** 申请队列（后台「额度管理」页签），走 `/api/v1/admin/quota-requests`。 */
function getQuotaRequests(status?: 'pending' | 'all') {
    return v1Request<V1AdminQuotaRequestDto[], QuotaRequestRow[]>({
        url: "/api/v1/admin/quota-requests",
        method: "GET",
        params: { status: status ?? "all", limit: 50 },
        map: (rows) =>
            (Array.isArray(rows) ? rows : []).map((row) => ({
                id: row.id,
                userId: row.user_id,
                username: row.username,
                nickname: row.nickname,
                used: row.used,
                limit: row.limit,
                reason: row.reason ?? null,
                status: row.status,
                note: row.note ?? null,
                createdAt: row.created_at,
                handledAt: row.handled_at ?? null,
            })),
    });
}

/** 批准 / 驳回一份申请，走 `/api/v1/admin/quota-requests/{id}/review`（幂等保护）。 */
function reviewQuotaRequest(id: number, approved: boolean, reason?: string) {
    return v1Request<unknown, string>({
        url: `/api/v1/admin/quota-requests/${id}/review`,
        method: "POST",
        data: { approved, reason: reason ?? "" },
        map: () => "ok",
    });
}

export {
    getProfile,
    updateNickname,
    changePassword,
    uploadAvatar,
    getFavorites,
    getFavoriteState,
    addFavorite,
    removeFavorite,
    getUnreadSummary,
    getNotifications,
    getPendingAnnouncement,
    deleteNotification,
    deleteMessage,
    readNotifications,
    updateNotificationsState,
    updateMessagesState,
    getMailbox,
    sendMessage,
    readMessages,
    getDrafts,
    saveDraft,
    deleteDraft,
    getMyTalks,
    getMyQuota,
    applyQuotaReset,
    getQuotaRequests,
    reviewQuotaRequest,
};
