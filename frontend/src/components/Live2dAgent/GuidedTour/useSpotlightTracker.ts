import {useEffect, useRef, useState} from 'react';
import type {TourStep} from './manifest';

export interface SpotlightRect {
    left: number;
    top: number;
    width: number;
    height: number;
}

export interface ViewportSize {
    w: number;
    h: number;
}

const PAD = 10;
const MIN_SPOTLIGHT_SIZE = 44;
const EPSILON = 0.5;
const LERP_FACTOR = 0.34;
const LERP_SNAP = 1.2;

export function isElementRendered(el: HTMLElement): boolean {
    if (!el.isConnected) return false;
    const r = el.getBoundingClientRect();
    if (r.width <= 2 || r.height <= 2) return false;
    let cur: HTMLElement | null = el;
    let depth = 0;
    while (cur && cur !== document.body && depth < 10) {
        const style = window.getComputedStyle(cur);
        if (
            style.display === 'none' ||
            style.visibility === 'hidden' ||
            Number(style.opacity || '1') <= 0.05
        ) {
            return false;
        }
        cur = cur.parentElement;
        depth += 1;
    }
    return true;
}

export function isRectInViewport(r: DOMRect, vw: number, vh: number): boolean {
    return r.right > 2 && r.left < vw - 2 && r.bottom > 2 && r.top < vh - 2;
}

function isFixedOrStickySubtree(el: HTMLElement): boolean {
    let cur: HTMLElement | null = el;
    let depth = 0;
    while (cur && cur !== document.body && depth < 10) {
        const pos = window.getComputedStyle(cur).position;
        if (pos === 'fixed' || pos === 'sticky') return true;
        cur = cur.parentElement;
        depth += 1;
    }
    return false;
}

export function queryTourTarget(step: TourStep): HTMLElement | null {
    const rawSelectors = [step.target, step.fallbackTarget]
        .filter((s): s is string => Boolean(s))
        .flatMap(s =>
            s
                .split(',')
                .map(part => part.trim())
                .filter(Boolean),
        );
    const vw = window.innerWidth || 1280;
    const vh = window.innerHeight || 800;
    let firstRendered: HTMLElement | null = null;
    for (const sel of rawSelectors) {
        try {
            const el = document.querySelector<HTMLElement>(sel);
            if (!el || !isElementRendered(el)) continue;
            if (isRectInViewport(el.getBoundingClientRect(), vw, vh)) {
                return el;
            }
            if (!firstRendered) firstRendered = el;
        } catch {
            /* Ignore invalid selector. */
        }
    }
    return firstRendered;
}

function computeSpotlightBox(r: DOMRect, vw: number, vh: number): SpotlightRect {
    const rawW = Math.max(MIN_SPOTLIGHT_SIZE, r.width + PAD * 2);
    const rawH = Math.max(MIN_SPOTLIGHT_SIZE, r.height + PAD * 2);
    const cx = r.left + r.width * 0.5;
    const cy = r.top + r.height * 0.5;
    return {
        left: Math.max(4, Math.min(vw - rawW - 4, cx - rawW * 0.5)),
        top: Math.max(4, Math.min(vh - rawH - 4, cy - rawH * 0.5)),
        width: Math.min(vw - 8, rawW),
        height: Math.min(vh - 8, rawH),
    };
}

function rectsClose(a: SpotlightRect | null, b: SpotlightRect | null, tol = EPSILON): boolean {
    if (a === b) return true;
    if (!a || !b) return false;
    return (
        Math.abs(a.left - b.left) <= tol &&
        Math.abs(a.top - b.top) <= tol &&
        Math.abs(a.width - b.width) <= tol &&
        Math.abs(a.height - b.height) <= tol
    );
}

