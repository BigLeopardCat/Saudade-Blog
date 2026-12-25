import {useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState} from 'react';
import {readLocale, useLocale} from '../../../i18n';
import {
    type TourAudience,
    type TourManifest,
    type TourScript,
    type TourStep,
    filterSwitcherToursForAudience,
    markTourCompleted,
    resolveTourById,
    saveActiveTourSession,
} from './manifest';
import {type SpotlightRect, queryTourTarget, useSpotlightTracker} from './useSpotlightTracker';
import './TourOverlay.css';

interface TourOverlayProps {
    manifest: TourManifest;
    audience: TourAudience;
    initialTourId?: string;
    initialStepIdx?: number;
    onClose: () => void;
}

const CARD_WIDTH_DESKTOP = 344;
const CARD_DEFAULT_HEIGHT = 236;

function isDarkTheme(): boolean {
    if (typeof document === 'undefined') return false;
    return (
        document.documentElement.classList.contains('frontDark') ||
        document.body.classList.contains('frontDark') ||
        document.body.classList.contains('washiDark') ||
        Boolean((window as Window & {__darkMode?: boolean}).__darkMode)
    );
}

function shouldNavigateForStep(step: TourStep): boolean {
    if (!step.route) return false;
    const current = window.location.pathname || '/';
    if (current === step.route) return false;
    if (step.route.startsWith('/dashboard')) {
        return !current.startsWith('/dashboard');
    }
    if (step.route !== '/') {
        return current !== step.route;
    }
    // Step targets a public layout element ('/'):
    // Stay in place whenever the target element is already rendered on the current page.
    if (step.beforeEnterEvent) {
        return current.startsWith('/dashboard') || current.startsWith('/login');
    }
    if (queryTourTarget(step)) {
        return false;
    }
    return true;
}

function navigateSpa(route: string): void {
    const current = window.location.pathname || '/';
    if (current === route) return;
    const spa = (window as Window & {__spaNavigate?: (url: string) => boolean}).__spaNavigate;
    if (typeof spa === 'function' && spa(route)) {
        return;
    }
    window.history.pushState({}, '', route);
    window.dispatchEvent(new PopStateEvent('popstate'));
}

