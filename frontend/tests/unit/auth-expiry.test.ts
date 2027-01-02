import {afterEach, describe, expect, it, vi} from 'vitest';
import {
    buildAuthHeaders,
    clearAuthToken,
    isCookieSessionMarker,
    scrubLegacyJwtInStorage,
    startAuthExpiry,
    toSessionMarker,
} from '../../src/utils/authSession';
import http from '../../src/apis/axios';
const token = (exp: number) => `header.${btoa(JSON.stringify({sub: 7, role: 'user', exp}))}.signature`;
let stop: (() => void) | undefined;
afterEach(() => {
    stop?.(); stop = undefined;
    localStorage.clear();
    document.cookie = 'saudade_csrf=; Max-Age=0; Path=/';
    vi.useRealTimers();
});
describe('application session expiry', () => {
    it('clears credentials and notifies UI subscribers exactly once at expiration', () => {
        vi.useFakeTimers(); vi.setSystemTime(1_000_000);
        localStorage.setItem('tokenKey', token(1060));
        const changed = vi.fn(); window.addEventListener('auth-change', changed);
        stop = startAuthExpiry(); vi.advanceTimersByTime(60_001);
        expect(localStorage.getItem('tokenKey')).toBeNull(); expect(changed).toHaveBeenCalledTimes(1);
        window.removeEventListener('auth-change', changed);
    });
    it('reschedules rotation and rejects stale unauthorized responses', () => {
        vi.useFakeTimers(); vi.setSystemTime(1_000_000);
        const old = token(1060), fresh = token(1120);
        localStorage.setItem('tokenKey', old); stop = startAuthExpiry();
        localStorage.setItem('tokenKey', fresh); window.dispatchEvent(new Event('auth-change'));
        expect(clearAuthToken(`Bearer ${old}`)).toBe(false);
        vi.advanceTimersByTime(60_001); expect(localStorage.getItem('tokenKey')).toBe(fresh);
        vi.advanceTimersByTime(60_000); expect(localStorage.getItem('tokenKey')).toBeNull();
    });
    it('rechecks on focus after background timer suspension', () => {
        vi.useFakeTimers(); vi.setSystemTime(1_000_000);
        localStorage.setItem('tokenKey', token(1060)); stop = startAuthExpiry();
        vi.setSystemTime(1_120_000); window.dispatchEvent(new Event('focus'));
        expect(localStorage.getItem('tokenKey')).toBeNull();
    });
    it('scrubs legacy signed JWT in localStorage once saudade_csrf cookie exists', () => {
        const legacy = token(9999999999);
        localStorage.setItem('tokenKey', legacy);
        // Without CSRF cookie, keep legacy fixture untouched
        scrubLegacyJwtInStorage();
        expect(localStorage.getItem('tokenKey')).toBe(legacy);
        // With CSRF cookie, strip header & signature into unsigned cookie marker
        document.cookie = 'saudade_csrf=csrf-abc; Path=/';
        scrubLegacyJwtInStorage();
        const scrubbed = localStorage.getItem('tokenKey');
        expect(scrubbed).toBe(toSessionMarker(legacy));
        expect(isCookieSessionMarker(scrubbed)).toBe(true);
        expect(scrubbed).toMatch(/^cookie\.[^.]+\.session$/);
        expect(scrubbed).not.toContain('signature');
    });
    it('omits Authorization and attaches X-CSRF-Token for cookie sessions in fetch and axios', async () => {
        const marker = toSessionMarker(token(9999999999));
        localStorage.setItem('tokenKey', marker);
        document.cookie = 'saudade_csrf=csrf-xyz; Path=/';

        const postHeaders = buildAuthHeaders(marker, 'POST', {'Content-Type': 'application/json'});
        expect(postHeaders.Authorization).toBeUndefined();
        expect(postHeaders['X-CSRF-Token']).toBe('csrf-xyz');

        const getHeaders = buildAuthHeaders(marker, 'GET');
        expect(getHeaders.Authorization).toBeUndefined();
        expect(getHeaders['X-CSRF-Token']).toBeUndefined();

        let capturedHeaders: Record<string, unknown> = {};
        const resp = await http.post('/api/v1/test', {ok: true}, {
            adapter: async (config) => {
                capturedHeaders = {...(config.headers as Record<string, unknown>)};
                return {data: {code: 200}, status: 200, statusText: 'OK', headers: {}, config};
            },
        });
        expect(resp.status).toBe(200);
        expect(capturedHeaders.Authorization).toBeUndefined();
        expect(capturedHeaders['X-CSRF-Token']).toBe('csrf-xyz');
    });
});
