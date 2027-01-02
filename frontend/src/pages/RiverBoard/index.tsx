import LanguageSwitcher from '../../components/LanguageSwitcher';
import {t as tr, useLocale} from '../../i18n';
import SeoHelmet from '../../components/SeoHelmet';
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import "./index.scss";
import { runtimeBaseURL } from "../../utils/runtimeApi";
import { buildAuthHeaders } from "../../utils/authSession";
import { LanternArt } from "./LanternArt";
import { useRiverScene, riverImage } from "./useRiverScene";
import { flameIntensity, WATER_TOP } from "./sceneBudget";
import { clampDriftOffset, projectLantern, riverChannel } from "./riverGeometry";
import "./cinematic.scss";
import { useDialogFocus } from "./useDialogFocus";
import { useLiveRefresh } from "../../utils/liveRefresh";
import { useNavigate } from "react-router-dom";
import {
    CATS,
    CAT_INFO,
    DEMO_MESSAGES,
    LAMP_NAMES,
    USER_LANTERN_BASE,
    catOf,
    shortTime,
    type AlbumItem,
    type LanternMeta,
    type Wish,
} from "./constants";
import { AlbumModal, LoginNoticeModal, WishDetailModal } from "./RiverModals";
import HoneypotField from "../../components/HoneypotField";
const Live2dAgent = lazy(() => import("../../components/Live2dAgent"));