function computeCardPosition(
    rect: SpotlightRect | null,
    vw: number,
    vh: number,
    cardSize: {w: number; h: number},
    preferred?: TourStep['placement'],
) {
    const isMobile = vw <= 640;
    if (isMobile || !rect || preferred === 'center') {
        return {mode: isMobile ? ('mobile' as const) : ('center' as const), left: 0, top: 0};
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

    for (const side of order) {
        if (side === 'bottom' && rect.top + rect.height + gap + cardH <= vh - 12) {
            const left = Math.max(16, Math.min(vw - cardW - 16, rect.left + rect.width * 0.5 - cardW * 0.5));
            return {mode: 'anchored' as const, left, top: rect.top + rect.height + gap};
        }
        if (side === 'top' && rect.top - gap - cardH >= 12) {
            const left = Math.max(16, Math.min(vw - cardW - 16, rect.left + rect.width * 0.5 - cardW * 0.5));
            return {mode: 'anchored' as const, left, top: Math.max(16, rect.top - gap - cardH)};
        }
        if (side === 'left' && rect.left - gap - cardW >= 12) {
            const top = Math.max(16, Math.min(vh - cardH - 16, rect.top + rect.height * 0.5 - cardH * 0.5));
            return {mode: 'anchored' as const, left: rect.left - gap - cardW, top};
        }
        if (side === 'right' && rect.left + rect.width + gap + cardW <= vw - 12) {
            const top = Math.max(16, Math.min(vh - cardH - 16, rect.top + rect.height * 0.5 - cardH * 0.5));
            return {mode: 'anchored' as const, left: rect.left + rect.width + gap, top};
        }
    }

    return {mode: 'center' as const, left: 0, top: 0};
}

export default function TourOverlay({
    manifest,
    audience,
    initialTourId,
    initialStepIdx = 0,
    onClose,
}: TourOverlayProps) {
    useLocale();
    const isEn = readLocale() === 'en';
    const maskId = useId();
    const eligibleTours = useMemo(() => filterSwitcherToursForAudience(manifest, audience), [manifest, audience]);

    const [activeTour, setActiveTour] = useState<TourScript>(() =>
        resolveTourById(manifest, initialTourId, audience),
    );
    const [stepIdx, setStepIdx] = useState(() => Math.max(0, Math.min(initialStepIdx, activeTour.steps.length - 1)));
    const [dark, setDark] = useState(isDarkTheme);
    const cardRef = useRef<HTMLDivElement | null>(null);
    const [cardSize, setCardSize] = useState({w: CARD_WIDTH_DESKTOP, h: CARD_DEFAULT_HEIGHT});

    const step = activeTour.steps[stepIdx] ?? activeTour.steps[0];
    const totalSteps = activeTour.steps.length;
    const isLast = stepIdx >= totalSteps - 1;
    const stepKey = `${activeTour.id}:${step?.id ?? stepIdx}`;

    useEffect(() => {
        const updateDark = () => setDark(isDarkTheme());
        window.addEventListener('darkmode-change', updateDark);
        return () => window.removeEventListener('darkmode-change', updateDark);
    }, []);

    // Unified reveal contract: keep auto-hiding header and #waifu-tool revealed while tour is active.
    useEffect(() => {
        document.body.classList.add('saudade-tour-active', 'saudade-tour-reveal-waifu');
        window.dispatchEvent(new CustomEvent('saudade-tour-active', {detail: {active: true}}));
        return () => {
            document.body.classList.remove('saudade-tour-active', 'saudade-tour-reveal-waifu');
            window.dispatchEvent(new CustomEvent('saudade-tour-active', {detail: {active: false}}));
            window.dispatchEvent(new CustomEvent('saudade-tour-sidebar', {detail: {expand: false}}));
        };
    }, []);

    // Handle per-step route navigation, sidebar reveal, and beforeEnter/afterLeave hooks
    useEffect(() => {
        if (!step) return;
        const needsExpandedSidebar = Boolean(step.target?.includes('dashboard-'));
        window.dispatchEvent(new CustomEvent('saudade-tour-sidebar', {detail: {expand: needsExpandedSidebar}}));

        if (shouldNavigateForStep(step) && step.route) {
            saveActiveTourSession(activeTour.id, stepIdx);
            navigateSpa(step.route);
        } else if (step.beforeEnterEvent) {
            window.dispatchEvent(
                new CustomEvent(step.beforeEnterEvent, step.beforeEnterDetail ? {detail: step.beforeEnterDetail} : undefined),
            );
        }

        return () => {
            if (step.afterLeaveEvent) {
                window.dispatchEvent(new CustomEvent(step.afterLeaveEvent));
            }
        };
    }, [activeTour.id, step, stepIdx]);

    // Continuous reactive spotlight tracking (60fps rAF + ResizeObserver + MutationObserver)
    const {rect, viewport} = useSpotlightTracker(step, stepKey, {
        suspendUntilMs: step?.beforeEnterEvent ? 140 : 0,
    });

    // Measure actual card height so placement never clips or overlaps the spotlight target
    useLayoutEffect(() => {
        const el = cardRef.current;
        if (!el) return;
        const r = el.getBoundingClientRect();
        if (r.width > 10 && r.height > 10) {
            setCardSize(prev =>
                Math.abs(prev.w - r.width) < 1 && Math.abs(prev.h - r.height) < 1
                    ? prev
                    : {w: r.width, h: r.height},
            );
        }
    }, [stepKey, isEn, eligibleTours.length]);

    const handleSelectTour = useCallback((tour: TourScript) => {
        setActiveTour(tour);
        setStepIdx(0);
    }, []);

    const finishTour = useCallback(() => {
        markTourCompleted(activeTour.id, manifest.whatsNew?.version);
        onClose();
    }, [activeTour.id, manifest.whatsNew?.version, onClose]);

    const handleNext = useCallback(() => {
        if (isLast) {
            finishTour();
            return;
        }
        setStepIdx(i => Math.min(totalSteps - 1, i + 1));
    }, [finishTour, isLast, totalSteps]);

    const handlePrev = useCallback(() => {
        setStepIdx(i => Math.max(0, i - 1));
    }, []);

    useEffect(() => {
        const onKey = (ev: KeyboardEvent) => {
            if (ev.key === 'Escape') {
                ev.preventDefault();
                finishTour();
            } else if (ev.key === 'ArrowRight' || ev.key === 'Enter') {
                ev.preventDefault();
                handleNext();
            } else if (ev.key === 'ArrowLeft') {
                ev.preventDefault();
                handlePrev();
            }
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, [finishTour, handleNext, handlePrev]);

    if (!step) return null;

    const cardPos = computeCardPosition(rect, viewport.w, viewport.h, cardSize, step.placement);
    const title = isEn && step.enTitle ? step.enTitle : step.title;
    const body = isEn && step.enBody ? step.enBody : step.body;
    const actionLabel = isEn && step.enActionLabel ? step.enActionLabel : step.actionLabel;

    return (
        <div
            className={`saudade-tour-root${dark ? ' is-dark' : ''}`}
            role="dialog"
            aria-modal="true"
            aria-label={isEn ? 'Lingyue Interactive Guide' : '泠月喵交互式导览'}
        >
            {/* Dimmed backdrop with synchronized SVG rounded spotlight cutout */}
            <svg className="saudade-tour-backdrop" width={viewport.w} height={viewport.h} aria-hidden="true">
                <defs>
                    <mask id={maskId}>
                        <rect x="0" y="0" width="100%" height="100%" fill="white" />
                        {rect && (
                            <rect
                                x={rect.left}
                                y={rect.top}
                                width={rect.width}
                                height={rect.height}
                                rx="14"
                                ry="14"
                                fill="black"
                            />
                        )}
                    </mask>
                </defs>
                <rect
                    x="0"
                    y="0"
                    width="100%"
                    height="100%"
                    fill={dark ? 'rgba(10, 8, 18, 0.72)' : 'rgba(26, 18, 34, 0.62)'}
                    mask={`url(#${maskId})`}
                    onClick={finishTour}
                />
            </svg>

            {/* Glowing animated highlight ring locked 1:1 with the SVG cutout */}
            {rect && (
                <div
                    className="saudade-tour-ring"
                    style={{
                        left: `${rect.left}px`,
                        top: `${rect.top}px`,
                        width: `${rect.width}px`,
                        height: `${rect.height}px`,
                    }}
                    aria-hidden="true"
                />
            )}

            {/* Lingyue Mascot Guide Card */}
            <div
                ref={cardRef}
                className={`saudade-tour-card is-${cardPos.mode}`}
                style={
                    cardPos.mode === 'anchored'
                        ? {left: `${cardPos.left}px`, top: `${cardPos.top}px`}
                        : undefined
                }
            >
                {activeTour.kind !== 'task' && eligibleTours.length > 1 && (
                    <div className="saudade-tour-switcher" role="tablist" aria-label={isEn ? 'Tour topics' : '切换导览主题'}>
                        {eligibleTours.map(item => (
                            <button
                                key={item.id}
                                type="button"
                                role="tab"
                                aria-selected={item.id === activeTour.id}
                                className={`saudade-tour-tab${item.id === activeTour.id ? ' is-active' : ''}`}
                                onClick={() => handleSelectTour(item)}
                            >
                                {isEn && item.enBadge ? item.enBadge : item.badge}
                            </button>
                        ))}
                    </div>
                )}

                <div className="saudade-tour-head">
                    <div className="saudade-tour-avatar-wrap">
                        <img
                            className="saudade-tour-avatar"
                            src="/mascot-fishing/idle.webp"
                            alt="泠月喵"
                            draggable={false}
                        />
                    </div>
                    <div className="saudade-tour-title-col">
                        <span className="saudade-tour-step-tag">
                            {isEn ? activeTour.enTitle || activeTour.title : activeTour.title} · {stepIdx + 1}/{totalSteps}
                        </span>
                        <h3 className="saudade-tour-title">{title}</h3>
                    </div>
                    <button
                        type="button"
                        className="saudade-tour-close"
                        aria-label={isEn ? 'Close tour' : '退出导览'}
                        onClick={finishTour}
                    >
                        ×
                    </button>
                </div>

                <p className="saudade-tour-body">{body}</p>

                {step.actionEvent && actionLabel && (
                    <div className="saudade-tour-cta-row">
                        <button
                            type="button"
                            className="saudade-tour-cta-btn"
                            onClick={() => {
                                const evName = step.actionEvent!;
                                finishTour();
                                window.dispatchEvent(new CustomEvent(evName));
                            }}
                        >
                            {actionLabel}
                        </button>
                    </div>
                )}

                <div className="saudade-tour-foot">
                    <div className="saudade-tour-dots" aria-hidden="true">
                        {activeTour.steps.map((s, idx) => (
                            <span
                                key={s.id}
                                className={`saudade-tour-dot${idx === stepIdx ? ' is-current' : idx < stepIdx ? ' is-done' : ''}`}
                            />
                        ))}
                    </div>
                    <div className="saudade-tour-actions">
                        {stepIdx > 0 ? (
                            <button type="button" className="saudade-tour-btn" onClick={handlePrev}>
                                {isEn ? 'Back' : '上一步'}
                            </button>
                        ) : (
                            <button type="button" className="saudade-tour-btn is-ghost" onClick={finishTour}>
                                {isEn ? 'Skip' : '跳过'}
                            </button>
                        )}
                        <button type="button" className="saudade-tour-btn is-primary" onClick={handleNext}>
                            {isLast ? (isEn ? 'Done!' : '完成导览') : isEn ? 'Next' : '下一步'}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    );
}
