import type { NoteType } from '../../../interface/NoteType';

const ARTICLE_CACHE_MAX = 20;
const ARTICLE_CACHE_TTL_MS = 2 * 60 * 1000;

interface CacheEntry {
    data: NoteType;
    cachedAt: number;
}

const cache = new Map<string, CacheEntry>();

export function readCachedArticle(id: string): NoteType | null {
    const hit = cache.get(id);
    if (!hit) return null;
    if (Date.now() - hit.cachedAt > ARTICLE_CACHE_TTL_MS) {
        cache.delete(id);
        return null;
    }
    // Refresh insertion order for LRU eviction.
    cache.delete(id);
    cache.set(id, hit);
    return hit.data;
}

export function writeCachedArticle(id: string, data: NoteType): void {
    cache.delete(id);
    cache.set(id, { data, cachedAt: Date.now() });
    while (cache.size > ARTICLE_CACHE_MAX) {
        const oldest = cache.keys().next().value;
        if (oldest === undefined) break;
        cache.delete(oldest);
    }
}

export function evictCachedArticle(id: string): void {
    cache.delete(id);
}

export function clearArticleCache(): void {
    cache.clear();
}
