import {useCallback, useEffect, useId, useMemo, useRef, useState} from 'react';
import {readLocale, useLocale} from '../../../i18n';
import {
    type TourAudience,
    type TourManifest,
    type TourScript,
    type TourStep,
    filterToursForAudience,
    markTourCompleted,
    resolveTourById,
} from './manifest';
import './TourOverlay.css';

interface SpotlightRect {
    left: number;
    top: number;
    width: number;
    height: number;
}

interface TourOverlayProps {
    manifest: TourManifest;
    audience: TourAudience;
    initialTourId?: string;
    onClose: () => void;
}

const PAD = 8;
const CARD_WIDTH_DESKTOP = 344;
const CARD_EST_HEIGHT = 236;

function isDarkTheme(): boolean {
    if (typeof document === 'undefined') return false;
    return (
        document.documentElement.classList.contains('frontDark') ||
        document.body.classList.contains('frontDark') ||
        document.body.classList.contains('washiDark') ||
        Boolean((window as Window & {__darkMode?: boolean}).__darkMode)
    );
}

function queryVisibleTarget(step: TourStep): HTMLElement | null {
    const selectors = [step.target, step.fallbackTarget].filter((s): s is string => Boolean(s));
    for (const sel of selectors) {
        try {
            const el = document.querySelector<HTMLElement>(sel);
            if (!el) continue;
            const r = el.getBoundingClientRect();
            const style = window.getComputedStyle(el);
            if (r.width > 2 && r.height > 2 && style.visibility !== 'hidden' && style.display !== 'none' && Number(style.opacity || '1') > 0.05) {
                return el;
            }
        } catch {
            /* Ignore invalid selector. */
        }
    }
    return null;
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

function computeCardPosition(rect: SpotlightRect | null, vw: number, vh: number, preferred?: TourStep['placement']) {
    const isMobile = vw <= 640;
    if (isMobile || !rect || preferred === 'center') {
        return {mode: isMobile ? ('mobile' as const) : ('center' as const), left: 0, top: 0};
    }

    const cardW = Math.min(CARD_WIDTH_DESKTOP, vw - 32);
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
        if (side === 'bottom' && rect.top + rect.height + gap + CARD_EST_HEIGHT <= vh - 12) {
            const left = Math.max(16, Math.min(vw - cardW - 16, rect.left + rect.width * 0.5 - cardW * 0.5));
            return {mode: 'anchored' as const, left, top: rect.top + rect.height + gap};
        }
        if (side === 'top' && rect.top - gap - CARD_EST_HEIGHT >= 12) {
            const left = Math.max(16, Math.min(vw - cardW - 16, rect.left + rect.width * 0.5 - cardW * 0.5));
            return {mode: 'anchored' as const, left, top: Math.max(16, rect.top - gap - CARD_EST_HEIGHT)};
        }
        if (side === 'left' && rect.left - gap - cardW >= 12) {
            const top = Math.max(16, Math.min(vh - CARD_EST_HEIGHT - 16, rect.top + rect.height * 0.5 - CARD_EST_HEIGHT * 0.5));
            return {mode: 'anchored' as const, left: rect.left - gap - cardW, top};
        }
        if (side === 'right' && rect.left + rect.width + gap + cardW <= vw - 12) {
            const top = Math.max(16, Math.min(vh - CARD_EST_HEIGHT - 16, rect.top + rect.height * 0.5 - CARD_EST_HEIGHT * 0.5));
            return {mode: 'anchored' as const, left: rect.left + rect.width + gap, top};
        }
    }

    return {mode: 'center' as const, left: 0, top: 0};
}

