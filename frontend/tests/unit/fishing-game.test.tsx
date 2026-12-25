import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
import {cleanup, fireEvent, render, screen, waitFor} from '@testing-library/react';
import FishingGame from '../../src/components/Live2dAgent/FishingGame';
import {
    CATCH_BY_ID,
    CATCH_CATALOG,
    DIRECTIONS,
    EMPTY_CATCH_ITEM,
    FISHING_DEX_STORAGE_KEY,
    crabBonusWeight,
    emptyFishingState,
    loadGuestFishingState,
    rollCatch,
    rollDirectionSequence,
    saveGuestFishingState,
    settleLocalCatch,
} from '../../src/components/Live2dAgent/FishingGame/catalog';

describe('FishingGame v2 catalog, 10% miss & crab revenge mechanics', () => {
    beforeEach(() => {
        localStorage.clear();
    });

    it('rolls all 9 species plus empty hook, boosts crab rate when cat hoards fish, and generates valid arrow sequences', () => {
        const seen = new Set<string>();
        let baseCrabs = 0;
        let boostedCrabs = 0;
        for (let i = 0; i < 200; i++) {
            const c = rollCatch(() => i / 200, 0);
            seen.add(c.id);
            if (c.id === 'crab') baseCrabs += 1;
            if (rollCatch(() => i / 200, 14).id === 'crab') boostedCrabs += 1;
        }
        expect(seen.size).toBe(CATCH_CATALOG.length + 1);
        expect(seen.has('crab')).toBe(true);
        expect(seen.has('empty')).toBe(true);
        expect(crabBonusWeight(0)).toBe(0);
        expect(crabBonusWeight(4)).toBe(8);
        expect(crabBonusWeight(12)).toBe(14);
        expect(boostedCrabs).toBeGreaterThan(baseCrabs);

        const seq = rollDirectionSequence(4, () => 0.5);
        expect(seq).toHaveLength(4);
        expect(seq.every(dir => DIRECTIONS.includes(dir))).toBe(true);
    });

    it('splits user inventory (10% miss) from cat stolen stash, and crab pinches recover 0-3 fish', () => {
        let state = emptyFishingState();

        // 1. Cat snatches sardine and golden_tuna (random >= 0.1 -> stolen)
        const s1 = settleLocalCatch(state, CATCH_BY_ID.sardine, () => 0.5);
        expect(s1.outcome).toBe('stolen');
        state = s1.nextState;

        const s2 = settleLocalCatch(state, CATCH_BY_ID.golden_tuna, () => 0.8);
        expect(s2.outcome).toBe('stolen');
        state = s2.nextState;
        expect(state.stolenTotal).toBe(2);
        expect(state.lifetimeStolen).toBe(2);
        expect(state.inventoryTotal).toBe(0);

        // 2. 10% miss (random < 0.1) -> koi enters user inventory directly
        const s3 = settleLocalCatch(state, CATCH_BY_ID.koi, () => 0.05);
        expect(s3.outcome).toBe('escaped_to_user');
        state = s3.nextState;
        expect(state.inventoryTotal).toBe(1);
        expect(state.inventoryCounts.koi).toBe(1);

        // 3. Crab revenge rolls 3 drops (random = 0.9 -> floor(0.9 * 4) = 3), bounded by cat stash (2)
        const s4 = settleLocalCatch(state, CATCH_BY_ID.crab, () => 0.9);
        expect(s4.outcome).toBe('crab_revenge');
        expect(s4.recoveredIds).toHaveLength(2);
        state = s4.nextState;
        expect(state.crabPinches).toBe(1);
        expect(state.stolenTotal).toBe(0);
        expect(state.lifetimeStolen).toBe(2);
        expect(state.inventoryTotal).toBe(3);

        // 4. Empty catch leaves bag, stash, and discovered dex unchanged
        const sEmpty = settleLocalCatch(state, EMPTY_CATCH_ITEM, () => 0.5);
        expect(sEmpty.outcome).toBe('empty');
        expect(sEmpty.recoveredIds).toHaveLength(0);
        expect(sEmpty.nextState).toEqual(state);

        // 5. Persist & reload guest state cleanly
        saveGuestFishingState(state);
        expect(loadGuestFishingState()).toEqual(state);
    });

    it('falls back cleanly when localStorage has invalid data', () => {
        localStorage.setItem(FISHING_DEX_STORAGE_KEY, '{broken');
        expect(loadGuestFishingState()).toEqual(emptyFishingState());
    });
});

