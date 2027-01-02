import {getTokenClaims} from './auth';
import {isMutatingMethod, readCsrfToken} from './csrf';

const key = 'tokenKey';
const bare = (token: string | null | undefined) => token?.replace(/^Bearer\s+/i, '') || null;

export function isCookieSessionMarker(token?: string | null): boolean {
    const clean = bare(token);
    return Boolean(clean && clean.startsWith('cookie.'));
}

/** Strip header + HMAC signature from a legacy JWT, leaving only the unsigned payload marker. */
export function toSessionMarker(token: string): string {
    const clean = bare(token) || '';
    if (clean.startsWith('cookie.')) return clean;
    const parts = clean.split('.');
    if (parts.length === 3 && parts[1]) {
        return `cookie.${parts[1]}.session`;
    }
    return clean;
}

/** Upgrade any legacy JWT in localStorage to a signature-free cookie session marker once csrf cookie exists. */
export function scrubLegacyJwtInStorage(): void {
    try {
        purgeLegacyJwtCacheKeys();
        const current = localStorage.getItem(key);
        if (!current || isCookieSessionMarker(current)) return;
        if (!readCsrfToken()) return;
        const marker = toSessionMarker(current);
        if (marker !== current && marker.startsWith('cookie.')) {
            localStorage.setItem(key, marker);
        }
    } catch { /* ignore storage restrictions */ }
}

/**
 * Build request headers for same-origin fetch calls:
 * - Cookie-backed sessions (`cookie.<payload>.session`) omit `Authorization`.
 * - Non-cookie tokens (e.g. test fixtures) retain `Authorization: Bearer`.
 * - Mutating methods attach `X-CSRF-Token` from the `saudade_csrf` cookie.
 */
export function buildAuthHeaders(
    token: string | null | undefined,
    method: string = 'GET',
    extra: Record<string, string> = {},
): Record<string, string> {
    const headers: Record<string, string> = {...extra};
    const clean = bare(token);
    if (clean && !clean.startsWith('cookie.')) {
        headers.Authorization = `Bearer ${clean}`;
    }
    if (isMutatingMethod(method)) {
        const csrf = readCsrfToken();
        if (csrf && !headers['X-CSRF-Token'] && !headers['x-csrf-token']) {
            headers['X-CSRF-Token'] = csrf;
        }
    }
    return headers;
}

function purgeLegacyJwtCacheKeys(): void {
    try {
        for (let i = localStorage.length - 1; i >= 0; i--) {
            const k = localStorage.key(i);
            if (k && (k.startsWith('chat_conv_eyJ') || k.startsWith('chat_history_eyJ'))) {
                localStorage.removeItem(k);
            }
        }
    } catch { /* ignore storage restrictions */ }
}

/** An old failed request must never sign out a newly authenticated session. */
export function clearAuthToken(expected?: string | null): boolean {
    const current = localStorage.getItem(key);
    purgeLegacyJwtCacheKeys();
    if (!current || (expected !== undefined && bare(expected) !== bare(current))) return false;
    localStorage.removeItem(key);
    window.dispatchEvent(new Event('auth-change'));
    return true;
}

/** Explicitly expire HttpOnly server cookies and clear all client auth state. */
export async function signOutSession(): Promise<void> {
    const csrf = readCsrfToken();
    try {
        await fetch('/api/logout', {
            method: 'POST',
            credentials: 'include',
            headers: csrf ? {'X-CSRF-Token': csrf} : {},
        });
    } catch {
        /* Always finish local sign-out even when offline. */
    }
    purgeLegacyJwtCacheKeys();
    localStorage.removeItem(key);
    window.dispatchEvent(new CustomEvent('auth-change'));
}

let owners = 0;
let dispose: (() => void) | undefined;

/** One expiry timer for the whole application, including background-tab recovery. */
export function startAuthExpiry(): () => void {
    if (owners++ === 0) {
        let timer: number | undefined;
        const refresh = () => {
            window.clearTimeout(timer);
            scrubLegacyJwtInStorage();
            const token = localStorage.getItem(key);
            if (!token) return;
            const exp = getTokenClaims(token)?.exp;
            if (typeof exp !== 'number' || !Number.isFinite(exp) || exp * 1000 <= Date.now()) {
                clearAuthToken(token);
                return;
            }
            timer = window.setTimeout(refresh, Math.min(2_147_483_647, exp * 1000 - Date.now() + 1));
        };
        const visible = () => { if (!document.hidden) refresh(); };
        window.addEventListener('auth-change', refresh);
        window.addEventListener('storage', refresh);
        window.addEventListener('focus', refresh);
        document.addEventListener('visibilitychange', visible);
        dispose = () => {
            window.clearTimeout(timer);
            window.removeEventListener('auth-change', refresh);
            window.removeEventListener('storage', refresh);
            window.removeEventListener('focus', refresh);
            document.removeEventListener('visibilitychange', visible);
        };
        refresh();
    }
    let stopped = false;
    return () => {
        if (stopped) return;
        stopped = true;
        if (--owners === 0) { dispose?.(); dispose = undefined; }
    };
}
