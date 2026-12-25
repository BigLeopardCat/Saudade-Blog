import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
import {cleanup, fireEvent, render, screen, waitFor} from '@testing-library/react';
import GuidedTour from '../../src/components/Live2dAgent/GuidedTour';
import {
    FALLBACK_TOUR_MANIFEST,
    TOUR_STORAGE_KEY,
    filterSwitcherToursForAudience,
    filterToursForAudience,
    markTourCompleted,
    readSeenTourStorage,
    resolveTourById,
} from '../../src/components/Live2dAgent/GuidedTour/manifest';

describe('GuidedTour manifest, role filtering & spotlight overlay', () => {
    beforeEach(() => {
        localStorage.clear();
        document.body.innerHTML = '';
        vi.spyOn(globalThis, 'fetch').mockResolvedValue(
            new Response(JSON.stringify(FALLBACK_TOUR_MANIFEST), {
                status: 200,
                headers: {'Content-Type': 'application/json'},
            }),
        );
    });

    afterEach(() => {
        cleanup();
        vi.restoreAllMocks();
        document.body.innerHTML = '';
    });

    it('filters tours by role and resolves aliases cleanly', () => {
        const visitorTours = filterToursForAudience(FALLBACK_TOUR_MANIFEST, 'visitor');
        expect(visitorTours.some(t => t.id === 'onboarding-admin')).toBe(false);
        expect(visitorTours.some(t => t.id === 'onboarding-visitor')).toBe(true);
        expect(visitorTours.some(t => t.id === 'whats-new-latest')).toBe(true);

        const adminTours = filterToursForAudience(FALLBACK_TOUR_MANIFEST, 'admin');
        expect(adminTours.some(t => t.id === 'onboarding-admin')).toBe(true);
        expect(adminTours.some(t => t.id === 'task-admin-support')).toBe(true);

        // Task micro-tours stay hidden from the top global switcher bar to avoid clutter
        const switcherAdmin = filterSwitcherToursForAudience(FALLBACK_TOUR_MANIFEST, 'admin');
        expect(switcherAdmin.some(t => t.kind === 'task')).toBe(false);
        expect(resolveTourById(FALLBACK_TOUR_MANIFEST, 'task-uc-quota', 'user', '/').id).toBe('task-uc-quota');

        expect(resolveTourById(FALLBACK_TOUR_MANIFEST, 'auto', 'visitor', '/').id).toBe('onboarding-visitor');
        expect(resolveTourById(FALLBACK_TOUR_MANIFEST, 'auto', 'user', '/').id).toBe('onboarding-user');
        expect(resolveTourById(FALLBACK_TOUR_MANIFEST, 'auto', 'admin', '/').id).toBe('onboarding-user');
        expect(resolveTourById(FALLBACK_TOUR_MANIFEST, 'auto', 'admin', '/dashboard').id).toBe('onboarding-admin');
        expect(resolveTourById(FALLBACK_TOUR_MANIFEST, 'whats_new', 'visitor', '/').id).toBe('whats-new-latest');

        markTourCompleted('onboarding-visitor', '2026.12.25-tour-fishing');
        const seen = readSeenTourStorage();
        expect(seen.completedTours).toContain('onboarding-visitor');
        expect(seen.seenVersions).toContain('2026.12.25-tour-fishing');
        expect(localStorage.getItem(TOUR_STORAGE_KEY)).toBeTruthy();
    });

    it('injects compass button into #waifu-tool and walks through spotlight steps via custom event', async () => {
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

        render(<GuidedTour />);

        const tourBtn = await waitFor(() => {
            const el = document.getElementById('waifu-tool-tour');
            expect(el).toBeTruthy();
            return el!;
        });

        fireEvent.click(tourBtn);
        expect(await screen.findByRole('dialog', {name: '泠月喵交互式导览'})).toBeTruthy();
        expect(screen.getByText('欢迎来到 Sereno da Saudade！')).toBeTruthy();

        // Advance step
        fireEvent.click(screen.getByRole('button', {name: '下一步'}));
        expect(await screen.findByText('全站聚合搜索')).toBeTruthy();

        // Switch to What's New tab directly inside overlay
        fireEvent.click(screen.getByRole('tab', {name: '最新上线'}));
        expect(await screen.findByText(/上新①：陪泠月喵钓鱼抢鱼/)).toBeTruthy();

        // Close with Escape
        fireEvent.keyDown(window, {key: 'Escape'});
        await waitFor(() => {
            expect(screen.queryByRole('dialog', {name: '泠月喵交互式导览'})).toBeNull();
        });
    });

    it('launches specific tour via saudade-tour-start custom event', async () => {
        render(<GuidedTour />);
        window.dispatchEvent(new CustomEvent('saudade-tour-start', {detail: {tourId: 'whats-new-latest'}}));
        expect(await screen.findByRole('dialog', {name: '泠月喵交互式导览'})).toBeTruthy();
        expect(screen.getByText(/上新①：陪泠月喵钓鱼抢鱼/)).toBeTruthy();
    });
});
