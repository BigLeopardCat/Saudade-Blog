import type { AxiosRequestConfig, Method } from 'axios';
import http from './axios.tsx';
import type { Envelope } from './ProfileMethods.tsx';

export interface V1Response<T> {
    status: number;
    data: Envelope<T> & { total?: number };
}

interface V1RawBody<T> {
    code?: number;
    data?: T;
    total?: number;
    meta?: {
        total?: number;
    };
    error?: {
        code?: string;
        message?: string;
    };
    message?: string;
}

const MUTATING_METHODS = new Set(['POST', 'PUT', 'PATCH', 'DELETE']);

function makeIdempotencyKey(): string {
    if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
        return crypto.randomUUID();
    }
    return `idem-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`;
}

export interface V1RequestOptions<TRaw, TOut> {
    url: string;
    method?: Method;
    data?: unknown;
    params?: Record<string, unknown>;
    signal?: AbortSignal;
    timeout?: number;
    idempotent?: boolean;
    map?: (raw: TRaw) => TOut;
}

/**
 * Call a `/api/v1/*` REST endpoint and adapt its `{ data } / { error }` response
 * into the existing `Envelope<T>` shape used by UI callers and RTK Query slices.
 *
 * - HTTP 2xx -> `{ status: 200, data: { code: 200, message: '', data: mapped } }`
 * - HTTP 4xx (except 401, which falls through to axios's global session expiry handler)
 *   -> `{ status: res.status, data: { code: res.status, message: error.message, data: undefined } }`
 * - Mutating methods automatically attach an `Idempotency-Key` header.
 */
export async function v1Request<TRaw, TOut = TRaw>(
    opts: V1RequestOptions<TRaw, TOut>,
): Promise<V1Response<TOut>> {
    const method = (opts.method ?? 'GET').toUpperCase() as Method;
    const headers: Record<string, string> = {};
    if (opts.idempotent !== false && MUTATING_METHODS.has(method)) {
        headers['Idempotency-Key'] = makeIdempotencyKey();
    }
    const config: AxiosRequestConfig = {
        url: opts.url,
        method,
        data: opts.data,
        params: opts.params,
        signal: opts.signal,
        timeout: opts.timeout,
        headers,
        validateStatus: (status) => status >= 200 && status < 500 && status !== 401,
    };
    const res = await http.request<V1RawBody<TRaw>>(config);
    const body = res.data;
    if (
        res.status >= 200
        && res.status < 300
        && !body?.error
        && (body?.code === undefined || body.code === 200)
    ) {
        const raw = body?.data as TRaw;
        const mapped = opts.map ? opts.map(raw) : (raw as unknown as TOut);
        const total = typeof body?.meta?.total === 'number'
            ? body.meta.total
            : typeof body?.total === 'number'
                ? body.total
                : undefined;
        return {
            status: 200,
            data: {
                code: 200,
                message: '',
                data: mapped,
                ...(total !== undefined ? { total } : {}),
            },
        };
    }
    const errCode = body?.code && body.code !== 200 ? body.code : res.status;
    const errMessage = (body?.error?.message || body?.message || '').trim();
    return {
        status: res.status,
        data: {
            code: errCode,
            message: errMessage,
            data: undefined as unknown as TOut,
        },
    };
}
