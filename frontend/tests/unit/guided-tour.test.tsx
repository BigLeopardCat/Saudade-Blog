import {readdirSync, readFileSync} from 'node:fs';
import path from 'node:path';
import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
import {act, cleanup, fireEvent, render, screen, waitFor} from '@testing-library/react';
import GuidedTour from '../../src/components/Live2dAgent/GuidedTour';
import {computeCardPosition} from '../../src/components/Live2dAgent/GuidedTour/cardPosition';
import {
    setTourActiveState,
    setTourRevealScopes,
    useTourReveal,
} from '../../src/components/Live2dAgent/GuidedTour/tourReveal';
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
        expect(await screen.findByText(/上新①：陪泠月喵同心环钓鱼抢鱼/)).toBeTruthy();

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
        expect(screen.getByText(/上新①：陪泠月喵同心环钓鱼抢鱼/)).toBeTruthy();
    });

    it('broadcasts header reveal lock, scrolls off-screen targets into view, and tracks moving targets continuously', async () => {
        const events: boolean[] = [];
        const onTourActive = (ev: Event) => {
            events.push(Boolean((ev as CustomEvent<{active?: boolean}>).detail?.active));
        };
        window.addEventListener('saudade-tour-active', onTourActive);

        // Create a search button that starts hidden off-top (simulating auto-hidden header), then slides in and shifts right
        const searchBtn = document.createElement('button');
        searchBtn.setAttribute('data-tour', 'nav-search');
        let currentRect = {left: 120, top: -80, width: 64, height: 32, right: 184, bottom: -48, x: 120, y: -80, toJSON: () => ({})};
        searchBtn.getBoundingClientRect = () => currentRect as DOMRect;
        const scrollSpy = vi.fn();
        searchBtn.scrollIntoView = scrollSpy;
        document.body.appendChild(searchBtn);

        render(<GuidedTour />);
        window.dispatchEvent(new CustomEvent('saudade-tour-start', {detail: {tourId: 'onboarding-visitor'}}));
        expect(await screen.findByRole('dialog', {name: '泠月喵交互式导览'})).toBeTruthy();
        expect(document.body.classList.contains('saudade-tour-active')).toBe(true);
        expect(events).toContain(true);

        // Advance to step 2 (targets [data-tour="nav-search"])
        fireEvent.click(screen.getByRole('button', {name: '下一步'}));
        expect(await screen.findByText('全站聚合搜索')).toBeTruthy();

        // While off-screen (top: -80), no phantom spotlight ring should be shown, and scrollIntoView is invoked
        await waitFor(() => expect(scrollSpy).toHaveBeenCalled());
        expect(document.querySelector('.saudade-tour-ring')).toBeNull();

        // Simulate header sliding into view at (120, 14)
        currentRect = {left: 120, top: 14, width: 64, height: 32, right: 184, bottom: 46, x: 120, y: 14, toJSON: () => ({})};
        await waitFor(() => {
            const ring = document.querySelector<HTMLElement>('.saudade-tour-ring');
            expect(ring).toBeTruthy();
            expect(parseFloat(ring!.style.left)).toBeCloseTo(110, 0);
        });

        // Simulate dynamic layout shift (e.g. sidebar expanding) moving element to left: 300
        currentRect = {left: 300, top: 14, width: 64, height: 32, right: 364, bottom: 46, x: 300, y: 14, toJSON: () => ({})};
        await waitFor(() => {
            const ring = document.querySelector<HTMLElement>('.saudade-tour-ring');
            expect(ring).toBeTruthy();
            expect(parseFloat(ring!.style.left)).toBeGreaterThan(260);
        });

        // Closing releases header reveal lock
        fireEvent.keyDown(window, {key: 'Escape'});
        await waitFor(() => {
            expect(document.body.classList.contains('saudade-tour-active')).toBe(false);
        });
        expect(events[events.length - 1]).toBe(false);
        window.removeEventListener('saudade-tour-active', onTourActive);
    });

    it('synchronizes scoped Reveal Protocol hooks and data-tour-reveal DOM attributes cleanly', () => {
        const Probe = ({scope}: {scope: string}) => {
            const revealed = useTourReveal(scope);
            return <div data-testid={`probe-${scope}`}>{revealed ? 'open' : 'closed'}</div>;
        };

        const domRevealEl = document.createElement('nav');
        domRevealEl.setAttribute('data-tour-reveal', 'dashboard-sidebar');
        document.body.appendChild(domRevealEl);

        render(
            <>
                <Probe scope="header" />
                <Probe scope="dashboard-sidebar" />
            </>,
        );

        expect(screen.getByTestId('probe-header').textContent).toBe('closed');
        expect(screen.getByTestId('probe-dashboard-sidebar').textContent).toBe('closed');

        act(() => {
            setTourActiveState(true);
            setTourRevealScopes(['dashboard-sidebar', 'waifu-tool']);
        });

        expect(screen.getByTestId('probe-header').textContent).toBe('closed');
        expect(screen.getByTestId('probe-dashboard-sidebar').textContent).toBe('open');
        expect(domRevealEl.getAttribute('data-tour-reveal-active')).toBe('true');
        expect(document.body.classList.contains('saudade-tour-reveal-waifu')).toBe(true);

        act(() => {
            setTourActiveState(false);
        });

        expect(screen.getByTestId('probe-dashboard-sidebar').textContent).toBe('closed');
        expect(domRevealEl.getAttribute('data-tour-reveal-active')).toBeNull();
        expect(document.body.dataset.tourReveal).toBeUndefined();
    });

    it('computes card placement with flip, clamp, arrow offset, and mobile fallback', () => {
        const vp = {w: 1280, h: 800};
        const size = {w: 344, h: 240};

        // Target near bottom edge prefers bottom -> flips to top
        const nearBottom = computeCardPosition({left: 500, top: 720, width: 120, height: 48}, vp, size, 'bottom');
        expect(nearBottom.mode).toBe('anchored');
        expect(nearBottom.actualSide).toBe('top');
        expect(nearBottom.top).toBeLessThan(720);
        expect(nearBottom.arrowOffset).toBeGreaterThanOrEqual(20);

        // Mobile viewport switches to mobile sheet mode
        const mobile = computeCardPosition({left: 40, top: 80, width: 100, height: 40}, {w: 390, h: 844}, size, 'bottom');
        expect(mobile.mode).toBe('mobile');
        expect(mobile.actualSide).toBe('center');
    });

    it('keeps site-tours.json as single source of truth and verifies every data-tour anchor exists in frontend/src', () => {
        const frontendRoot = path.resolve(__dirname, '../..');
        const jsonOnDisk = JSON.parse(
            readFileSync(path.join(frontendRoot, 'public/site-tours.json'), 'utf8'),
        );
        expect(FALLBACK_TOUR_MANIFEST).toEqual(jsonOnDisk);

        // Collect all source code in frontend/src
        const srcRoot = path.join(frontendRoot, 'src');
        const walk = (dir: string): string[] => {
            const out: string[] = [];
            for (const entry of readdirSync(dir, {withFileTypes: true})) {
                const full = path.join(dir, entry.name);
                if (entry.isDirectory()) out.push(...walk(full));
                else if (/\.(ts|tsx)$/.test(entry.name)) out.push(full);
            }
            return out;
        };
        const allSrc = walk(srcRoot).map(f => readFileSync(f, 'utf8')).join('\n');

        // Extract every `[data-tour='...']` selector declared across all tours & steps
        const declaredAnchors = new Set<string>();
        const anchorRe = /\[data-tour=['"]([^'"]+)['"]\]/g;
        for (const tour of FALLBACK_TOUR_MANIFEST.tours) {
            for (const step of tour.steps) {
                for (const sel of [step.target, step.fallbackTarget]) {
                    if (!sel) continue;
                    let match: RegExpExecArray | null;
                    while ((match = anchorRe.exec(sel)) !== null) {
                        declaredAnchors.add(match[1]);
                    }
                }
            }
        }

        expect(declaredAnchors.size).toBeGreaterThan(0);

        // Dynamic dashboard nav items use `dashboard-nav-${item.to}` backed by DASHBOARD_NAV_ITEMS
        const navItemsSrc = readFileSync(path.join(srcRoot, 'pages/Dashboard/navItems.ts'), 'utf8');
        for (const anchor of declaredAnchors) {
            if (anchor.startsWith('dashboard-nav-')) {
                const slug = anchor.slice('dashboard-nav-'.length);
                expect(
                    navItemsSrc.includes(`to: '${slug}'`) || navItemsSrc.includes(`to: "${slug}"`) || slug === 'home',
                    `Missing dashboard nav item for data-tour="${anchor}"`,
                ).toBe(true);
            } else {
                expect(
                    allSrc.includes(`"${anchor}"`) || allSrc.includes(`'${anchor}'`),
                    `Missing DOM anchor data-tour="${anchor}" in frontend/src`,
                ).toBe(true);
            }
        }
    });
});