function prefersReducedMotion(): boolean {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/**
 * Floating-UI / Driver.js style continuous reactive spotlight tracker.
 *
 * - Decouples "element is rendered in DOM" from "element is currently inside viewport",
 *   so off-screen elements are smoothly scrolled into view instead of dropped.
 * - Continuously tracks live geometry via ResizeObserver + MutationObserver + capture
 *   scroll/resize + rAF loop with 0.5px deadband, keeping SVG mask & border ring locked
 *   through CSS transitions, header slide-in, sidebar expand, modal zoom, and scrolling.
 * - Interpolates step-to-step transitions in lockstep for both SVG cutout and highlight ring,
 *   then snaps to 1:1 zero-lag tracking once settled.
 */
export function useSpotlightTracker(
    step: TourStep | undefined,
    stepKey: string,
    opts?: {suspendUntilMs?: number},
): {rect: SpotlightRect | null; viewport: ViewportSize} {
    const [rect, setRect] = useState<SpotlightRect | null>(null);
    const [viewport, setViewport] = useState<ViewportSize>(() => ({
        w: typeof window !== 'undefined' ? window.innerWidth : 1280,
        h: typeof window !== 'undefined' ? window.innerHeight : 800,
    }));

    const displayedRectRef = useRef<SpotlightRect | null>(null);
    const viewportRef = useRef<ViewportSize>(viewport);
    const lastStepKeyRef = useRef<string>(stepKey);

    useEffect(() => {
        if (!step) {
            displayedRectRef.current = null;
            setRect(null);
            return;
        }

        let cancelled = false;
        let rafId = 0;
        let targetEl: HTMLElement | null = null;
        let scrolledEl: HTMLElement | null = null;
        let resizeObserver: ResizeObserver | null = null;
        let observedEl: HTMLElement | null = null;

        const reducedMotion = prefersReducedMotion();
        const stepChanged = lastStepKeyRef.current !== stepKey;
        lastStepKeyRef.current = stepKey;
        let easeStepTransition = stepChanged && !reducedMotion && displayedRectRef.current !== null;

        const suspendUntil = opts?.suspendUntilMs ? performance.now() + opts.suspendUntilMs : 0;
        if (suspendUntil > 0) {
            displayedRectRef.current = null;
            easeStepTransition = false;
            setRect(null);
        }

        const observeTargetSize = (el: HTMLElement | null) => {
            if (typeof ResizeObserver === 'undefined') return;
            if (observedEl === el) return;
            resizeObserver?.disconnect();
            observedEl = el;
            if (!el) return;
            resizeObserver = new ResizeObserver(() => {
                /* Geometry is sampled on the next rAF tick automatically. */
            });
            resizeObserver.observe(el);
            resizeObserver.observe(document.documentElement);
        };

        const syncOnce = () => {
            if (cancelled) return;
            const vw = window.innerWidth || 1280;
            const vh = window.innerHeight || 800;
            if (viewportRef.current.w !== vw || viewportRef.current.h !== vh) {
                const nextVp = {w: vw, h: vh};
                viewportRef.current = nextVp;
                setViewport(nextVp);
            }

            if (suspendUntil > 0 && performance.now() < suspendUntil) {
                return;
            }

            // Re-acquire target whenever missing, disconnected, or hidden
            if (!targetEl || !isElementRendered(targetEl)) {
                const found = queryTourTarget(step);
                if (found !== targetEl) {
                    targetEl = found;
                    observeTargetSize(found);
                }
            }

            if (!targetEl) {
                if (displayedRectRef.current !== null) {
                    displayedRectRef.current = null;
                    setRect(null);
                }
                return;
            }

            const rawRect = targetEl.getBoundingClientRect();

            // Bring non-fixed off-screen targets smoothly into view once per target instance
            const isFixed = isFixedOrStickySubtree(targetEl);
            const needsScroll =
                !isFixed &&
                scrolledEl !== targetEl &&
                (rawRect.top < 76 || rawRect.bottom > vh - 28 || rawRect.left < 8 || rawRect.right > vw - 8);
            if (needsScroll && typeof targetEl.scrollIntoView === 'function') {
                scrolledEl = targetEl;
                try {
                    targetEl.scrollIntoView({
                        behavior: reducedMotion ? 'auto' : 'smooth',
                        block: 'center',
                        inline: 'nearest',
                    });
                } catch {
                    targetEl.scrollIntoView();
                }
            }

            // Do not render a phantom ring while element is still off-screen (e.g. header sliding down or page scrolling)
            if (!isRectInViewport(rawRect, vw, vh)) {
                if (displayedRectRef.current !== null) {
                    displayedRectRef.current = null;
                    setRect(null);
                }
                return;
            }

            const desired = computeSpotlightBox(rawRect, vw, vh);
            let next: SpotlightRect = desired;

            if (easeStepTransition && displayedRectRef.current) {
                const prev = displayedRectRef.current;
                if (rectsClose(prev, desired, LERP_SNAP)) {
                    easeStepTransition = false;
                    next = desired;
                } else {
                    next = {
                        left: prev.left + (desired.left - prev.left) * LERP_FACTOR,
                        top: prev.top + (desired.top - prev.top) * LERP_FACTOR,
                        width: prev.width + (desired.width - prev.width) * LERP_FACTOR,
                        height: prev.height + (desired.height - prev.height) * LERP_FACTOR,
                    };
                }
            }

            if (!rectsClose(displayedRectRef.current, next)) {
                displayedRectRef.current = next;
                setRect(next);
            }
        };

        const tick = () => {
            if (cancelled) return;
            syncOnce();
            rafId = requestAnimationFrame(tick);
        };

        const mutationObserver = new MutationObserver(() => {
            if (cancelled) return;
            if (!targetEl || !isElementRendered(targetEl)) {
                const found = queryTourTarget(step);
                if (found !== targetEl) {
                    targetEl = found;
                    observeTargetSize(found);
                }
            }
        });
        mutationObserver.observe(document.body, {
            childList: true,
            subtree: true,
            attributes: true,
            attributeFilter: ['class', 'style', 'data-tour', 'hidden', 'aria-hidden'],
        });

        const onViewportChange = () => syncOnce();
        window.addEventListener('resize', onViewportChange, {passive: true});
        window.addEventListener('scroll', onViewportChange, true);
        window.visualViewport?.addEventListener('resize', onViewportChange, {passive: true});

        // Initial immediate sample + start 60fps continuous sync
        syncOnce();
        rafId = requestAnimationFrame(tick);

        return () => {
            cancelled = true;
            cancelAnimationFrame(rafId);
            resizeObserver?.disconnect();
            mutationObserver.disconnect();
            window.removeEventListener('resize', onViewportChange);
            window.removeEventListener('scroll', onViewportChange, true);
            window.visualViewport?.removeEventListener('resize', onViewportChange);
        };
    }, [step, stepKey, opts?.suspendUntilMs]);

    return {rect, viewport};
}
