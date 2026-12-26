import {createApi, fakeBaseQuery} from '@reduxjs/toolkit/query/react';
import {clearAuthToken} from '../utils/authSession';
import {getLiveAuthToken} from '../utils/useAuthToken';
import {runtimeBaseURL} from '../utils/runtimeApi';
import {isMutatingMethod, readCsrfToken} from '../utils/csrf';

export type CaseKind = 'question' | 'ticket';
export type Status = 'waiting_staff' | 'waiting_user' | 'resolved';
export type Action = 'reply' | 'escalate' | 'resolve' | 'approve' | 'reject' | 'reopen' | 'rate';
export interface Ticket {
    id: number;
    ownerId: number;
    kind: CaseKind;
    category?: string | null;
    subject: string;
    status: Status;
    version: number;
    updatedAt: string;
    rating?: number | null;
    ratingComment?: string | null;
    ratedAt?: string | null;
    escalationMode?: string | null;
    supportsApproval?: boolean;
}
export interface Entry {
    id: number;
    sender: 'customer' | 'staff' | 'assistant';
    action: Action | 'open_question' | 'open_ticket';
    body: string;
    createdAt: string;
}
export interface Page<T> {items: T[]; nextBefore: number | null}
export interface Detail {case: Ticket; events: Page<Entry>; guidance?: {topic: Topic | null} | null}
export interface Topic {
    id: string;
    category?: string | null;
    question: string;
    answer: string;
    href: string;
    keywords?: string[];
}

export interface SupportApiError {
    message: string;
    status: number;
}

export interface SupportReadArg {
    path: string;
    ownerUserId: number | null;
}

export interface SupportWriteArg {
    path: string;
    token: string;
    body: Record<string, unknown>;
}

async function supportRequest<T>(
    path: string,
    token: string | null,
    init: RequestInit,
): Promise<{data: T} | {error: SupportApiError}> {
    if (token && token !== getLiveAuthToken()) {
        return {error: {message: '登录状态已变化', status: 401}};
    }
    const headers: Record<string, string> = {};
    if (token) headers.Authorization = 'Bearer ' + token;
    if (init.body) headers['Content-Type'] = 'application/json';
    if (isMutatingMethod(init.method)) {
        const csrf = readCsrfToken();
        if (csrf) headers['X-CSRF-Token'] = csrf;
        if (typeof init.body === 'string') {
            try {
                const parsed = JSON.parse(init.body) as {requestId?: unknown};
                if (typeof parsed?.requestId === 'string' && parsed.requestId.trim()) {
                    headers['Idempotency-Key'] = parsed.requestId.trim();
                }
            } catch { /* non-JSON body */ }
        }
    }
    try {
        const response = await fetch(runtimeBaseURL + path, {
            ...init,
            headers,
            cache: 'no-store',
            credentials: 'same-origin',
        });
        if (token && getLiveAuthToken() !== token) {
            return {error: {message: '登录状态已变化', status: 401}};
        }
        if (response.status === 401 && token) clearAuthToken(token);
        const envelope = await response.json().catch(() => null);
        const isV1 = path.startsWith('/api/v1/');
        const failed = isV1
            ? !response.ok || envelope == null || envelope.error != null || !('data' in envelope)
            : !response.ok || envelope?.code !== 200;
        if (failed) {
            const errMessage =
                (typeof envelope?.error?.message === 'string' && envelope.error.message)
                || (typeof envelope?.message === 'string' && envelope.message)
                || (response.status === 403 ? '无权访问' : '客服服务暂时不可用');
            return {
                error: {
                    message: errMessage,
                    status: response.status,
                },
            };
        }
        return {data: envelope.data as T};
    } catch (error) {
        return {
            error: {
                message: error instanceof Error ? error.message : '客服服务暂时不可用',
                status: 0,
            },
        };
    }
}

export const supportApi = createApi({
    reducerPath: 'supportApi',
    baseQuery: fakeBaseQuery<SupportApiError>(),
    tagTypes: ['Support'],
    keepUnusedDataFor: 180,
    refetchOnFocus: true,
    refetchOnReconnect: true,
    endpoints: build => ({
        read: build.query<unknown, SupportReadArg>({
            queryFn: ({path, ownerUserId}, {signal}) => {
                const token = ownerUserId !== null ? getLiveAuthToken() : null;
                return supportRequest<unknown>(path, token, {signal});
            },
            providesTags: ['Support'],
        }),
        write: build.mutation<Ticket, SupportWriteArg>({
            queryFn: ({path, token, body}) =>
                supportRequest<Ticket>(path, token, {method: 'POST', body: JSON.stringify(body)}),
            invalidatesTags: ['Support'],
        }),
    }),
});

export const {useReadQuery: useSupportReadQuery, useWriteMutation: useSupportWriteMutation} = supportApi;
