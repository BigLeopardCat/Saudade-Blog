import {Suspense, lazy, useCallback, useEffect, useState} from 'react';
import {createPortal} from 'react-dom';
import {readLocale, t, useLocale} from '../../../i18n';
import {
    FALLBACK_TOUR_MANIFEST,
    type TourManifest,
    consumeActiveTourSession,
    getCurrentTourAudience,
    loadTourManifest,
    markTourVersionSeen,
    readSeenTourStorage,
} from './manifest';

const TourOverlay = lazy(() => import('./TourOverlay'));

function isDarkNow(): boolean {
    if (typeof document === 'undefined') return false;
    return (
        document.documentElement.dataset.sceneDark === 'true' ||
        document.documentElement.classList.contains('frontDark') ||
        document.body.classList.contains('frontDark') ||
        document.body.classList.contains('washiDark') ||
        Boolean(document.querySelector('.frontDark')) ||
        Boolean((window as Window & {__darkMode?: boolean}).__darkMode)
    );
}

export default function GuidedTour() {
    useLocale();
    const isEn = readLocale() === 'en';
    const [toolBar, setToolBar] = useState<HTMLElement | null>(null);
    const [manifest, setManifest] = useState<TourManifest>(FALLBACK_TOUR_MANIFEST);
    const [resumedSession] = useState(() => consumeActiveTourSession());
    const [active, setActive] = useState(() => Boolean(resumedSession));
    const [requestedTourId, setRequestedTourId] = useState<string | undefined>(() => resumedSession?.tourId);
    const [requestedStepIdx, setRequestedStepIdx] = useState<number>(() => resumedSession?.stepIdx ?? 0);
    const [nudgeVisible, setNudgeVisible] = useState(false);
    const [dark, setDark] = useState(isDarkNow);

    // Mount guide compass button cleanly in Live2D toolbar
    useEffect(() => {
        let fallbackTimer: number | undefined;
        const findToolBar = () => {
            const el = document.querySelector<HTMLElement>('#waifu-tool');
            if (!el) return;
            if (el.querySelector('#waifu-tool-hitokoto') && (el.querySelector('#waifu-tool-quit') || el.childElementCount >= 4)) {
                setToolBar(el);
                observer.disconnect();
                if (fallbackTimer !== undefined) window.clearTimeout(fallbackTimer);
                return;
            }
            if (fallbackTimer === undefined) {
                fallbackTimer = window.setTimeout(() => {
                    const current = document.querySelector<HTMLElement>('#waifu-tool');
                    if (current) {
                        setToolBar(current);
                        observer.disconnect();
                    }
                }, 850);
            }
        };
        const observer = new MutationObserver(findToolBar);
        observer.observe(document.body, {childList: true, subtree: true});
        findToolBar();
        return () => {
            observer.disconnect();
            if (fallbackTimer !== undefined) window.clearTimeout(fallbackTimer);
        };
    }, []);

    useEffect(() => {
        const onDark = () => setDark(isDarkNow());
        window.addEventListener('darkmode-change', onDark);
        return () => window.removeEventListener('darkmode-change', onDark);
    }, []);

    // Load runtime manifest + decide whether to show unobtrusive first-visit / what's-new pill
    useEffect(() => {
        let cancelled = false;
        let nudgeTimer: number | undefined;

        void loadTourManifest().then(loaded => {
            if (cancelled) return;
            setManifest(loaded);

            const path = window.location.pathname || '/';
            if (path.startsWith('/login')) return;

            const audience = getCurrentTourAudience();
            const whatsNew = loaded.whatsNew;
            const seen = readSeenTourStorage();
            const hasUnseenUpdate = Boolean(
                whatsNew &&
                    whatsNew.audience.includes(audience) &&
                    !seen.seenVersions.includes(whatsNew.version),
            );
            const isFirstVisit = !seen.dismissedWelcome && seen.completedTours.length === 0;

            if (hasUnseenUpdate || isFirstVisit) {
                nudgeTimer = window.setTimeout(() => {
                    if (!cancelled && !document.body.classList.contains('saudade-fishing-active')) {
                        setNudgeVisible(true);
                    }
                }, 2200);
            }
        });

        return () => {
            cancelled = true;
            if (nudgeTimer !== undefined) window.clearTimeout(nudgeTimer);
        };
    }, []);

    const openTour = useCallback((tourId?: string, stepIdx = 0) => {
        setNudgeVisible(false);
        setRequestedTourId(tourId);
        setRequestedStepIdx(stepIdx);
        setActive(true);
        void loadTourManifest().then(loaded => setManifest(loaded));
    }, []);

    // Listen for Agent client_action / Help page / external tour launches
    useEffect(() => {
        const onStart = (ev: Event) => {
            const detail = (ev as CustomEvent<{tourId?: string}>).detail;
            openTour(detail?.tourId);
        };
        window.addEventListener('saudade-tour-start', onStart);
        return () => window.removeEventListener('saudade-tour-start', onStart);
    }, [openTour]);

    const dismissNudge = useCallback(() => {
        setNudgeVisible(false);
        markTourVersionSeen(manifest.whatsNew?.version ?? manifest.manifestVersion);
    }, [manifest]);

    const label = t('泠月喵互动导览');
    const audience = getCurrentTourAudience();
    const seen = readSeenTourStorage();
    const isReturningWithNew = seen.dismissedWelcome && Boolean(manifest.whatsNew);
    const whatsNew = manifest.whatsNew;

    return (
        <>
            {toolBar &&
                createPortal(
                    <button
                        type="button"
                        id="waifu-tool-tour"
                        title={label}
                        aria-label={label}
                        aria-pressed={active}
                        onClick={ev => {
                            ev.stopPropagation();
                            if (active) setActive(false);
                            else openTour('auto');
                        }}
                    >
                        <svg
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            strokeWidth="1.65"
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            aria-hidden="true"
                            focusable="false"
                        >
                            <circle cx="12" cy="12" r="9" />
                            <polygon points="15.8 8.2 13.7 13.7 8.2 15.8 10.3 10.3 15.8 8.2" />
                        </svg>
                    </button>,
                    toolBar,
                )}

            {nudgeVisible && !active &&
                createPortal(
                    <aside
                        className={`saudade-tour-nudge${dark ? ' is-dark' : ''}`}
                        role="status"
                        aria-label={isEn ? 'Interactive tour prompt' : '泠月喵新功能与导览提示'}
                    >
                        <div className="saudade-tour-nudge-top">
                            <div className="saudade-tour-avatar-wrap">
                                <img
                                    className="saudade-tour-avatar"
                                    src="/mascot-fishing/idle.webp"
                                    alt="泠月喵"
                                    draggable={false}
                                />
                            </div>
                            <div className="saudade-tour-nudge-text">
                                <div className="saudade-tour-nudge-title">
                                    {isReturningWithNew && whatsNew
                                        ? isEn && whatsNew.enTitle
                                            ? whatsNew.enTitle
                                            : whatsNew.title
                                        : isEn
                                          ? 'First time here? Want a 30s tour?'
                                          : '欢迎来访！要让泠月喵带你逛逛吗？'}
                                </div>
                                <div className="saudade-tour-nudge-sub">
                                    {whatsNew
                                        ? isEn && whatsNew.enSummary
                                            ? whatsNew.enSummary
                                            : whatsNew.summary
                                        : isEn
                                          ? 'Interactive spotlight walkthrough of blog features & AI assistant.'
                                          : '30 秒高亮体验博客功能、AI 助手与钓鱼抢鱼新玩法。'}
                                </div>
                            </div>
                        </div>
                        <div className="saudade-tour-nudge-btns">
                            <button type="button" className="saudade-tour-btn is-ghost" onClick={dismissNudge}>
                                {isEn ? 'Later' : '知道了'}
                            </button>
                            {whatsNew && !isReturningWithNew && (
                                <button
                                    type="button"
                                    className="saudade-tour-btn"
                                    onClick={() => openTour(whatsNew.tourId)}
                                >
                                    {isEn ? "What's New" : '看新功能'}
                                </button>
                            )}
                            <button
                                type="button"
                                className="saudade-tour-btn is-primary"
                                onClick={() => openTour(isReturningWithNew && whatsNew ? whatsNew.tourId : 'auto')}
                            >
                                {isReturningWithNew
                                    ? isEn
                                        ? 'Show Me'
                                        : '带我看看'
                                    : isEn
                                      ? 'Start Tour'
                                      : '开始导览'}
                            </button>
                        </div>
                    </aside>,
                    document.body,
                )}

            {active &&
                createPortal(
                    <Suspense fallback={null}>
                        <TourOverlay
                            manifest={manifest}
                            audience={audience}
                            initialTourId={requestedTourId}
                            initialStepIdx={requestedStepIdx}
                            onClose={() => setActive(false)}
                        />
                    </Suspense>,
                    document.body,
                )}
        </>
    );
}
