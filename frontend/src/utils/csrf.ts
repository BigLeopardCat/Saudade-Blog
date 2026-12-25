const CSRF_COOKIE_NAME = 'saudade_csrf';

export function readCsrfToken(): string | null {
    if (typeof document === 'undefined' || !document.cookie) return null;
    for (const part of document.cookie.split(';')) {
        const idx = part.indexOf('=');
        if (idx <= 0) continue;
        const name = part.slice(0, idx).trim();
        if (name === CSRF_COOKIE_NAME) {
            const val = decodeURIComponent(part.slice(idx + 1).trim());
            return val || null;
        }
    }
    return null;
}

export function isMutatingMethod(method?: string): boolean {
    const upper = (method || 'GET').toUpperCase();
    return upper === 'POST' || upper === 'PUT' || upper === 'PATCH' || upper === 'DELETE';
}