describe('FishingGame Plan-A toolbar integration, guest isolation & leaderboard tabs', () => {
    let fetchSpy: ReturnType<typeof vi.spyOn>;

    beforeEach(() => {
        localStorage.clear();
        document.body.innerHTML = '';
        document.body.className = '';
        vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
        fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(async input => {
            const url = String(input);
            if (url.includes('sort=crab')) {
                return new Response(JSON.stringify({data: {sort: 'crab', items: []}}), {
                    status: 200,
                    headers: {'Content-Type': 'application/json'},
                });
            }
            if (url.includes('sort=stolen')) {
                return new Response(
                    JSON.stringify({
                        data: {
                            sort: 'stolen',
                            items: [
                                {
                                    rank: 1,
                                    user_id: 1,
                                    nickname: 'Sora Saudade',
                                    avatar: '/api/protect/download/avatars/1.jpg',
                                    inventory_total: 2,
                                    stolen_total: 12,
                                    lifetime_stolen: 37,
                                    crab_pinches: 0,
                                    discovered_count: 6,
                                },
                            ],
                        },
                    }),
                    {status: 200, headers: {'Content-Type': 'application/json'}},
                );
            }
            return new Response(
                JSON.stringify({
                    data: {
                        sort: 'inventory',
                        items: [
                            {
                                rank: 1,
                                user_id: 1,
                                nickname: 'Sora Saudade',
                                avatar: '/api/protect/download/avatars/1.jpg',
                                inventory_total: 5,
                                stolen_total: 12,
                                lifetime_stolen: 37,
                                crab_pinches: 0,
                                discovered_count: 6,
                            },
                        ],
                    },
                }),
                {status: 200, headers: {'Content-Type': 'application/json'}},
            );
        });
    });

    afterEach(() => {
        cleanup();
        vi.restoreAllMocks();
        document.body.innerHTML = '';
        document.body.className = '';
    });

    it('injects button cleanly after built-in tools, keeps guest zero-server writes, and switches drawer tabs', async () => {
        const waifu = document.createElement('div');
        waifu.id = 'waifu';
        const toolBar = document.createElement('div');
        toolBar.id = 'waifu-tool';
        for (const id of ['waifu-tool-switch-model', 'waifu-tool-info', 'waifu-tool-quit', 'waifu-tool-hitokoto']) {
            const b = document.createElement('button');
            b.id = id;
            toolBar.appendChild(b);
        }
        waifu.appendChild(toolBar);
        document.body.appendChild(waifu);

        render(<FishingGame />);

        const btn = await waitFor(() => {
            const el = document.getElementById('waifu-tool-fishing');
            expect(el).toBeTruthy();
            return el!;
        });

        fireEvent.click(btn);
        expect(await screen.findByRole('dialog', {name: '泠月喵钓鱼小游戏'})).toBeTruthy();
        expect(document.body.classList.contains('saudade-fishing-active')).toBe(true);

        // Guest mode must not call /api/v1/me/fishing
        expect(fetchSpy).not.toHaveBeenCalled();

        // Open Bag & Dex drawer, verify guest banner, switch to Leaderboard tab & inspect distinct boards + avatar
        fireEvent.click(screen.getByRole('button', {name: /图鉴与排行/}));
        expect(screen.getByText(/当前为访客模式/)).toBeTruthy();
        fireEvent.click(screen.getByRole('button', {name: '全站排行榜'}));
        await waitFor(() => {
            expect(fetchSpy).toHaveBeenCalledWith(
                expect.stringContaining('/api/v1/public/fishing/leaderboard?sort=inventory'),
                expect.anything(),
            );
        });
        expect(await screen.findByText('背包 5 条')).toBeTruthy();
        const avatarImg = screen.getByRole('img', {name: 'Sora Saudade'}) as HTMLImageElement;
        expect(avatarImg.getAttribute('src')).toContain('/api/protect/download/avatars/1.jpg');

        fireEvent.click(screen.getByRole('button', {name: '被抢榜'}));
        expect(await screen.findByText('被抢 37 条')).toBeTruthy();

        fireEvent.click(screen.getByRole('button', {name: '螃蟹复仇榜'}));
        expect(await screen.findByText(/还没有钓手用大螃蟹夹哭过泠月喵/)).toBeTruthy();

        // Exit cleanly via Escape
        fireEvent.keyDown(window, {key: 'Escape'});
        await waitFor(() => {
            expect(screen.queryByRole('dialog', {name: '泠月喵钓鱼小游戏'})).toBeNull();
        });
        expect(document.body.classList.contains('saudade-fishing-active')).toBe(false);
    });

    it('supports launching via custom saudade-fishing-start event', async () => {
        render(<FishingGame />);
        window.dispatchEvent(new CustomEvent('saudade-fishing-start'));
        expect(await screen.findByRole('dialog', {name: '泠月喵钓鱼小游戏'})).toBeTruthy();
        fireEvent.click(screen.getByRole('button', {name: '收竿退出'}));
        await waitFor(() => {
            expect(screen.queryByRole('dialog', {name: '泠月喵钓鱼小游戏'})).toBeNull();
        });
    });
});
