import {useEffect, useState} from 'react';

export const TOUR_ACTIVE_EVENT = 'saudade-tour-active';
export const TOUR_REVEAL_EVENT = 'saudade-tour-reveal';

export type TourRevealScope = 'header' | 'dashboard-sidebar' | 'waifu-tool' | (string & {});

export const DEFAULT_TOUR_REVEAL_SCOPES: readonly TourRevealScope[] = ['header', 'waifu-tool'];

let tourActive = false;
let activeScopes = new Set<string>();

function syncRevealDomAttributes(): void {
    if (typeof document === 'undefined') return;
    const scopeList = Array.from(activeScopes);
    if (scopeList.length > 0) {
        document.body.dataset.tourReveal = scopeList.join(' ');
    } else {
        delete document.body.dataset.tourReveal;
    }
    document.body.classList.toggle('saudade-tour-reveal-waifu', activeScopes.has('waifu-tool'));

    const revealNodes = document.querySelectorAll<HTMLElement>('[data-tour-reveal]');
    revealNodes.forEach(node => {
        const raw = node.getAttribute('data-tour-reveal') || '';
        const nodeScopes = raw.split(/\s+/).filter(Boolean);
        const matched = nodeScopes.some(s => activeScopes.has(s));
        if (matched) {
            node.setAttribute('data-tour-reveal-active', 'true');
        } else {
            node.removeAttribute('data-tour-reveal-active');
        }
    });
}

/**
 * Broadcast whether any guided tour is currently active.
 * Automatically clears scoped reveals when the tour closes.
 */
export function setTourActiveState(active: boolean): void {
    tourActive = active;
    if (typeof document !== 'undefined') {
        document.body.classList.toggle('saudade-tour-active', active);
    }
    if (!active) {
        activeScopes = new Set<string>();
        syncRevealDomAttributes();
        if (typeof window !== 'undefined') {
            window.dispatchEvent(new CustomEvent(TOUR_REVEAL_EVENT, {detail: {scopes: [] as string[]}}));
        }
    }
    if (typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent(TOUR_ACTIVE_EVENT, {detail: {active}}));
    }
}

/**
 * Activate a declarative set of reveal scopes for the current tour step.
 * Shell components (auto-hiding headers, collapsible sidebars, drawers, toolbars)
 * opt in via `useTourReveal(scope)` or `data-tour-reveal="<scope>"`.
 */
export function setTourRevealScopes(scopes: readonly string[]): void {
    const normalized = scopes.map(s => s.trim()).filter(Boolean);
    activeScopes = new Set(normalized);
    syncRevealDomAttributes();
    if (typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent(TOUR_REVEAL_EVENT, {detail: {scopes: normalized}}));
    }
}

export function isTourActive(): boolean {
    if (tourActive) return true;
    return typeof document !== 'undefined' && document.body.classList.contains('saudade-tour-active');
}

export function isTourRevealActive(scope: TourRevealScope): boolean {
    if (scope === '*' || scope === 'active') {
        return isTourActive();
    }
    if (activeScopes.has(scope)) return true;
    if (typeof document !== 'undefined') {
        const raw = document.body.dataset.tourReveal;
        if (raw) {
            return raw.split(/\s+/).includes(scope);
        }
    }
    return false;
}

/**
 * Unified Reveal Protocol hook for auto-hiding or collapsible shell components.
 * Returns `true` whenever an active tour step requests the given reveal scope.
 */
export function useTourReveal(scope: TourRevealScope): boolean {
    const [revealed, setRevealed] = useState<boolean>(() => isTourRevealActive(scope));

    useEffect(() => {
        const sync = () => setRevealed(isTourRevealActive(scope));
        sync();
        window.addEventListener(TOUR_REVEAL_EVENT, sync);
        window.addEventListener(TOUR_ACTIVE_EVENT, sync);
        return () => {
            window.removeEventListener(TOUR_REVEAL_EVENT, sync);
            window.removeEventListener(TOUR_ACTIVE_EVENT, sync);
        };
    }, [scope]);

    return revealed;
}
