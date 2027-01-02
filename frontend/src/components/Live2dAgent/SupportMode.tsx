import {useEffect, useState} from 'react';
import {createPortal} from 'react-dom';
import {Link} from 'react-router-dom';
import {t, useLocale} from '../../i18n';
import {getUidFromToken} from '../../utils/auth';
import {useAuthToken} from '../../utils/useAuthToken';
import {Desk} from '../../pages/Support';
import './support-mode.css';

export default function SupportMode() {
    useLocale();
    const token = useAuthToken();
    const [panel, setPanel] = useState<HTMLElement>();
    const [open, setOpen] = useState(false);
    const [visible, setVisible] = useState(false);
    useEffect(() => {
        let attributes: MutationObserver | undefined;
        const findPanel = () => {
            const widget = document.querySelector<HTMLElement>('#waifu-chat');
            if (!widget?.querySelector('[data-chat-host-action]') || !widget.querySelector('[data-chat-host-panel]')) return;
            setPanel(widget);
            const update = () => setVisible(widget.classList.contains('active') &&
                !['collapsed', 'docked'].includes(widget.dataset.windowMode ?? ''));
            update();
            attributes = new MutationObserver(update);
            attributes.observe(widget, {attributes: true, attributeFilter: ['class', 'data-window-mode']});
            observer.disconnect();
        };
        const observer = new MutationObserver(findPanel);
        observer.observe(document.body, {childList: true, subtree: true});
        findPanel();
        return () => {observer.disconnect(); attributes?.disconnect();};
    }, []);
    useEffect(() => {
        if (!panel || !open) return;
        panel.dataset.supportMode = 'true';
        const close = () => setOpen(false);
        const closeOnEsc = (event: KeyboardEvent) => {
            const focused = document.activeElement;
            if (event.key === 'Escape' && visible && (focused === document.body || panel.contains(focused))) {
                event.stopPropagation();
                close();
                panel?.querySelector<HTMLButtonElement>('[data-chat-host-action] button')?.focus();
            }
        };
        const button = panel.querySelector('#chat-close');
        button?.addEventListener('click', close);
        document.addEventListener('keydown', closeOnEsc, true);
        if (visible) panel.querySelector<HTMLElement>('#lingyue-support-mode')?.focus({preventScroll: true});
        return () => {
            delete panel.dataset.supportMode;
            button?.removeEventListener('click', close);
            document.removeEventListener('keydown', closeOnEsc, true);
        };
    }, [open, panel, visible]);
    if (!panel) return null;
    const rail = panel.querySelector('[data-chat-host-action]');
    const outlet = panel.querySelector('[data-chat-host-panel]');
    if (!rail || !outlet) return null;
    const label = t(open ? '返回对话' : '问题反馈');
    const launchInChat = (message: string, autoSend = false) => {
        setOpen(false);
        window.dispatchEvent(new CustomEvent('saudade-chat-prompt', {detail: {message, autoSend}}));
    };
    return <>
        {createPortal(<button type="button" className="chat-rail-btn" title={label} aria-label={label}
            aria-controls="lingyue-support-mode" aria-expanded={open} onClick={() => setOpen(value => !value)}>
            <svg viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
                <path d={open ? 'M14 6l-6 6 6 6' : 'M20 5H4v12h4v4l5-4h7V5zM12 8v4m0 2v1'}/>
            </svg>
        </button>, rail)}
        {open && visible && createPortal(<section id="lingyue-support-mode" tabIndex={-1} aria-label={t('泠月喵客服')}>
            <header><strong>{t('泠月喵客服')}</strong><Link to="/support">{t('常见问题页')}</Link></header>
            <p className="support-status">{t('推荐直接在对话框向泠月喵提问、查工单或申请重置额度，请勿发送密码或验证码。')}</p>
            <div className="support-chat-shortcuts">
                <button type="button" className="support-primary" onClick={() => launchInChat('我想咨询一个站点问题：', false)}>{t('在对话框提问')}</button>
                {token && <>
                    <button type="button" onClick={() => launchInChat('帮我查看一下我的客服工单进度', true)}>{t('查我的工单')}</button>
                    <button type="button" onClick={() => launchInChat('帮我看看我的对话额度，如需重置请帮我申请', true)}>{t('额度与申请')}</button>
                </>}
            </div>
            {token ? <Desk key={String(getUidFromToken(token) ?? 'auth')} token={token} staff={false} compact/> :
                <p><Link to="/login?returnTo=support">{t('请先登录')}</Link></p>}
        </section>, outlet)}
    </>;
}
