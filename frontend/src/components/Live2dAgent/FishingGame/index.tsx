import {Suspense, lazy, useEffect, useState} from 'react';
import {createPortal} from 'react-dom';
import {t, useLocale} from '../../../i18n';

const FishingStage = lazy(() => import('./FishingStage'));

export default function FishingGame() {
    useLocale();
    const [toolBar, setToolBar] = useState<HTMLElement | null>(null);
    const [active, setActive] = useState(false);

    useEffect(() => {
        let fallbackTimer: number | undefined;
        const findToolBar = () => {
            const el = document.querySelector<HTMLElement>('#waifu-tool');
            if (!el) return;
            // Wait briefly for both built-in tools and chat button so the fishing button appends cleanly at the bottom.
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
                }, 800);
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
        const onLaunch = () => setActive(true);
        window.addEventListener('saudade-fishing-start', onLaunch);
        return () => window.removeEventListener('saudade-fishing-start', onLaunch);
    }, []);

    const label = t('陪泠月喵钓鱼');

    return (
        <>
            {toolBar &&
                createPortal(
                    <button
                        type="button"
                        id="waifu-tool-fishing"
                        title={label}
                        aria-label={label}
                        aria-pressed={active}
                        onClick={ev => {
                            ev.stopPropagation();
                            setActive(v => !v);
                        }}
                    >
                        <svg
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            strokeWidth="1.6"
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            aria-hidden="true"
                            focusable="false"
                        >
                            {/* Minimalist fishing rod/hook + little fish silhouette */}
                            <path d="M5 19c1.5-5.5 4.5-11 10-14v9.5a2.5 2.5 0 0 1-5 0v-.5" />
                            <path d="M13 17.5c1.8-2.2 4.5-2.6 7-1-1 1-1 1.8 0 2.8-2.5 1.6-5.2 1.2-7-1.8Z" />
                        </svg>
                    </button>,
                    toolBar,
                )}
            {active &&
                createPortal(
                    <Suspense fallback={null}>
                        <FishingStage onClose={() => setActive(false)} />
                    </Suspense>,
                    document.body,
                )}
        </>
    );
}
