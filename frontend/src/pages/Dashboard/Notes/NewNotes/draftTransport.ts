import type {AutosaveDraftPayload, AutosaveDraftResult} from '../../../../apis/NoteMethods';
import type {V1Response} from '../../../../apis/v1Adapter';
import {readCsrfToken} from '../../../../utils/csrf';

// Fetch 的 keepalive 限额按 UTF-8 字节计，同一 fetch group 中多个请求共享 64KiB。
// 留余量仍不能保证浏览器接收请求；调用方必须等待业务回执，未确认时保持脏状态。
export const DRAFT_KEEPALIVE_BYTES = 60_000;
export async function postDraftKeepalive(
    payload: AutosaveDraftPayload,
    baseURL: string,
    token: string | null,
): Promise<V1Response<AutosaveDraftResult>> {
    const body = JSON.stringify(payload);
    if (new TextEncoder().encode(body).byteLength > DRAFT_KEEPALIVE_BYTES) {
        throw new Error('草稿超过 keepalive 字节限制，返回页面后重试');
    }
    if (!token) throw new Error('登录状态失效');
    const csrf = readCsrfToken();
    const response = await fetch(`${baseURL}/api/v1/admin/notes/drafts/autosave`, {
        method: 'POST',
        credentials: 'include',
        headers: {
            'Content-Type': 'application/json',
            Authorization: token.startsWith('Bearer ') ? token : `Bearer ${token}`,
            ...(csrf ? {'X-CSRF-Token': csrf} : {}),
        },
        body,
        keepalive: true,
    });
    const raw = (await response.json()) as {
        code?: number;
        message?: string;
        data?: unknown;
        error?: { message?: string };
    };
    const isOk = response.ok && !raw?.error && (raw?.code === undefined || raw.code === 200);
    const code = isOk ? 200 : (raw?.code && raw.code !== 200 ? raw.code : response.status);
    return {
        status: isOk ? 200 : response.status,
        data: {
            code,
            message: (raw?.error?.message || raw?.message || '').trim(),
            data: (isOk ? raw?.data : undefined) as AutosaveDraftResult,
        },
    };
}
