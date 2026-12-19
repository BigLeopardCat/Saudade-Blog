/**
 * 站点身份优先取服务端实时注入的 `<script id="saudade-site-meta" type="application/json">`
 *（单一事实源：数据库 `web_info`），缺失或本地纯前端预览时回落到 vite.config.ts 的构建期常量。
 */

export interface RuntimeSiteMeta {
    url?: string;
    author?: string;
    title?: string;
    description?: string;
    keywords?: string;
}

export function readRuntimeSiteMeta(): RuntimeSiteMeta | undefined {
    if (typeof document !== 'undefined') {
        const el = document.getElementById('saudade-site-meta');
        if (el?.textContent) {
            try {
                const parsed: unknown = JSON.parse(el.textContent);
                if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
                    return parsed as RuntimeSiteMeta;
                }
            } catch {
                /* Ignore malformed runtime metadata script and fall back to build-time values. */
            }
        }
    }
    if (typeof window !== 'undefined') {
        const injected = (window as Window & { __SAUDADE_SITE__?: unknown }).__SAUDADE_SITE__;
        if (injected && typeof injected === 'object' && !Array.isArray(injected)) {
            return injected as RuntimeSiteMeta;
        }
    }
    return undefined;
}

export function pickSiteMetaValue(runtimeVal: unknown, buildVal: string): string {
    if (typeof runtimeVal === 'string') {
        const trimmed = runtimeVal.trim();
        if (trimmed) return trimmed;
    }
    return buildVal;
}

const runtimeMeta = readRuntimeSiteMeta();

/** 形如 `https://example.com`，**无尾斜杠**（拼接 `SITE_URL + '/article/1'` 是常见写法）。 */
// Portable distribution images resolve their public origin in the browser.
export const SITE_URL =
    pickSiteMetaValue(runtimeMeta?.url, __SITE_URL__).replace(/\/+$/, '')
    || (typeof window !== 'undefined' && window.location?.origin ? window.location.origin : '');

/** 站点署名（`<meta name="author">`）；空串表示没配。 */
export const SITE_AUTHOR = pickSiteMetaValue(runtimeMeta?.author, __SITE_AUTHOR__);

/** 站名（`<title>` / og:title / 各页标题后缀 `X | 站名`）。 */
export const SITE_TITLE = pickSiteMetaValue(runtimeMeta?.title, __SITE_TITLE__);

/** 站点描述（`<meta name="description">` / og:description / twitter:description）。 */
export const SITE_DESCRIPTION = pickSiteMetaValue(runtimeMeta?.description, __SITE_DESCRIPTION__);

/** keywords（`<meta name="keywords">`）；空串表示没配，构建时整行删掉。 */
export const SITE_KEYWORDS = pickSiteMetaValue(runtimeMeta?.keywords, __SITE_KEYWORDS__);