export default function TourOverlay({manifest, audience, initialTourId, onClose}: TourOverlayProps) {
    useLocale();
    const isEn = readLocale() === 'en';
    const maskId = useId();
    const eligibleTours = useMemo(() => filterToursForAudience(manifest, audience), [manifest, audience]);

    const [activeTour, setActiveTour] = useState<TourScript>(() =>
        resolveTourById(manifest, initialTourId, audience),
    );
    const [stepIdx, setStepIdx] = useState(0);
    const [dark, setDark] = useState(isDarkTheme);
    const [rect, setRect] = useState<SpotlightRect | null>(null);
    const [viewport, setViewport] = useState(() => ({
        w: typeof window !== 'undefined' ? window.innerWidth : 1280,
        h: typeof window !== 'undefined' ? window.innerHeight : 800,
    }));
    const targetElRef = useRef<HTMLElement | null>(null);

    const step = activeTour.steps[stepIdx] ?? activeTour.steps[0];
    const totalSteps = activeTour.steps.length;
    const isLast = stepIdx >= totalSteps - 1;

    useEffect(() => {
        const updateDark = () => setDark(isDarkTheme());
        window.addEventListener('darkmode-change', updateDark);
        return () => window.removeEventListener('darkmode-change', updateDark);
    }, []);

    // Switch tour cleanly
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

    // Keyboard shortcuts: Esc exits, arrows navigate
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

    // Locate target element (auto-navigating cross-route if needed) and keep spotlight locked on resize/scroll
    useEffect(() => {
        if (!step) return;
        let cancelled = false;
        let rafId = 0;

        if (step.route && window.location.pathname !== step.route) {
            navigateSpa(step.route);
        }

        const measure = () => {
            if (cancelled) return;
            const el = targetElRef.current;
            setViewport({w: window.innerWidth, h: window.innerHeight});
            if (!el || !document.body.contains(el)) {
                setRect(null);
                return;
            }
            const r = el.getBoundingClientRect();
            if (r.width <= 2 || r.height <= 2) {
                setRect(null);
                return;
            }
            setRect({
                left: Math.max(4, r.left - PAD),
                top: Math.max(4, r.top - PAD),
                width: Math.min(window.innerWidth - 8, r.width + PAD * 2),
                height: Math.min(window.innerHeight - 8, r.height + PAD * 2),
            });
        };

        const bindTarget = (el: HTMLElement) => {
            targetElRef.current = el;
            const r = el.getBoundingClientRect();
            const outOfView = r.top < 24 || r.bottom > window.innerHeight - 24;
            if (outOfView && typeof el.scrollIntoView === 'function') {
                el.scrollIntoView({behavior: 'smooth', block: 'center', inline: 'nearest'});
                window.setTimeout(() => {
                    if (!cancelled) measure();
                }, 360);
            }
            measure();
        };

        targetElRef.current = null;
        const foundNow = queryVisibleTarget(step);
        let observer: MutationObserver | null = null;
        let stopWaitTimer: number | undefined;

        if (foundNow) {
            bindTarget(foundNow);
        } else {
            setRect(null);
            observer = new MutationObserver(() => {
                const candidate = queryVisibleTarget(step);
                if (candidate) {
                    observer?.disconnect();
                    bindTarget(candidate);
                }
            });
            observer.observe(document.body, {childList: true, subtree: true, attributes: true});
            stopWaitTimer = window.setTimeout(() => {
                observer?.disconnect();
                const late = queryVisibleTarget(step);
                if (late) bindTarget(late);
            }, 2200);
        }

        const onMove = () => {
            cancelAnimationFrame(rafId);
            rafId = requestAnimationFrame(measure);
        };
        window.addEventListener('resize', onMove);
        window.addEventListener('scroll', onMove, true);

        return () => {
            cancelled = true;
            observer?.disconnect();
            if (stopWaitTimer !== undefined) window.clearTimeout(stopWaitTimer);
            cancelAnimationFrame(rafId);
            window.removeEventListener('resize', onMove);
            window.removeEventListener('scroll', onMove, true);
        };
    }, [step]);

    if (!step) return null;

    const cardPos = computeCardPosition(rect, viewport.w, viewport.h, step.placement);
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
            {/* Dimmed backdrop with smooth SVG rounded spotlight cutout */}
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

            {/* Glowing animated highlight ring around the spotlighted UI area */}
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
                className={`saudade-tour-card is-${cardPos.mode}`}
                style={
                    cardPos.mode === 'anchored'
                        ? {left: `${cardPos.left}px`, top: `${cardPos.top}px`}
                        : undefined
                }
            >
                {eligibleTours.length > 1 && (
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
