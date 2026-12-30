import type { RefObject } from "react";
import { t as tr } from "../../i18n";
import { CATS, CAT_INFO, LAMP_NAMES, type AlbumItem, type Wish } from "./constants";
import { LanternArt } from "./LanternArt";

interface NoticeModalProps {
    open: boolean;
    onClose: () => void;
    onLogin: () => void;
}

export function LoginNoticeModal({ open, onClose, onLogin }: NoticeModalProps) {
    if (!open) return null;
    return (
        <div className="rz-modal rz-notice-modal" onClick={onClose} role="dialog" aria-modal="true" aria-label={tr("请先登录")}>
            <div className="rz-modal-box rz-notice-box" onClick={(e) => e.stopPropagation()}>
                <button type="button" className="rz-close-icon" aria-label={tr("关闭")} onClick={onClose}>
                    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
                        <path d="M18 6 6 18M6 6l12 12" />
                    </svg>
                </button>
                <h3 className="rz-notice-title">{tr("请先登录")}</h3>
                <div className="rz-notice-body">
                    <p>{tr("请先登录后再发布留言。")}</p>
                </div>
                <div className="rz-notice-foot">
                    <button type="button" className="rz-btn-ghost" onClick={onClose}>
                        {tr("暂不登录")}
                    </button>
                    <button type="button" className="rz-btn-primary" onClick={onLogin}>
                        {tr("去登录")}
                    </button>
                </div>
            </div>
        </div>
    );
}

interface AlbumModalProps {
    open: boolean;
    onClose: () => void;
    albumQuery: string;
    onQueryChange: (val: string) => void;
    albumTabs: "all" | "mine";
    albumTimeAsc: boolean;
    onSelectAllTab: () => void;
    onSelectMineTab: () => void;
    onToggleSort: () => void;
    albumCatFilter: string[];
    onToggleCat: (c: string) => void;
    onClearCats: () => void;
    albumListRef: RefObject<HTMLDivElement>;
    albumSorted: AlbumItem[];
    totalCount: number;
    onLightFromAlbum: (it: AlbumItem) => void;
}

export function AlbumModal({
    open,
    onClose,
    albumQuery,
    onQueryChange,
    albumTabs,
    albumTimeAsc,
    onSelectAllTab,
    onSelectMineTab,
    onToggleSort,
    albumCatFilter,
    onToggleCat,
    onClearCats,
    albumListRef,
    albumSorted,
    totalCount,
    onLightFromAlbum,
}: AlbumModalProps) {
    if (!open) return null;
    return (
        <div className="rz-modal rz-album-modal" onClick={onClose} role="dialog" aria-modal="true" aria-label={tr("灯影集")}>
            <div className="rz-album-box" onClick={(e) => e.stopPropagation()}>
                <div className="rz-album-head">
                    <div className="rz-album-head-left">
                        <h3 className="rz-album-title">{tr("灯影集")}</h3>
                        <span className="rz-album-count">{totalCount}</span>
                    </div>
                    <button type="button" className="rz-close-icon" aria-label={tr("关闭灯影集")} onClick={onClose}>
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
                            <path d="M18 6 6 18M6 6l12 12" />
                        </svg>
                    </button>
                </div>

                <div className="rz-album-controls">
                    <div className="rz-album-search">
                        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                            <circle cx="11" cy="11" r="7" />
                            <path d="m20 20-3.5-3.5" />
                        </svg>
                        <input
                            value={albumQuery}
                            onChange={(e) => onQueryChange(e.target.value)}
                            placeholder={tr("搜索留言内容或留名…")}
                            aria-label={tr("在灯影集中寻灯")}
                        />
                        {albumQuery && (
                            <button type="button" className="rz-search-clear" aria-label={tr("清空搜索")} onClick={() => onQueryChange("")}>
                                ×
                            </button>
                        )}
                    </div>

                    <div className="rz-album-bar">
                        <div className="rz-album-tabs" role="tablist">
                            <button type="button" role="tab" aria-selected={albumTabs === "all"} className={albumTabs === "all" ? "sel" : ""} onClick={onSelectAllTab}>
                                {tr("全部留言")}
                            </button>
                            <button type="button" role="tab" aria-selected={albumTabs === "mine"} className={albumTabs === "mine" ? "sel" : ""} onClick={onSelectMineTab}>
                                {tr("我的河灯")}
                            </button>
                        </div>

                        <div className="rz-album-filters">
                            <div className="rz-album-catf" role="group" aria-label={tr("按标签筛选")}>
                                {albumCatFilter.length > 0 && (
                                    <button type="button" className="rz-chip" onClick={onClearCats}>
                                        {tr("全部")}
                                    </button>
                                )}
                                {CATS.map((c) => (
                                    <button
                                        key={c}
                                        type="button"
                                        className={"rz-chip" + (albumCatFilter.includes(c) ? " sel" : "")}
                                        aria-pressed={albumCatFilter.includes(c)}
                                        onClick={() => onToggleCat(c)}
                                    >
                                        {c}
                                    </button>
                                ))}
                            </div>
                            {albumTabs === "all" && (
                                <button type="button" className="rz-sort-btn" onClick={onToggleSort}>
                                    {albumTimeAsc ? tr("最早 ↑") : tr("最新 ↓")}
                                </button>
                            )}
                        </div>
                    </div>
                </div>

                <div className="rz-album-list" ref={albumListRef}>
                    {albumSorted.map((it) => (
                        <button key={it.id} type="button" className="rz-album-item" onClick={() => onLightFromAlbum(it)}>
                            <div className="rz-album-item-top">
                                <span className="rz-seal rz-album-seal">{it.cat}</span>
                                <span className="rz-album-author">{it.author || tr("无名")}</span>
                                <span className="rz-album-time">{it.time}</span>
                            </div>
                            <p className="rz-album-msg">{it.msg}</p>
                            {albumTabs === "mine" && (it.approved === 0 || it.approved === 2) && (
                                <div className="rz-album-status-row">
                                    {it.approved === 0 && (
                                        <span className="rz-minetag rz-wait" title={tr("等待审核，通过后才在河面公开点亮")}>{tr("待审")}</span>
                                    )}
                                    {it.approved === 2 && (
                                        <>
                                            <span className="rz-minetag rz-no" title={tr("审核未通过，仅在「我的河灯」可见")}>{tr("未通过")}</span>
                                            <span className="rz-album-reason">
                                                {tr("驳回理由：")}{it.reason || tr("未填写")}
                                            </span>
                                        </>
                                    )}
                                </div>
                            )}
                        </button>
                    ))}
                    {albumSorted.length === 0 && (
                        <p className="rz-album-empty">
                            {albumTabs === "mine" && !localStorage.getItem("tokenKey")
                                ? tr("登录后可在「我的河灯」查看与收回所放河灯")
                                : albumQuery.trim() || albumCatFilter.length > 0
                                  ? tr("没有找到匹配的留言")
                                  : tr("暂时还没有留言")}
                        </p>
                    )}
                </div>
            </div>
        </div>
    );
}

