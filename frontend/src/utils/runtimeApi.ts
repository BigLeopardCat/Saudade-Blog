export const runtimeBaseURL = import.meta.env.VITE_HTTP_BASEURL || (window.location.port === '4173' || window.location.port === '5173' ? window.location.protocol + "//" + window.location.hostname + ":3000" : '');

/** Optional CDN origin for public media only; authenticated API calls stay on the runtime host. */
export const cdnBaseURL = (import.meta.env.VITE_CDN_BASEURL || '').replace(/\/+$/, '');

const CDN_ASSET_PREFIXES = ['/api/protect/download/', '/api/public/media/'];

export const resolveApiAssetUrl = (url?: string) => {
    if (!url) {
        return '';
    }
    const trimmed = url.trim();
    if (!trimmed || trimmed.startsWith('//')) {
        return '';
    }
    if (/^(https?:|blob:)/i.test(trimmed)) {
        return trimmed;
    }
    if (/^data:image\/(png|jpe?g|gif|webp|avif|svg\+xml)(;base64)?,/i.test(trimmed)) {
        return trimmed;
    }
    if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/i.test(trimmed)) {
        return '';
    }
    if (trimmed.startsWith('/api/')) {
        if (cdnBaseURL && CDN_ASSET_PREFIXES.some(prefix => trimmed.startsWith(prefix))) {
            return `${cdnBaseURL}${trimmed}`;
        }
        return `${runtimeBaseURL}${trimmed}`;
    }
    return trimmed.startsWith('/') ? trimmed : '';
};