export default function RiverBoard() {
    useLocale();
    const navigate = useNavigate();
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const layerRef = useRef<HTMLDivElement | null>(null);
    const metaRef = useRef<LanternMeta[]>([]);
    const nodesRef = useRef<Map<number, HTMLDivElement | null>>(new Map());
    const viewRef = useRef({ w: window.innerWidth, h: window.innerHeight, yH: window.innerHeight * WATER_TOP });
    const mouseRef = useRef({ x: 0.5, y: 0.5, tx: 0.5, ty: 0.5 });
    const sceneTime = useRef({ now: 0 });
    const hoveredIdRef = useRef<number | null>(null);
    const riverHeldRef = useRef(false);

    const [lanterns, setLanterns] = useState<Wish[]>([]);
    const [totalPublicCount, setTotalPublicCount] = useState<number>(0);
    const [ready, setReady] = useState(false);
    const [riverHeld, setRiverHeld] = useState(false);
    const [boardStatus, setBoardStatus] = useState<"loading" | "ready" | "error">("loading");
    const [boardReload, setBoardReload] = useState(0);
    const [modal, setModal] = useState<Wish | null>(null);
    const [reclaimArm, setReclaimArm] = useState(false);
    const [reclaimBusy, setReclaimBusy] = useState(false);
    const [reclaimErr, setReclaimErr] = useState("");

    /* Single-screen streamlined composer state */
    const [wishOpen, setWishOpen] = useState(false);
    const [wishV, setWishV] = useState(0);
    const [wishCat, setWishCat] = useState("愿");
    const [wishText, setWishText] = useState("");
    const [wishTrap, setWishTrap] = useState("");
    const [wishBusy, setWishBusy] = useState(false);
    const [wishError, setWishError] = useState("");
    const [wishDone, setWishDone] = useState(false);
    const [wishPending, setWishPending] = useState(false);
    const wishSeq = useRef(0);
    const lastDroppedWish = useRef<Wish | null>(null);

    const allTalksRef = useRef<Wish[]>([]);
    const batchPtr = useRef(0);
    const lanternCountRef = useRef(0);

    const advanceMsg = useCallback((id: number) => {
        const items = allTalksRef.current;
        if (items.length === 0) return;
        if (items.length <= lanternCountRef.current) return;
        const it = items[batchPtr.current % items.length];
        batchPtr.current++;
        setLanterns((prev) =>
            prev.map((p) =>
                p.id === id
                    ? { ...p, msg: it.msg, cat: it.cat || catOf(it.msg), v: it.v, author: it.author, time: it.time, talkKey: it.talkKey ?? it.id }
                    : p
            )
        );
        const meta = metaRef.current.find((m) => m.id === id);
        if (meta && it.v >= 0) meta.v = it.v;
    }, [setLanterns]);

    /* Message wall / collection drawer state */
    const [albumOpen, setAlbumOpen] = useState(false);
    const [albumItems, setAlbumItems] = useState<AlbumItem[]>([]);
    const [albumMine, setAlbumMine] = useState<AlbumItem[]>([]);
    const [albumTabs, setAlbumTabs] = useState<"all" | "mine">("all");
    const [albumTimeAsc, setAlbumTimeAsc] = useState(false);
    const [albumCatFilter, setAlbumCatFilter] = useState<string[]>([]);
    const [albumQuery, setAlbumQuery] = useState("");
    const albumListRef = useRef<HTMLDivElement | null>(null);
    const albumResumeRef = useRef<number | null>(null);
    const [wishAuthor, setWishAuthor] = useState("");
    const profileNickRef = useRef("");
    const [noticeOpen, setNoticeOpen] = useState(false);

    useEffect(() => {
        riverHeldRef.current = riverHeld;
    }, [riverHeld]);

    const layout = (w: number, h: number) => {
        const v = viewRef.current;
        v.w = w;
        v.h = h;
        v.yH = h * WATER_TOP;
    };

    const lanternXY = (m: LanternMeta) => projectLantern(viewRef.current, m, sceneTime.current.now, mouseRef.current.x);

    const driveLanterns = (dt: number) => {
        const ms = metaRef.current;
        const heldAll = riverHeldRef.current;
        const hoveredId = hoveredIdRef.current;
        const pos: { m: LanternMeta; r: number }[] = [];
        for (const m of ms) {
            const frozen = heldAll || hoveredId === m.id;
            if (!frozen) {
                m.d -= dt * m.w * (0.15 + 0.44 * Math.pow(Math.max(0.03, m.d), 1.35));
            }
            if (m.d < -0.02) {
                m.d = 0.94 + Math.random() * 0.05;
                m.u = 0.15 + Math.random() * 0.7;
                m.w = 0.03 + Math.random() * 0.045;
                m.oX = 0;
                m.oY = 0;
                advanceMsg(m.id);
            }
            const d = Math.max(0, m.d);
            const scl = Math.min(1, Math.pow(d, 1.15) * 1.25);
            pos.push({ m, r: scl * 53 });
        }
        const vNow = viewRef.current;
        for (let i = 0; i < pos.length; i++) {
            for (let j = i + 1; j < pos.length; j++) {
                const A = pos[i], B = pos[j];
                const a = lanternXY(A.m), b = lanternXY(B.m);
                const dx = b.x - a.x;
                const dy = b.y - a.y;
                const d2 = dx * dx + dy * dy;
                const rr = A.r + B.r;
                if (d2 >= rr * rr || d2 < 0.001) continue;
                const dist = Math.sqrt(d2);
                const pen = rr - dist;
                const push = Math.min(pen * (1 - Math.pow(0.72, dt * 60)), 90 * dt);
                const nx = dx / dist, ny = dy / dist;
                const da = Math.max(0, A.m.d), db = Math.max(0, B.m.d);
                const wa = Math.pow(da, 0.9) + 0.25;
                const wb = Math.pow(db, 0.9) + 0.25;
                const sa = push * (wb / (wa + wb)), sb = push * (wa / (wa + wb));
                A.m.oX = clampDriftOffset(A.m.oX - nx * sa); A.m.oY = clampDriftOffset(A.m.oY - ny * sa);
                B.m.oX = clampDriftOffset(B.m.oX + nx * sb); B.m.oY = clampDriftOffset(B.m.oY + ny * sb);
                const hwA = riverChannel(vNow, da).halfWidth;
                const hwB = riverChannel(vNow, db).halfWidth;
                A.m.u = Math.max(0.13, Math.min(0.87, A.m.u - nx * ((sa * 0.5) / (2 * hwA))));
                B.m.u = Math.max(0.13, Math.min(0.87, B.m.u + nx * ((sb * 0.5) / (2 * hwB))));
                if (Math.abs(nx) < 0.25) {
                    const kA = riverChannel(vNow, da).depthDerivative;
                    const kB = riverChannel(vNow, db).depthDerivative;
                    A.m.d = Math.max(0.02, Math.min(1, A.m.d - ny * ((sa * 0.5) / kA)));
                    B.m.d = Math.max(0.02, Math.min(1, B.m.d + ny * ((sb * 0.5) / kB)));
                }
            }
        }
        for (const m of ms) {
            m.oX = clampDriftOffset(m.oX * Math.pow(0.975, dt * 60));
            m.oY = clampDriftOffset(m.oY * Math.pow(0.975, dt * 60));
            const node = nodesRef.current.get(m.id);
            if (!node) continue;
            const d = Math.max(0, m.d);
            const rot = Math.sin(sceneTime.current.now * 0.55 + m.sway) * 3.2;
            const scl = Math.min(1, Math.pow(d, 1.15) * 1.25);
            node.classList.toggle("rz-far", d < 0.15);
            const li = lanternXY(m);
            node.style.transform =
                `translate3d(${li.x}px, ${li.y}px, 0) translate(-50%, -50%) scale(${scl}) rotate(${rot}deg)`;
            node.style.opacity = String(0.56 + 0.44 * Math.pow(d, 0.8));
            const flamePhase = sceneTime.current.now;
            node.style.setProperty("--rz-flicker", String(flameIntensity(flamePhase, m.sway)));
            node.style.setProperty("--rz-flame-lean", `${Math.sin(flamePhase * 4.1 + m.sway) * 7 + Math.sin(flamePhase * 9.7 + m.sway) * 3}deg`);
            const pe = d < 0.10 ? "none" : "auto";
            if (pe !== m._pe) {
                m._pe = pe;
                node.style.pointerEvents = pe;
            }
            const dq = Math.round(d * 20) / 20;
            if (dq !== m._dq) {
                m._dq = dq;
                node.style.zIndex = String(200 + Math.round(dq * 1000));
            }
        }
    };

    const [lid] = useState(() => {
        const n = Number(new URLSearchParams(window.location.search).get("lid"));
        return Number.isFinite(n) && n > 0 ? n : 0;
    });
    const locatedRef = useRef(false);
    const locateFromLidRef = useRef<(() => void) | null>(null);

    useEffect(() => {
        let cancelled = false;
        const initLights = (msgs: string[]) => {
            if (cancelled) return;
            const v = viewRef.current;
            const count = v.w < 620 ? 9 : v.w < 1100 ? 12 : 16;
            lanternCountRef.current = count;
            const metas: LanternMeta[] = [];
            const views: Wish[] = [];
            for (let i = 0; i < count; i++) {
                const u = 0.15 + Math.random() * 0.7;
                const d = 1 - Math.pow(Math.random(), 1.8);
                const msg = msgs[i % msgs.length];
                metas.push({
                    id: i,
                    v: Math.floor(Math.random() * 3),
                    u,
                    d,
                    w: 0.03 + Math.random() * 0.045,
                    sway: Math.random() * Math.PI * 2,
                    oX: 0,
                    oY: 0,
                });
                views.push({ id: i, v: metas[i].v, msg, cat: catOf(msg) });
            }
            metaRef.current = metas;
            setLanterns(views);
            setReady(true);
        };

        setBoardStatus("loading");
        initLights(DEMO_MESSAGES.slice(0, 12));

        const ctrl = new AbortController();
        const timer = setTimeout(() => ctrl.abort(), 6000);
        fetch(`${runtimeBaseURL}/api/public/board`, { signal: ctrl.signal })
            .then((r) => (r.ok ? r.json() : Promise.reject(new Error("bad status"))))
            .then((j: unknown) => {
                if (cancelled) return;
                const envelope = j as { code?: number; data?: unknown };
                if (envelope.code !== undefined && envelope.code !== 200) throw new Error("board unavailable");
                const data = envelope.data;
                const arr = Array.isArray(data)
                    ? (data as Array<{ talkKey?: unknown; content?: unknown; cat?: unknown; v?: unknown; author?: unknown; createTime?: unknown }>)
                    : Array.isArray(j)
                      ? (j as Array<{ talkKey?: unknown; content?: unknown; cat?: unknown; v?: unknown; author?: unknown; createTime?: unknown }>)
                      : [];
                const items: Wish[] = arr
                    .map((x) => ({
                        id: Number(x?.talkKey ?? 0),
                        talkKey: Number(x?.talkKey ?? 0),
                        msg: String(x?.content ?? "").trim(),
                        cat: CATS.includes(String(x?.cat ?? "")) ? String(x.cat) : "",
                        v: [0, 1, 2].includes(Number(x?.v)) ? Number(x.v) : -1,
                        author: String(x?.author ?? ""),
                        time: String(x?.createTime ?? "").slice(5, 16),
                    }))
                    .filter((i) => i.msg);
                setBoardStatus("ready");
                setTotalPublicCount(items.length);
                if (items.length === 0) {
                    allTalksRef.current = []; metaRef.current = []; lanternCountRef.current = 0; setLanterns([]);
                }
                if (items.length >= 1) {
                    const over = lanternCountRef.current - items.length;
                    if (over > 0) {
                        metaRef.current = metaRef.current.slice(0, items.length);
                        lanternCountRef.current = items.length;
                    }
                    allTalksRef.current = items;
                    batchPtr.current = lanternCountRef.current || items.length;
                    setLanterns((prev) =>
                        prev.slice(0, lanternCountRef.current).map((p, i) => {
                            const it = items[i % items.length];
                            const meta = metaRef.current[i];
                            if (meta && it.v >= 0) meta.v = it.v;
                            return { ...p, msg: it.msg, cat: it.cat || catOf(it.msg), v: it.v >= 0 ? it.v : p.v, author: it.author, time: it.time, talkKey: it.talkKey };
                        })
                    );
                }
                locateFromLidRef.current?.();
            })
            .catch(() => { if (!cancelled) setBoardStatus("error"); })
            .finally(() => clearTimeout(timer));

        return () => {
            cancelled = true;
            ctrl.abort();
            clearTimeout(timer);
        };
    }, [boardReload]);

    useRiverScene({
        canvas: canvasRef, quality: "cinematic",
        paused: !!modal || wishOpen || albumOpen || noticeOpen,
        revision: lanterns,
        resize: layout,
        step: (dt) => { sceneTime.current.now += dt; driveLanterns(dt); },
        lights: () => metaRef.current.map((m) => {
            const position = lanternXY(m), depth = Math.max(0, m.d);
            const scale = Math.min(1, Math.pow(depth, 1.15) * 1.25);
            const node = nodesRef.current.get(m.id);
            return { x: position.x, y: position.y + 35 * scale, depth, phase: m.sway,
                lit: !!node && !node.classList.contains('rz-unlit'),
                active: !!node?.matches(':hover, :focus-visible') };
        }),
    });

    const lastTouchToggle = useRef(0);
    const toggleMsg = (id: number, open?: boolean) => {
        const handle = document.querySelector(`[data-lid="${id}"]`) as HTMLElement | null;
        if (!handle) return;
        const willOpen = open ?? !handle.classList.contains("rz-open");
        handle.classList.toggle("rz-open", willOpen);
        const openOthers = () => {
            document.querySelectorAll<HTMLElement>(".rz-open").forEach((el) => {
                if (el !== handle) el.classList.remove("rz-open");
            });
            document.removeEventListener("click", openOthers);
        };
        document.removeEventListener("click", openOthers);
        if (willOpen) document.addEventListener("click", openOthers);
    };

    const lastWishTouch = useRef(0);
    const openWish = (ln: Wish, fromTouch = false) => {
        toggleMsg(ln.id, true);
        if (fromTouch) lastWishTouch.current = Date.now();
        setModal(ln);
        setReclaimArm(false);
        setReclaimErr("");
    };
    const closeModal = () => {
        document.querySelectorAll<HTMLElement>(".rz-open").forEach((el) => {
            el.classList.remove("rz-open");
        });
        hoveredIdRef.current = null;
        setModal(null);
        setReclaimArm(false);
        setReclaimBusy(false);
        setReclaimErr("");
        if (albumResumeRef.current !== null) {
            const pos = albumResumeRef.current;
            albumResumeRef.current = null;
            setAlbumOpen(true);
            requestAnimationFrame(() => {
                if (albumListRef.current) albumListRef.current.scrollTop = pos;
            });
        }
    };
    const dismissModal = () => {
        if (Date.now() - lastWishTouch.current < 800) return;
        closeModal();
    };

    /* Prev/Next navigation inside WishDetailModal */
    const browsePool = useMemo(() => {
        const pool = allTalksRef.current.length > 0 ? allTalksRef.current : lanterns;
        return pool;
    }, [lanterns]);

    const stepDetail = useCallback((delta: -1 | 1) => {
        setModal((cur) => {
            if (!cur || browsePool.length <= 1) return cur;
            const idx = browsePool.findIndex((item) =>
                (cur.talkKey && (item.talkKey === cur.talkKey || item.id === cur.talkKey)) || item.msg === cur.msg
            );
            const nextIdx = idx < 0 ? 0 : (idx + delta + browsePool.length) % browsePool.length;
            const next = browsePool[nextIdx];
            setReclaimArm(false);
            setReclaimErr("");
            return {
                id: next.id,
                v: next.v >= 0 ? next.v : 0,
                msg: next.msg,
                cat: next.cat || catOf(next.msg),
                author: next.author,
                time: next.time,
                talkKey: next.talkKey ?? next.id,
                mine: next.mine,
                approved: next.approved,
                reason: next.reason ?? null,
            };
        });
    }, [browsePool]);

    useEffect(() => {
        if (!modal || wishOpen || albumOpen || noticeOpen || browsePool.length <= 1) return;
        const onArrow = (e: KeyboardEvent) => {
            if (e.key === "ArrowLeft") { e.preventDefault(); stepDetail(-1); }
            else if (e.key === "ArrowRight") { e.preventDefault(); stepDetail(1); }
        };
        window.addEventListener("keydown", onArrow);
        return () => window.removeEventListener("keydown", onArrow);
    }, [modal, wishOpen, albumOpen, noticeOpen, browsePool.length, stepDetail]);

    const dropLantern = async () => {
        const msg = wishText.trim();
        if (!msg || wishBusy) return;
        setWishBusy(true);
        setWishError("");
        try {
            const rawAuthor = wishAuthor.trim().slice(0, 20);
            const author =
                rawAuthor === "" ? "" : rawAuthor === profileNickRef.current ? rawAuthor : `匿名·${rawAuthor}`;
            const token = localStorage.getItem("tokenKey");
            const res = await fetch(`${runtimeBaseURL}/api/public/board`, {
                method: "POST",
                credentials: "same-origin",
                headers: buildAuthHeaders(token, "POST", { "Content-Type": "application/json" }),
                body: JSON.stringify({
                    content: msg,
                    cat: wishCat,
                    v: wishV,
                    talkTitle: "",
                    author,
                    ...(wishTrap ? { website_url: wishTrap } : {}),
                }),
            });
            if (!res.ok) throw new Error("放灯暂时未能完成，请稍后重试");
            const jj = (await res.json()) as { code?: number; message?: string; data?: unknown };
            if (jj?.code !== 200) throw new Error(jj?.message || "留言失败");
            const pending = jj?.data === "Pending";
            setWishPending(pending);
            const metas = metaRef.current;
            const id = USER_LANTERN_BASE + wishSeq.current++;
            metas.push({
                id,
                v: wishV,
                u: 0.32 + Math.random() * 0.36,
                d: 0.8,
                w: 0.03 + Math.random() * 0.04,
                sway: Math.random() * Math.PI * 2,
                oX: 0,
                oY: 0,
            });
            metaRef.current = metas;
            const wish: Wish = { id, v: wishV, msg, cat: wishCat, author, time: shortTime(new Date()), approved: pending ? 0 : undefined };
            lastDroppedWish.current = wish;
            setLanterns((prev) => [...prev, wish]);
            if (!pending) setTotalPublicCount((n) => n + 1);
            boardCacheRef.current = null;
            albumMineLoadedRef.current = false;
            setWishDone(true);
        } catch (err) {
            setWishError(err instanceof Error ? err.message : "放灯暂时未能完成，请重试");
            if (String(err).includes("登录")) setNoticeOpen(true);
        } finally {
            setWishBusy(false);
        }
    };

    const closeWishFlow = () => {
        if (wishBusy && !wishDone) return;
        setWishError("");
        setWishOpen(false);
        setWishDone(false);
        setWishPending(false);
        setWishBusy(false);
        setWishText("");
        setWishTrap("");
        setWishAuthor("");
    };

    const openWishFlow = async () => {
        if (!localStorage.getItem("tokenKey")) {
            setNoticeOpen(true);
            return;
        }
        setWishText("");
        setWishError("");
        setWishDone(false);
        setWishPending(false);
        setWishOpen(true);
        if (!wishAuthor) {
            try {
                const token = localStorage.getItem("tokenKey");
                const res = await fetch(`${runtimeBaseURL}/api/v1/me/profile`, {
                    credentials: "same-origin",
                    headers: buildAuthHeaders(token, "GET"),
                });
                const j = (await res.json()) as { data?: { nickname?: string } };
                if (j?.data?.nickname) {
                    profileNickRef.current = j.data.nickname;
                    setWishAuthor(j.data.nickname);
                }
            } catch {
                /* keep blank if profile fetch fails */
            }
        }
    };

    const fetchMyAlbum = async (): Promise<AlbumItem[] | null> => {
        const token = localStorage.getItem("tokenKey");
        if (!token) return null;
        try {
            const res = await fetch(`${runtimeBaseURL}/api/v1/me/board`, {
                credentials: "same-origin",
                headers: buildAuthHeaders(token, "GET"),
            });
            const j = (await res.json()) as { data?: unknown };
            const arr = Array.isArray(j?.data)
                ? (j.data as Array<{ talkKey?: unknown; v?: unknown; cat?: unknown; author?: unknown; content?: unknown; createTime?: unknown; approved?: unknown; rejectReason?: unknown }>)
                : [];
            const mine = arr.map((x) => ({
                id: Number(x?.talkKey ?? 0),
                v: [0, 1, 2].includes(Number(x?.v)) ? Number(x.v) : 0,
                cat: CATS.includes(String(x?.cat ?? "")) ? String(x.cat) : catOf(String(x?.content ?? "")),
                author: String(x?.author ?? ""),
                msg: String(x?.content ?? ""),
                time: String(x?.createTime ?? "").slice(0, 16),
                mine: true,
                approved: [0, 1, 2].includes(Number(x?.approved)) ? Number(x.approved) : 1,
                reason: String(x?.rejectReason ?? "").trim() || null,
            }));
            setAlbumMine(mine);
            return mine;
        } catch {
            return null;
        }
    };

    const locateFromLid = useCallback(async () => {
        if (!lid || locatedRef.current) return;
        let hit: AlbumItem | null = null;
        let owned = false;
        const mine = await fetchMyAlbum();
        if (mine) {
            hit = mine.find((x) => x.id === lid) ?? null;
            owned = !!hit;
        }
        if (!hit) {
            const pub = allTalksRef.current.find((t) => t.id === lid);
            if (pub) {
                hit = {
                    id: pub.id,
                    v: pub.v,
                    cat: pub.cat,
                    author: pub.author ?? "",
                    msg: pub.msg,
                    time: pub.time ?? "",
                    mine: false,
                    approved: 1,
                    reason: null,
                };
            }
        }
        if (!hit) return;
        locatedRef.current = true;
        const node = Array.from(document.querySelectorAll<HTMLElement>("[data-lid]")).find(
            (el) => (el.querySelector(".rz-msg")?.textContent || "").trim() === hit!.msg
        );
        const lanternId = node ? Number(node.dataset.lid) : -1;
        openWish({
            id: lanternId,
            v: hit.v,
            msg: hit.msg,
            cat: hit.cat,
            author: hit.author,
            time: hit.time,
            talkKey: hit.id,
            mine: owned,
            approved: hit.approved,
            reason: hit.reason ?? null,
        });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [lid]);

    useEffect(() => {
        locateFromLidRef.current = () => void locateFromLid();
    });
    useEffect(() => {
        void locateFromLid();
    }, [locateFromLid]);

    const BOARD_CACHE_TTL = 20000;
    const albumSeqRef = useRef(0);
    const albumMineLoadedRef = useRef(false);
    const boardCacheRef = useRef<{ at: number; items: AlbumItem[] } | null>(null);

    const reclaimLantern = async () => {
        const tk = modal?.talkKey;
        const gid = modal?.id;
        if (!tk || !modal?.mine || reclaimBusy) return;
        if (!reclaimArm) {
            setReclaimArm(true);
            return;
        }
        setReclaimBusy(true);
        setReclaimErr("");
        try {
            const token = localStorage.getItem("tokenKey");
            const res = await fetch(`${runtimeBaseURL}/api/v1/me/board/${tk}`, {
                method: "DELETE",
                credentials: "same-origin",
                headers: buildAuthHeaders(token, "DELETE"),
            });
            const j = (await res.json()) as { code?: number; message?: string; error?: { message?: string } };
            if (!res.ok || (j?.code !== undefined && j.code !== 200) || j?.error) {
                throw new Error(j?.error?.message || j?.message || "收回失败");
            }
            setAlbumItems((prev) => prev.filter((x) => x.id !== tk));
            setAlbumMine((prev) => prev.filter((x) => x.id !== tk));
            if (allTalksRef.current.length) {
                allTalksRef.current = allTalksRef.current.filter((t) => t.talkKey !== tk && t.id !== tk);
                setTotalPublicCount(allTalksRef.current.length);
            }
            setLanterns((prev) => prev.filter((p) => p.id !== gid));
            closeModal();
        } catch (err) {
            setReclaimBusy(false);
            setReclaimArm(false);
            setReclaimErr(String(err).replace(/^Error:\s*/, "") || "收回失败，请稍后再试");
        }
    };

    const openAlbum = async () => {
        setAlbumOpen(true);
        setAlbumQuery("");
        if (albumTabs === "mine") {
            albumMineLoadedRef.current = true;
            fetchMyAlbum();
        }
        const cached = boardCacheRef.current;
        if (cached && Date.now() - cached.at < BOARD_CACHE_TTL) {
            setAlbumItems(cached.items);
            return;
        }
        const seq = ++albumSeqRef.current;
        try {
            const token = localStorage.getItem("tokenKey");
            const res = await fetch(`${runtimeBaseURL}/api/public/board`, {
                credentials: "same-origin",
                headers: buildAuthHeaders(token, "GET"),
            });
            const j = (await res.json()) as { data?: unknown };
            const arr = Array.isArray(j?.data)
                ? (j.data as Array<{ talkKey?: unknown; v?: unknown; cat?: unknown; author?: unknown; content?: unknown; createTime?: unknown; mine?: unknown; approved?: unknown }>)
                : [];
            if (seq !== albumSeqRef.current) return;
            const items: AlbumItem[] = arr.map((x) => ({
                id: Number(x?.talkKey ?? 0),
                v: [0, 1, 2].includes(Number(x?.v)) ? Number(x.v) : 0,
                cat: CATS.includes(String(x?.cat ?? "")) ? String(x.cat) : catOf(String(x?.content ?? "")),
                author: String(x?.author ?? ""),
                msg: String(x?.content ?? ""),
                time: String(x?.createTime ?? "").slice(0, 16),
                mine: x?.mine === true,
                approved: Number(x?.approved ?? 1),
            }));
            setAlbumItems(items);
            setTotalPublicCount(items.length);
            const talks: Wish[] = arr
                .map((x) => ({
                    id: Number(x?.talkKey ?? 0),
                    v: [0, 1, 2].includes(Number(x?.v)) ? Number(x.v) : 0,
                    cat: CATS.includes(String(x?.cat ?? "")) ? String(x.cat) : catOf(String(x?.content ?? "")),
                    author: String(x?.author ?? ""),
                    msg: String(x?.content ?? ""),
                    time: String(x?.createTime ?? "").slice(0, 16),
                    talkKey: Number(x?.talkKey ?? 0),
                }))
                .filter((t) => t.msg);
            boardCacheRef.current = { at: Date.now(), items };
            if (talks.length >= 4) {
                allTalksRef.current = talks;
                batchPtr.current = lanternCountRef.current || talks.length;
            }
        } catch {
            /* keep existing list */
        }
    };

    const syncPublicBoard = async () => {
        const token = localStorage.getItem("tokenKey");
        const res = await fetch(`${runtimeBaseURL}/api/public/board`, {
            credentials: "same-origin",
            headers: buildAuthHeaders(token, "GET"),
        });
        const j = (await res.json()) as { data?: unknown };
        const arr = Array.isArray(j?.data)
            ? (j.data as Array<{ talkKey?: unknown; v?: unknown; cat?: unknown; author?: unknown; content?: unknown; createTime?: unknown }>)
            : [];
        const items: Wish[] = arr
            .map((x) => ({
                id: Number(x?.talkKey ?? 0),
                v: [0, 1, 2].includes(Number(x?.v)) ? Number(x.v) : -1,
                cat: CATS.includes(String(x?.cat ?? "")) ? String(x.cat) : catOf(String(x?.content ?? "")),
                author: String(x?.author ?? ""),
                msg: String(x?.content ?? "").trim(),
                time: String(x?.createTime ?? "").slice(5, 16),
                talkKey: Number(x?.talkKey ?? 0),
            }))
            .filter((t) => t.msg);
        if (items.length === 0) return;
        if (allTalksRef.current.length === 0) batchPtr.current = lanternCountRef.current;
        allTalksRef.current = items;
        setTotalPublicCount(items.length);
        if (batchPtr.current > items.length) batchPtr.current = items.length;
        boardCacheRef.current = null;
        const live = new Set(items.map((t) => t.msg));
        setLanterns((prev) => {
            if (prev.every((p) => p.id >= USER_LANTERN_BASE || live.has(p.msg))) return prev;
            return prev.map((p, i) => {
                if (p.id >= USER_LANTERN_BASE || live.has(p.msg)) return p;
                const it = items[i % items.length];
                const meta = metaRef.current.find((m) => m.id === p.id);
                if (meta && it.v >= 0) meta.v = it.v;
                return {
                    ...p,
                    msg: it.msg,
                    cat: it.cat || catOf(it.msg),
                    v: it.v >= 0 ? it.v : p.v,
                    author: it.author,
                    time: it.time,
                    talkKey: it.talkKey,
                };
            });
        });
    };

    useLiveRefresh(syncPublicBoard, {
        skip: () => wishOpen || reclaimArm || reclaimBusy,
    });

    const lightFromAlbum = (it: AlbumItem) => {
        const metas = metaRef.current;
        const id = USER_LANTERN_BASE + wishSeq.current++;
        metas.push({
            id,
            v: it.v,
            u: 0.3 + Math.random() * 0.4,
            d: 0.88,
            w: 0.03 + Math.random() * 0.04,
            sway: Math.random() * Math.PI * 2,
            oX: 0,
            oY: 0,
        });
        metaRef.current = metas;
        const wish: Wish = {
            id,
            v: it.v,
            msg: it.msg,
            cat: it.cat,
            author: it.author,
            time: it.time,
            talkKey: it.id,
            mine: it.mine,
            approved: it.approved,
            reason: it.reason ?? null,
        };
        setLanterns((prev) => [...prev, wish]);
        albumResumeRef.current = albumListRef.current?.scrollTop ?? 0;
        setAlbumOpen(false);
        requestAnimationFrame(() => openWish(wish));
    };

    useEffect(() => {
        (window as unknown as { __qaBoard?: { advanceMsg: (id: number) => void } }).__qaBoard = { advanceMsg };
    }, [advanceMsg]);

    const albumSorted = useMemo(() => {
        if (!albumOpen) return [] as typeof albumItems;
        const q = albumQuery.trim().toLowerCase();
        const albumBase = albumTabs === "mine" ? albumMine : albumItems;
        return [...albumBase]
            .filter((it) => albumTabs !== "mine" || it.mine)
            .filter((it) => albumCatFilter.length === 0 || albumCatFilter.includes(it.cat))
            .filter(
                (it) =>
                    q === "" ||
                    it.msg.toLowerCase().includes(q) ||
                    it.author.toLowerCase().includes(q) ||
                    it.cat === q
            )
            .sort((a, b) => {
                if (albumTabs === "mine") return a.time < b.time ? 1 : a.time > b.time ? -1 : b.id - a.id;
                const cmp = a.time < b.time ? -1 : a.time > b.time ? 1 : 0;
                return albumTimeAsc ? cmp || a.id - b.id : -cmp || b.id - a.id;
            });
    }, [albumOpen, albumItems, albumMine, albumTabs, albumCatFilter, albumQuery, albumTimeAsc]);

    useDialogFocus(wishOpen ? (wishDone ? 'wish-done' : 'wish') : noticeOpen ? 'notice' : albumOpen ? 'album' : modal ? 'detail' : '', () => {
        if (wishOpen) { if (!wishBusy) closeWishFlow(); }
        else if (noticeOpen) setNoticeOpen(false);
        else if (albumOpen) setAlbumOpen(false);
        else closeModal();
    });

    const lanternNodes = useMemo(
        () =>
            lanterns.map((ln) => (
                <div
                    key={ln.id}
                    data-lid={ln.id}
                    ref={(el) => {
                        nodesRef.current.set(ln.id, el);
                    }}
                    className={
                        "rz-lantern" +
                        (ln.approved === undefined || ln.approved === 1 ? "" : " rz-unlit")
                    }
                    role="button"
                    tabIndex={0}
                    aria-label={tr("阅读{0}的河灯：{1}", {"0": ln.author || "无名", "1": ln.msg.slice(0, 20)})}
                    onMouseEnter={() => {
                        hoveredIdRef.current = ln.id;
                        nodesRef.current.get(ln.id)?.classList.add("rz-open");
                    }}
                    onMouseLeave={() => {
                        if (hoveredIdRef.current === ln.id) hoveredIdRef.current = null;
                        if (!modal) nodesRef.current.get(ln.id)?.classList.remove("rz-open");
                    }}
                    onFocus={() => {
                        hoveredIdRef.current = ln.id;
                        nodesRef.current.get(ln.id)?.classList.add("rz-open");
                    }}
                    onBlur={() => {
                        if (hoveredIdRef.current === ln.id) hoveredIdRef.current = null;
                        if (!modal) nodesRef.current.get(ln.id)?.classList.remove("rz-open");
                    }}
                    onPointerDown={(e) => {
                        if (e.pointerType === "touch") {
                            lastTouchToggle.current = Date.now();
                            openWish(ln, true);
                        }
                    }}
                    onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") { e.preventDefault(); openWish(ln); }
                    }}
                    onClick={() => {
                        if (Date.now() - lastTouchToggle.current < 500) return;
                        openWish(ln);
                    }}
                >
                    <div
                        className={"rz-sprite" + (ln.v >= 1 ? " rz-oct" : "")}
                        style={ln.v >= 1 ? { width: 130, height: 130, margin: "-65px 0 0 -65px" } : undefined}
                    >
                        <LanternArt variant={ln.v} seed={ln.id} />
                    </div>
                    <div className="rz-bubble">
                        <div className="rz-bubble-top">
                            <span className="rz-seal">{ln.cat}</span>
                            <span className="rz-who">{ln.author || tr("无名")}{ln.time ? ` · ${ln.time}` : ""}</span>
                        </div>
                        <div className="rz-msg">{ln.msg}</div>
                    </div>
                </div>
            )),
        [lanterns, modal]
    );

    return (
        <>
            <SeoHelmet title={tr("留言板")} description={tr("放一盏河灯，留下你的足迹、问候与想说的话。")} url="/guestbook" />
            <div className="rz-root rz-cinematic" data-scene-paused={!!modal || wishOpen || albumOpen || noticeOpen}>
                <img className="rz-landscape" src={riverImage} alt="" aria-hidden loading="eager" decoding="async" />
                <div className="rz-fog rz-fog-far" aria-hidden />
                <div className="rz-fog rz-fog-near" aria-hidden />
                <div className="rz-scene-shade" aria-hidden />
                <canvas ref={canvasRef} className="rz-canvas" aria-hidden />
                <div ref={layerRef} className="rz-lanterns" role="group" aria-label={tr("河面上的留言，选择一盏灯阅读")}>
                    {lanternNodes}
                </div>

                <div className="rz-ui">
                    <header className="rz-topbar">
                        <div className="rz-brand">
                            <span className="rz-live-dot" aria-hidden="true" />
                            <h1>{tr("河灯留言板")}</h1>
                            {boardStatus === "ready" && totalPublicCount > 0 && (
                                <span className="rz-count-pill">{totalPublicCount}</span>
                            )}
                        </div>
                        <div className="rz-top-actions">
                            <button
                                type="button"
                                className={"rz-pill-btn rz-drift-btn" + (riverHeld ? " is-active" : "")}
                                aria-pressed={riverHeld}
                                title={riverHeld ? tr("继续漂流") : tr("暂停漂流以便阅读")}
                                onClick={() => setRiverHeld((v) => !v)}
                            >
                                {riverHeld ? (
                                    <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M8 5v14l11-7z" /></svg>
                                ) : (
                                    <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" /></svg>
                                )}
                                <span>{riverHeld ? tr("继续") : tr("静泊")}</span>
                            </button>
                            <div className="rz-language-control"><LanguageSwitcher /></div>
                            <button className="rz-pill-btn rz-home-btn" type="button" onClick={() => navigate("/")}>
                                {tr("返回博客")}
                            </button>
                        </div>
                    </header>

                    <div className="rz-bottom-bar">
                        <div className="rz-dock">
                            <div className="rz-status" role="status">
                                {boardStatus === "loading" ? (
                                    tr("正在加载河灯…")
                                ) : boardStatus === "error" ? (
                                    <>
                                        {tr("留言加载失败 · 当前为示意河灯")}{" "}
                                        <button type="button" onClick={() => setBoardReload((n) => n + 1)}>{tr("重试")}</button>
                                    </>
                                ) : lanterns.length ? (
                                    tr("悬停定灯 · 点击河灯阅读")
                                ) : (
                                    tr("河上尚无人留灯，愿你是第一位")
                                )}
                            </div>
                            <div className="rz-actions">
                                <button className="rz-album-btn" type="button" onClick={openAlbum}>
                                    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                                        <path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20" />
                                    </svg>
                                    <span>{tr("灯影集")}</span>
                                </button>
                                <button className="rz-wish-btn" type="button" onClick={openWishFlow}>
                                    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                                        <path d="M12 20h9" />
                                        <path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z" />
                                    </svg>
                                    <span>{tr("点一盏河灯")}</span>
                                </button>
                            </div>
                        </div>
                    </div>
                </div>

                {wishOpen && (
                    <div className="rz-modal rz-wish-modal" onClick={closeWishFlow} role="dialog" aria-modal="true" aria-label={tr("点一盏河灯")}>
                        <div className="rz-modal-box rz-wish-box" onClick={(e) => e.stopPropagation()}>
                            <div className="rz-wish-head">
                                <h3 className="rz-wish-title">{wishDone ? tr("灯已入河") : tr("点一盏河灯")}</h3>
                                <button type="button" className="rz-close-icon" aria-label={tr("关闭放灯窗口")} disabled={wishBusy} onClick={closeWishFlow}>
                                    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
                                        <path d="M18 6 6 18M6 6l12 12" />
                                    </svg>
                                </button>
                            </div>

                            {!wishDone ? (
                                <div className="rz-wish-form">
                                    <HoneypotField value={wishTrap} onChange={setWishTrap} />
                                    <div className="rz-wish-field">
                                        <textarea
                                            className="rz-wish-input"
                                            aria-label={tr("想寄出的心愿")}
                                            value={wishText}
                                            onChange={(e) => setWishText(e.target.value.slice(0, 200))}
                                            onKeyDown={(e) => {
                                                if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && wishText.trim() && !wishBusy) {
                                                    e.preventDefault();
                                                    void dropLantern();
                                                }
                                            }}
                                            placeholder={tr("写下你想说的话… (Ctrl + Enter 发送)")}
                                            rows={4}
                                            maxLength={200}
                                            autoFocus
                                        />
                                        <div className="rz-wish-meta-row">
                                            <span className="rz-wish-tip">{tr(CAT_INFO[wishCat]?.desc || "")}</span>
                                            <span className="rz-wish-count">{wishText.length}/200</span>
                                        </div>
                                    </div>

                                    {wishError && <p className="rz-wish-error" role="alert">{wishError}</p>}

                                    <div className="rz-wish-section">
                                        <span className="rz-wish-label">{tr("选灯型")}</span>
                                        <div className="rz-lamp-grid" role="group" aria-label={tr("选择河灯样式")}>
                                            {[0, 1, 2].map((lv) => (
                                                <button
                                                    key={lv}
                                                    type="button"
                                                    className={"rz-lamp-card" + (wishV === lv ? " sel" : "")}
                                                    aria-pressed={wishV === lv}
                                                    onClick={() => setWishV(lv)}
                                                >
                                                    <LanternArt variant={lv} />
                                                    <span>{tr(LAMP_NAMES[lv])}</span>
                                                </button>
                                            ))}
                                        </div>
                                    </div>

                                    <div className="rz-wish-section">
                                        <span className="rz-wish-label">{tr("选印章")}</span>
                                        <div className="rz-cat-grid" role="group" aria-label={tr("选择印章")}>
                                            {CATS.map((c) => (
                                                <button
                                                    key={c}
                                                    type="button"
                                                    className={"rz-cat-card" + (wishCat === c ? " sel" : "")}
                                                    aria-pressed={wishCat === c}
                                                    onClick={() => setWishCat(c)}
                                                >
                                                    <span className="rz-seal rz-cat-seal">{c}</span>
                                                    <span className="rz-cat-label">{tr(CAT_INFO[c].name)}</span>
                                                </button>
                                            ))}
                                        </div>
                                    </div>

                                    <div className="rz-wish-author-row">
                                        <input
                                            className="rz-wish-author"
                                            aria-label={tr("留名")}
                                            value={wishAuthor}
                                            onChange={(e) => setWishAuthor(e.target.value.slice(0, 20))}
                                            placeholder={tr("留名（留空即匿名）")}
                                            maxLength={20}
                                        />
                                        <button
                                            type="button"
                                            className={"rz-wish-anon" + (wishAuthor.trim() === "" ? " on" : "")}
                                            onClick={() => setWishAuthor("")}
                                            title={tr("匿名放灯：清空留名，归入无名")}
                                        >
                                            {tr("匿名")}
                                        </button>
                                    </div>

                                    <div className="rz-wish-foot">
                                        <button type="button" className="rz-btn-ghost" disabled={wishBusy} onClick={closeWishFlow}>
                                            {tr("取消")}
                                        </button>
                                        <button
                                            type="button"
                                            className="rz-btn-primary"
                                            disabled={!wishText.trim() || wishBusy}
                                            onClick={dropLantern}
                                        >
                                            {wishBusy ? tr("放下中…") : tr("放下河灯")}
                                        </button>
                                    </div>
                                </div>
                            ) : (
                                <div className="rz-wish-done">
                                    <div className="rz-wish-done-lamp">
                                        <LanternArt variant={wishV} seed={99} />
                                    </div>
                                    {wishPending ? (
                                        <p className="rz-wish-sub">
                                            {tr("留言已提交审核，通过后将在河面公开点亮。可在灯影集「我的河灯」查看状态或收回。")}
                                        </p>
                                    ) : (
                                        <p className="rz-wish-sub">{tr("你的河灯已经顺流漂向河心了。")}</p>
                                    )}
                                    <div className="rz-wish-foot">
                                        <button type="button" className="rz-btn-ghost" onClick={closeWishFlow}>
                                            {tr("完成")}
                                        </button>
                                        <button
                                            type="button"
                                            className="rz-btn-primary"
                                            onClick={() => {
                                                const w = lastDroppedWish.current;
                                                closeWishFlow();
                                                if (!w) return;
                                                const metas = metaRef.current;
                                                const id = USER_LANTERN_BASE + wishSeq.current++;
                                                metas.push({
                                                    id,
                                                    v: w.v,
                                                    u: 0.3 + Math.random() * 0.4,
                                                    d: 0.88,
                                                    w: 0.03 + Math.random() * 0.04,
                                                    sway: Math.random() * Math.PI * 2,
                                                    oX: 0,
                                                    oY: 0,
                                                });
                                                metaRef.current = metas;
                                                const again: Wish = { ...w, id };
                                                setLanterns((prev) => [...prev, again]);
                                                requestAnimationFrame(() => openWish(again));
                                            }}
                                        >
                                            {tr("再看一眼")}
                                        </button>
                                    </div>
                                </div>
                            )}
                        </div>
                    </div>
                )}

                <LoginNoticeModal
                    open={noticeOpen}
                    onClose={() => setNoticeOpen(false)}
                    onLogin={() => navigate("/login")}
                />
                <AlbumModal
                    open={albumOpen}
                    onClose={() => setAlbumOpen(false)}
                    albumQuery={albumQuery}
                    onQueryChange={setAlbumQuery}
                    albumTabs={albumTabs}
                    albumTimeAsc={albumTimeAsc}
                    onSelectAllTab={() => setAlbumTabs("all")}
                    onSelectMineTab={() => {
                        setAlbumTabs("mine");
                        if (!albumMineLoadedRef.current) {
                            albumMineLoadedRef.current = true;
                            fetchMyAlbum();
                        }
                    }}
                    onToggleSort={() => setAlbumTimeAsc((a) => !a)}
                    albumCatFilter={albumCatFilter}
                    onToggleCat={(c) =>
                        setAlbumCatFilter((prev) =>
                            prev.includes(c) ? prev.filter((x) => x !== c) : [...prev, c]
                        )
                    }
                    onClearCats={() => setAlbumCatFilter([])}
                    albumListRef={albumListRef}
                    albumSorted={albumSorted}
                    totalCount={albumTabs === "mine" ? albumMine.length : albumItems.length || totalPublicCount}
                    onLightFromAlbum={lightFromAlbum}
                />
                <div className="rz-veg" />
                <WishDetailModal
                    modal={modal}
                    reclaimArm={reclaimArm}
                    reclaimBusy={reclaimBusy}
                    reclaimErr={reclaimErr}
                    canNavigate={browsePool.length > 1}
                    onPrev={() => stepDetail(-1)}
                    onNext={() => stepDetail(1)}
                    onDismiss={dismissModal}
                    onClose={closeModal}
                    onReclaim={reclaimLantern}
                />
                {!ready && (
                    <div className="rz-boot">
                        <div className="rz-boot-glow" />
                        <p>{tr("河灯将明 · 稍候")}</p>
                    </div>
                )}
            </div>
            <Suspense fallback={null}><Live2dAgent /></Suspense>
        </>
    );
}