interface WishDetailModalProps {
    modal: Wish | null;
    reclaimArm: boolean;
    reclaimBusy: boolean;
    reclaimErr: string;
    canNavigate: boolean;
    onPrev: () => void;
    onNext: () => void;
    onDismiss: () => void;
    onClose: () => void;
    onReclaim: () => void;
}

export function WishDetailModal({
    modal,
    reclaimArm,
    reclaimBusy,
    reclaimErr,
    canNavigate,
    onPrev,
    onNext,
    onDismiss,
    onClose,
    onReclaim,
}: WishDetailModalProps) {
    if (!modal) return null;
    const catMeta = CAT_INFO[modal.cat];
    return (
        <div className="rz-modal rz-detail-modal" onClick={onDismiss} role="dialog" aria-modal="true" aria-label={tr("心愿细读")}>
            <div className="rz-modal-box rz-detail-box" onClick={(e) => e.stopPropagation()}>
                <div className="rz-detail-head">
                    <div className="rz-detail-badge">
                        <span className="rz-detail-lamp"><LanternArt variant={modal.v} seed={modal.id} /></span>
                        <span className="rz-seal">{modal.cat}</span>
                        <div className="rz-detail-meta">
                            <strong>{modal.author || tr("无名")}</strong>
                            <span>
                                {modal.time || tr("此刻")} · {tr(LAMP_NAMES[modal.v] || LAMP_NAMES[0])}
                                {catMeta ? ` · ${tr(catMeta.name)}` : ""}
                            </span>
                        </div>
                    </div>
                    <button type="button" className="rz-close-icon" aria-label={tr("关闭")} onClick={onClose}>
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
                            <path d="M18 6 6 18M6 6l12 12" />
                        </svg>
                    </button>
                </div>

                <div className="rz-detail-body">
                    <div className="rz-msg">{modal.msg}</div>
                    {modal.approved === 2 && (
                        <div className="rz-reject">
                            <span className="rz-reject-label">{tr("驳回理由")}</span>
                            {modal.reason || tr("未填写")}
                        </div>
                    )}
                    {modal.mine && modal.talkKey && (
                        <div className="rz-mine-row">
                            {modal.approved === 0 && (
                                <span className="rz-minetag rz-wait">{tr("待审")}</span>
                            )}
                            {modal.approved === 2 && (
                                <span className="rz-minetag rz-no">{tr("未通过")}</span>
                            )}
                            {modal.approved !== 0 && modal.approved !== 2 && (
                                <span className="rz-minetag rz-ok">{tr("已点亮")}</span>
                            )}
                            <button
                                type="button"
                                className={"rz-reclaim" + (reclaimArm ? " armed" : "")}
                                disabled={reclaimBusy}
                                onClick={onReclaim}
                                title={
                                    reclaimArm
                                        ? tr("再点一次确认：河灯将从灯影集与河面移去，不可恢复")
                                        : tr("收回这盏河灯（删除这条留言）")
                                }
                            >
                                {reclaimBusy ? tr("收回中…") : reclaimArm ? tr("确认收回？") : tr("收回河灯")}
                            </button>
                            {reclaimErr && <span className="rz-reclaim-err">{reclaimErr}</span>}
                        </div>
                    )}
                </div>

                <div className="rz-detail-foot">
                    {canNavigate ? (
                        <div className="rz-detail-nav">
                            <button type="button" className="rz-btn-ghost" onClick={onPrev} title={tr("上一条 (←)")}>
                                ← {tr("上一条")}
                            </button>
                            <button type="button" className="rz-btn-ghost" onClick={onNext} title={tr("下一条 (→)")}>
                                {tr("下一条")} →
                            </button>
                        </div>
                    ) : <span />}
                    <button className="rz-btn-ghost rz-modal-close" type="button" onClick={onClose}>
                        <span>{tr("关闭")}</span>
                    </button>
                </div>
            </div>
        </div>
    );
}
