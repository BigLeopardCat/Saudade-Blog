import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
import {cleanup, fireEvent, render, screen, waitFor} from '@testing-library/react';
import FishingGame from '../../src/components/Live2dAgent/FishingGame';
import {
    CATCH_CATALOG,
    FISHING_DEX_STORAGE_KEY,
    emptyDex,
    getUnlockedCount,
    loadFishingDex,
    recordCatch,
    rollCatch,
    saveFishingDex,
} from '../../src/components/Live2dAgent/FishingGame/catalog';

describe('FishingGame catalog & persistence', () => {
    beforeEach(() => {
        localStorage.clear();
    });

    it('rolls valid catches across the full probability range', () => {
        expect(rollCatch(() => 0).id).toBe('sardine');
        expect(rollCatch(() => 0.999).id).toBe('sign_404');
        const seen = new Set<string>();
        for (let i = 0; i < 100; i++) {
            seen.add(rollCatch(() => i / 100).id);
        }
        expect(seen.size).toBe(CATCH_CATALOG.length);
    });

    it('tracks stolen fish vs rejected trash separately and persists safely', () => {
        const fish = CATCH_CATALOG.find(item => item.id === 'golden_tuna')!;
        const trash = CATCH_CATALOG.find(item => item.id === 'boot')!;

        let dex = emptyDex();
        dex = recordCatch(dex, fish, 1000);
        dex = recordCatch(dex, trash, 2000);
        saveFishingDex(dex);

        const loaded = loadFishingDex();
        expect(loaded.stolenTotal).toBe(1);
        expect(loaded.trashTotal).toBe(1);
        expect(loaded.counts.golden_tuna).toBe(1);
        expect(loaded.counts.boot).toBe(1);
        expect(loaded.lastCatchId).toBe('boot');
        expect(getUnlockedCount(loaded)).toBe(2);
    });

    it('falls back cleanly when localStorage has invalid data', () => {
        localStorage.setItem(FISHING_DEX_STORAGE_KEY, '{broken');
        expect(loadFishingDex()).toEqual(emptyDex());
    });
});

describe('FishingGame Plan-A toolbar integration & stage lifecycle', () => {
    beforeEach(() => {
        localStorage.clear();
        document.body.innerHTML = '';
        document.body.className = '';
        vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    });

    afterEach(() => {
        cleanup();
        vi.restoreAllMocks();
        document.body.innerHTML = '';
        document.body.className = '';
    });

    it('injects the fishing button into #waifu-tool, toggles Live2D handoff, opens dex, and exits cleanly on Escape', async () => {
        const waifu = document.createElement('div');
        waifu.id = 'waifu';
        const toolBar = document.createElement('div');
        toolBar.id = 'waifu-tool';
        const chatBtn = document.createElement('button');
        chatBtn.id = 'waifu-tool-hitokoto';
        toolBar.appendChild(chatBtn);
        waifu.appendChild(toolBar);
        document.body.appendChild(waifu);

        render(<FishingGame />);

        const btn = await waitFor(() => {
            const el = document.getElementById('waifu-tool-fishing');
            expect(el).toBeTruthy();
            return el!;
        });

        // Open fishing mini-game
        fireEvent.click(btn);
        const dialog = await screen.findByRole('dialog', {name: '泠月喵钓鱼小游戏'});
        expect(dialog).toBeTruthy();
        expect(document.body.classList.contains('saudade-fishing-active')).toBe(true);

        // Toggle Fish Dex popover
        const dexBtn = screen.getByRole('button', {name: /抢鱼图鉴/});
        fireEvent.click(dexBtn);
        expect(screen.getByText('泠月喵战利品图鉴')).toBeTruthy();

        // Exit via Escape and verify Live2D class is restored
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
