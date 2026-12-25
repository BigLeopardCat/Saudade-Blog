import { render, screen } from '@testing-library/react';
import { configureStore } from '@reduxjs/toolkit';
import { Provider } from 'react-redux';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DASHBOARD_NAV_ITEMS } from '../../src/pages/Dashboard/navItems';
import ArticleRecord from '../../src/components/articleRecord';
import { catalogApi } from '../../src/store/catalogApi';
import {
    clearArticleCache,
    evictCachedArticle,
    readCachedArticle,
    writeCachedArticle,
} from '../../src/frontHome/Content/ReadArticle/articleCache';
import userReducer, {
    fetchSocial,
    fetchUserInfo,
    resetPublicProfileCache,
} from '../../src/store/components/user';
import type { NoteType } from '../../src/interface/NoteType';

const httpMock = vi.fn();
vi.mock('../../src/apis/axios.tsx', () => ({
    default: (...args: unknown[]) => httpMock(...args),
}));

const getNoteFeedMock = vi.fn();
vi.mock('../../src/apis/NoteMethods.tsx', () => ({
    getNoteFeed: (...args: unknown[]) => getNoteFeedMock(...args),
}));

afterEach(() => {
    clearArticleCache();
    resetPublicProfileCache();
    httpMock.mockReset();
    getNoteFeedMock.mockReset();
});

describe('Dashboard sidebar & navigation invariants', () => {
    it('assigns distinct icons to every sidebar item including support desk and talks', () => {
        const icons = DASHBOARD_NAV_ITEMS.map((item) => item.icon);
        expect(new Set(icons).size).toBe(icons.length);
        const talks = DASHBOARD_NAV_ITEMS.find((item) => item.to === 'comments');
        const support = DASHBOARD_NAV_ITEMS.find((item) => item.to === 'support');
        expect(talks).toBeTruthy();
        expect(support).toBeTruthy();
        expect(support?.icon).not.toBe(talks?.icon);
    });
});

describe('ArticleRecord bounded feed loader & layout render', () => {
    it('fetches bounded feed (limit 20) and renders title, summary, and date without crashing', async () => {
        getNoteFeedMock.mockResolvedValue({
            status: 200,
            data: {
                code: 200,
                data: {
                    items: [
                        {
                            key: 132,
                            noteKey: 132,
                            noteTitle: 'Saudade Blog Agent 写入安全',
                            description: '深入拆解短期身份委托与幂等执行账。',
                            updateTime: '2026-12-19 19:35:00',
                            noteTags: '',
                            noteTagRefs: [],
                        },
                    ],
                    nextCursor: null,
                },
            },
        });
        const store = configureStore({
            reducer: {
                tags: () => ({ tag: [] }),
                user: () => ({ social: { socialGithub: '' } }),
                [catalogApi.reducerPath]: catalogApi.reducer,
            },
            middleware: (getDefaultMiddleware) => getDefaultMiddleware().concat(catalogApi.middleware),
        });

        render(
            <Provider store={store}>
                <MemoryRouter>
                    <ArticleRecord isDark={false} />
                </MemoryRouter>
            </Provider>,
        );

        expect(await screen.findByText('Saudade Blog Agent 写入安全')).toBeTruthy();
        expect(screen.getByText('深入拆解短期身份委托与幂等执行账。')).toBeTruthy();
        expect(getNoteFeedMock).toHaveBeenCalledWith({ limit: 20 }, expect.any(AbortSignal));
    });
});

describe('Frontend caching & deduplication', () => {
    it('evicts oldest entries past LRU capacity and honors explicit eviction', () => {
        for (let i = 1; i <= 25; i++) {
            writeCachedArticle(String(i), { noteKey: i, noteTitle: `Note ${i}` } as unknown as NoteType);
        }
        expect(readCachedArticle('1')).toBeNull();
        expect(readCachedArticle('5')).toBeNull();
        expect(readCachedArticle('25')?.noteTitle).toBe('Note 25');
        evictCachedArticle('25');
        expect(readCachedArticle('25')).toBeNull();
    });

    it('deduplicates concurrent and repeated fetchUserInfo / fetchSocial within TTL', async () => {
        httpMock.mockImplementation((cfg: { url?: string }) => {
            if (cfg.url === '/api/public/user') {
                return Promise.resolve({
                    status: 200,
                    data: {
                        code: 200,
                        data: {
                            userAvatar: '/avatar.png',
                            userTalk: 'hello',
                            blogAuthor: 'Saudade',
                            blogTitle: 'Saudade Blog',
                            blogIcp: '',
                            blogPublicIcp: '',
                            blogCopyright: '',
                        },
                    },
                });
            }
            return Promise.resolve({
                status: 200,
                data: { code: 200, data: { socialGithub: 'https://github.com/BigLeopardCat' } },
            });
        });

        const store = configureStore({ reducer: { user: userReducer } });
        const ttl = { ttlMs: 5 * 60 * 1000 };
        await Promise.all([
            store.dispatch(fetchUserInfo(ttl)),
            store.dispatch(fetchUserInfo(ttl)),
            store.dispatch(fetchSocial(ttl)),
            store.dispatch(fetchSocial(ttl)),
        ]);
        // Subsequent mounts within TTL hit cache instead of network.
        await store.dispatch(fetchUserInfo(ttl));
        await store.dispatch(fetchSocial(ttl));

        expect(httpMock).toHaveBeenCalledTimes(2);
        // Calling without ttlMs forces a fresh network read.
        await store.dispatch(fetchUserInfo());
        expect(httpMock).toHaveBeenCalledTimes(3);
    });
});
