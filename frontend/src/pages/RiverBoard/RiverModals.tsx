import type { RefObject } from "react";
import { t as tr } from "../../i18n";
import { CATS, type AlbumItem, type Wish } from "./constants";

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
                <span className="rz-paper-heading" aria-hidden>{tr("渡口小笺")}</span>
                <h3 className="rz-notice-title">{tr("请先登录")}</h3>
                <div className="rz-notice-body">
                    <p>{tr("请先登录后再发布留言。")}</p>
                </div>
                <div className="rz-notice-foot">
                    <button type="button" className="rz-wish-primary" onClick={onClose}>
                        {tr("暂不登录")}</button>
                    <button type="button" className="rz-wish-primary" onClick={onLogin}>
                        {tr("去登录")}</button>
                </div>
            </div>
        </div>
    );
}

interface AlbumModalProps {
    open: boolean;
    onClose: () => void;
    albumSearch: boolean;
    onToggleSearch: () => void;
    albumQuery: string;
    onQueryChange: (val: string) => void;
    albumTabs: "time" | "mine" | "cat";
    albumTimeAsc: boolean;
    onSelectTimeTab: () => void;
    onSelectMineTab: () => void;
    onSelectCatTab: () => void;
    albumCatFilter: string[];
    onToggleCat: (c: string) => void;
    albumListRef: RefObject<HTMLDivElement>;
    albumSorted: AlbumItem[];
    onLightFromAlbum: (it: AlbumItem) => void;
}

export function AlbumModal({
    open,
    onClose,
    albumSearch,
    onToggleSearch,
    albumQuery,
    onQueryChange,
    albumTabs,
    albumTimeAsc,
    onSelectTimeTab,
    onSelectMineTab,
    onSelectCatTab,
    albumCatFilter,
    onToggleCat,
    albumListRef,
    albumSorted,
    onLightFromAlbum,
}: AlbumModalProps) {
    if (!open) return null;
    return (
        <div className="rz-modal rz-album-modal" onClick={onClose} role="dialog" aria-modal="true" aria-label={tr("灯影集")}>
            <div className="rz-album-box" onClick={(e) => e.stopPropagation()}>
                <button type="button" className="rz-fold" aria-label={tr("关闭灯影集")} onClick={onClose}>{tr("合卷")}</button>
                <button
                    className={"rz-album-find" + (albumSearch ? " on" : "")}
                    type="button"
                    onClick={onToggleSearch}
                >
                    {tr("寻灯")}</button>
                <h3 className="rz-album-title">{tr("灯影集")}</h3>
                {albumSearch && (
                    <div className="rz-album-search">
                        <input
                            value={albumQuery}
                            onChange={(e) => onQueryChange(e.target.value)}
                            placeholder={tr("循心愿、留名或心印寻灯…")}
                            aria-label={tr("在灯影集中寻灯")}
                        />
                    </div>
                )}
                <div className="rz-album-tabs">
                    <button type="button" className={albumTabs === "time" ? "sel" : ""} onClick={onSelectTimeTab}>
                        {tr("时序")}{albumTabs === "time" && (albumTimeAsc ? "↑" : "↓")}
                    </button>
                    <button type="button" className={albumTabs === "mine" ? "sel" : ""} onClick={onSelectMineTab}>
                        {tr("我的河灯")}</button>
                    <button type="button" className={albumTabs === "cat" ? "sel" : ""} onClick={onSelectCatTab}>
                        {tr("类型")}</button>
                </div>
                {albumTabs === "cat" && (
                    <div className="rz-album-catf">
                        {CATS.map((c) => (
                            <button
                                key={c}
                                type="button"
                                className={"rz-seal rz-album-catf-seal" + (albumCatFilter.includes(c) ? " sel" : "")}
                                onClick={() => onToggleCat(c)}
                            >
                                {c}
                            </button>
                        ))}
                    </div>
                )}
                <div className="rz-album-list" ref={albumListRef}>
                    {albumSorted.map((it) => (
                        <button key={it.id} type="button" className="rz-album-item" onClick={() => onLightFromAlbum(it)}>
                            <span className="rz-seal rz-album-seal">{it.cat}</span>
                            <span className="rz-album-msg">{it.msg}</span>
                            <span className="rz-album-meta">
                                {it.author || tr("无名")} · {it.time}
                                {albumTabs === "mine" && it.approved === 0 && (
                                    <i className="rz-minetag rz-wait" title={tr("等待审核，通过后才在河面公开点亮")}>{tr("待审")}</i>
                                )}
                                {albumTabs === "mine" && it.approved === 2 && (
                                    <i className="rz-minetag rz-no" title={tr("审核未通过，仅在「我的河灯」可见")}>{tr("未通过")}</i>
                                )}
                            </span>
                            {albumTabs === "mine" && it.approved === 2 && (
                                <span className="rz-album-reason">
                                    {tr("驳回理由：")}{it.reason || tr("未填写")}
                                </span>
                            )}
                        </button>
                    ))}
                    {albumSorted.length === 0 && (
                        <p className="rz-album-empty">
                            {albumTabs === "mine" && !localStorage.getItem("tokenKey")
                                ? tr("登录后可在「我的河灯」查看与收回所放河灯")
                                : tr("卷中暂无留言")}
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
    onDismiss: () => void;
    onClose: () => void;
    onReclaim: () => void;
}

export function WishDetailModal({
    modal,
    reclaimArm,
    reclaimBusy,
    reclaimErr,
    onDismiss,
    onClose,
    onReclaim,
}: WishDetailModalProps) {
    if (!modal) return null;
    return (
        <div className="rz-modal" onClick={onDismiss} role="dialog" aria-modal="true" aria-label={tr("心愿细读")}>
            <div className="rz-modal-box" onClick={(e) => e.stopPropagation()}>
                <div className="rz-scroll">
                    <div className="rz-msg">{modal.msg}</div>
                    {(modal.author || modal.time) && (
                        <div className="rz-who">
                            {modal.author || tr("无名")} · {modal.time || ""}
                        </div>
                    )}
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
                    <button className="rz-modal-close" type="button" onClick={onClose}>
                        <span>{tr("关闭")}</span>
                    </button>
                </div>
                <span className="rz-seal">{modal.cat}</span>
            </div>
        </div>
    );
}
