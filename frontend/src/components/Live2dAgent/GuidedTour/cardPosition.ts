import type {TourPlacement} from './manifest';
import type {SpotlightRect, ViewportSize} from './useSpotlightTracker';

export const CARD_WIDTH_DESKTOP = 344;
export const CARD_DEFAULT_HEIGHT = 236;

export type ResolvedCardSide = 'top' | 'bottom' | 'left' | 'right' | 'center';

export interface CardPositionResult {
    mode: 'anchored' | 'center' | 'mobile';
    left: number;
    top: number;
    actualSide: ResolvedCardSide;
    arrowOffset?: number;
}

export interface CardSize {
    w: number;
    h: number;
}

/**
 * Pure floating card positioning strategy (zero-dependency 4-side flip + viewport clamp).
 *
 * Kept intentionally isolated from `TourOverlay` and `site-tours.json` so that if future
 * multi-bubble tooltips or nested scroll-container clipping require `@floating-ui/dom`,
 * only this module's implementation needs to be swapped.
 */
export function computeCardPosition(
    rect: SpotlightRect | null,
    viewport: ViewportSize,
    cardSize: CardSize,
    preferred?: TourPlacement,
): CardPositionResult {
    const {w: vw, h: vh} = viewport;
    const isMobile = vw <= 640;
    if (isMobile || !rect || preferred === 'center') {
        return {
            mode: isMobile ? 'mobile' : 'center',
            left: 0,
            top: 0,
            actualSide: 'center',
        };
    }

    const cardW = Math.min(cardSize.w || CARD_WIDTH_DESKTOP, vw - 32);
    const cardH = Math.min(cardSize.h || CARD_DEFAULT_HEIGHT, vh - 32);
    const gap = 16;
    const order: Array<'bottom' | 'top' | 'left' | 'right'> =
        preferred === 'left'
            ? ['left', 'top', 'bottom', 'right']
            : preferred === 'right'
              ? ['right', 'bottom', 'top', 'left']
              : preferred === 'top'
                ? ['top', 'bottom', 'left', 'right']
                : ['bottom', 'top', 'left', 'right'];

    const targetCx = rect.left + rect.width * 0.5;
    const targetCy = rect.top + rect.height * 0.5;

    for (const side of order) {
        if (side === 'bottom' && rect.top + rect.height + gap + cardH <= vh - 12) {
            const left = Math.max(16, Math.min(vw - cardW - 16, targetCx - cardW * 0.5));
            return {
                mode: 'anchored',
                left,
                top: rect.top + rect.height + gap,
                actualSide: 'bottom',
                arrowOffset: Math.max(20, Math.min(cardW - 20, targetCx - left)),
            };
        }
        if (side === 'top' && rect.top - gap - cardH >= 12) {
            const left = Math.max(16, Math.min(vw - cardW - 16, targetCx - cardW * 0.5));
            return {
                mode: 'anchored',
                left,
                top: Math.max(16, rect.top - gap - cardH),
                actualSide: 'top',
                arrowOffset: Math.max(20, Math.min(cardW - 20, targetCx - left)),
            };
        }
        if (side === 'left' && rect.left - gap - cardW >= 12) {
            const top = Math.max(16, Math.min(vh - cardH - 16, targetCy - cardH * 0.5));
            return {
                mode: 'anchored',
                left: rect.left - gap - cardW,
                top,
                actualSide: 'left',
                arrowOffset: Math.max(20, Math.min(cardH - 20, targetCy - top)),
            };
        }
        if (side === 'right' && rect.left + rect.width + gap + cardW <= vw - 12) {
            const top = Math.max(16, Math.min(vh - cardH - 16, targetCy - cardH * 0.5));
            return {
                mode: 'anchored',
                left: rect.left + rect.width + gap,
                top,
                actualSide: 'right',
                arrowOffset: Math.max(20, Math.min(cardH - 20, targetCy - top)),
            };
        }
    }

    return {mode: 'center', left: 0, top: 0, actualSide: 'center'};
}
