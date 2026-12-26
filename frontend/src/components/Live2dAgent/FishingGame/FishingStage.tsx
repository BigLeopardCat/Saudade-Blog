import {useCallback, useEffect, useRef, useState} from 'react';
import {readLocale, t, useLocale} from '../../../i18n';
import {resolveApiAssetUrl} from '../../../utils/runtimeApi';
import {CatchSvgIcon, drawCatchGraphic} from './CatchArt';
import {
    type LeaderboardEntry,
    type LeaderboardSort,
    fetchFishingLeaderboard,
    fetchMyFishingStats,
    getAuthToken,
    settleServerReel,
    startServerCast,
} from './api';
import {
    CATCH_BY_ID,
    CATCH_CATALOG,
    DAILY_BAIT_REFRESH,
    FISH_IDS,
    MAX_BAIT_CAP,
    type CatchId,
    type CatchItem,
    type CatchOutcome,
    type Direction,
    EN_STALK_LINES,
    type FishId,
    type FishingStateData,
    RARITY_META,
    STALK_LINES,
    getCatchItemById,
    loadGuestFishingState,
    pickLine,
    rollCatch,
    rollDirectionSequence,
    saveGuestFishingState,
    settleLocalCatch,
} from './catalog';
import {
    type DredgeWheelState,
    advanceDredgeWheel,
    createDredgeWheel,
    drawDredgeWheel,
    evaluateDredgeTap,
} from './dredgeRing';
import {playFishingSfx} from './sound';
import './FishingStage.css';

type Phase = 'aim' | 'waiting' | 'biting' | 'pouncing' | 'result';
type CatPose = 'idle' | 'stalk' | 'alert' | 'pounce' | 'catch' | 'miss' | 'crab_cry' | 'disgust';

interface Particle {
    x: number;
    y: number;
    vx: number;
    vy: number;
    size: number;
    alpha: number;
    life: number;
    maxLife: number;
    color: string;
    kind: 'drop' | 'sparkle' | 'ring';
}

interface FlyingDropFish {
    item: CatchItem;
    originX: number;
    originY: number;
    bounceX: number;
    bounceY: number;
    targetX: number;
    targetY: number;
    startAt: number;
    dropDuration: number;
    flyDuration: number;
    lastTrailAt: number;
}

interface FloatingBadge {
    x: number;
    y: number;
    text: string;
    color: string;
    startAt: number;
    duration: number;
}

interface BgFish {
    x: number;
    yOffset: number;
    speed: number;
    size: number;
    dir: 1 | -1;
    phase: number;
}

interface DredgeUiState {
    totalRings: number;
    activeRing: number;
    windowMs: number;
    errorTick: number;
    feedback: 'hit' | 'perfect' | 'miss' | null;
}

type DrawerTab = 'bag' | 'cat' | 'dex' | 'leaderboard';

interface ActiveResultBanner {
    item: CatchItem;
    outcome: CatchOutcome;
    recoveredIds: FishId[];
}

interface FishingStageProps {
    onClose: () => void;
}

const BASE_SPRITE_URLS = {
    idle: '/mascot-fishing/idle.webp',
    stalk: '/mascot-fishing/stalk.webp',
    pounce: '/mascot-fishing/pounce.webp',
    miss: '/mascot-fishing/miss.webp',
    crab_cry: '/mascot-fishing/crab_cry.webp',
    disgust: '/mascot-fishing/disgust.webp',
} as const;

const FISH_CATCH_SPRITE_URLS: Record<FishId, string> = {
    sardine: '/mascot-fishing/catch.webp',
    mackerel: '/mascot-fishing/catch_mackerel.webp',
    salmon: '/mascot-fishing/catch_salmon.webp',
    koi: '/mascot-fishing/catch_koi.webp',
    golden_tuna: '/mascot-fishing/catch_golden_tuna.webp',
};

const WATER_HEIGHT_DESKTOP = 158;
const WATER_HEIGHT_MOBILE = 132;
const POUNCE_DURATION_MS = 1040;
const SNATCH_T = 0.52;
const RESULT_AUTO_RESET_MS = 2900;
const CRAB_RESULT_AUTO_RESET_MS = 4400;
const DEFAULT_AVATAR_URL = '/default-avatar.png';
const BAG_BADGE_ROW_GAP = 30;
const DREDGE_CANVAS_SIZE = 228;

function isDarkTheme(): boolean {
    if (typeof document === 'undefined') return false;
    return (
        document.documentElement.classList.contains('frontDark') ||
        document.body.classList.contains('frontDark') ||
        Boolean((window as Window & {__darkMode?: boolean}).__darkMode)
    );
}

function quadBezier(p0: number, p1: number, p2: number, u: number): number {
    const inv = 1 - u;
    return inv * inv * p0 + 2 * inv * u * p1 + u * u * p2;
}

function getPierMetrics(w: number, h: number) {
    const isMobile = w <= 640;
    const waterH = isMobile ? WATER_HEIGHT_MOBILE : WATER_HEIGHT_DESKTOP;
    const waterTop = h - waterH;
    // Extended +30% wooden pier with open fishable water directly underneath!
    const pierWidth = isMobile ? Math.min(238, w * 0.56) : Math.min(455, Math.max(305, w * 0.37));
    const pierDeckY = waterTop - 22;
    const benchX = Math.max(82, Math.min(pierWidth * 0.44, 190));
    // Calibrated to idle.webp seated hip height (~26% from sprite bottom: 48px desktop / 37px mobile)
    const benchSeatY = pierDeckY - (isMobile ? 37 : 48);
    const benchW = isMobile ? 68 : 88;
    return {isMobile, waterH, waterTop, pierWidth, pierDeckY, benchX, benchSeatY, benchW};
}

function drawWoodenPierAndBench(
    ctx: CanvasRenderingContext2D,
    pierWidth: number,
    pierDeckY: number,
    benchX: number,
    benchSeatY: number,
    benchW: number,
    waterTop: number,
    h: number,
    dark: boolean,
): void {
    ctx.save();

    // Wooden pilings reaching into the water (spaced nicely so underwater area stays open & fishable)
    const pilings = [28, pierWidth * 0.36, pierWidth * 0.7, pierWidth - 20];
    for (const px of pilings) {
        ctx.fillStyle = dark ? '#4b372c' : '#7a5236';
        ctx.fillRect(px - 6.5, pierDeckY + 8, 13, h - pierDeckY);
        // Waterline reflection shadow
        ctx.fillStyle = 'rgba(0,0,0,0.22)';
        ctx.fillRect(px - 6.5, waterTop - 2, 13, 18);
        if (px === pilings[pilings.length - 1]) {
            ctx.fillStyle = dark ? '#6e5240' : '#9c6b49';
            ctx.beginPath();
            ctx.roundRect(px - 8.5, pierDeckY - 14, 17, 25, 4);
            ctx.fill();
            ctx.strokeStyle = dark ? '#32231b' : '#573923';
            ctx.lineWidth = 1.5;
            ctx.stroke();
        }
    }

    // Wooden pier bench calibrated flush under Lingyue's sitting hips
    const benchLeft = benchX - benchW / 2;
    const legH = Math.max(12, pierDeckY - benchSeatY - 7);
    // Bench legs
    ctx.fillStyle = dark ? '#563e30' : '#85583a';
    ctx.fillRect(benchLeft + 10, benchSeatY + 7, 8, legH);
    ctx.fillRect(benchLeft + benchW - 18, benchSeatY + 7, 8, legH);
    // Horizontal brace
    ctx.fillStyle = dark ? '#4a3529' : '#734b31';
    ctx.fillRect(benchLeft + 14, benchSeatY + Math.round(legH * 0.56), benchW - 28, 5);
    // Bench top plank
    ctx.fillStyle = dark ? '#8b6852' : '#d6a478';
    ctx.strokeStyle = dark ? '#38271e' : '#6c472c';
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.roundRect(benchLeft, benchSeatY, benchW, 9, 3);
    ctx.fill();
    ctx.stroke();
    // Subtle bench top highlight
    ctx.strokeStyle = dark ? 'rgba(255,228,200,0.2)' : 'rgba(255,246,232,0.55)';
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.moveTo(benchLeft + 3, benchSeatY + 1.5);
    ctx.lineTo(benchLeft + benchW - 3, benchSeatY + 1.5);
    ctx.stroke();

    // Horizontal support beam under deck
    ctx.fillStyle = dark ? '#563e31' : '#85583a';
    ctx.fillRect(0, pierDeckY + 7, pierWidth - 4, 10);

    // Main wooden pier deck planks
    const deckGrad = ctx.createLinearGradient(0, pierDeckY - 4, 0, pierDeckY + 11);
    if (dark) {
        deckGrad.addColorStop(0, '#80604c');
        deckGrad.addColorStop(1, '#5d4335');
    } else {
        deckGrad.addColorStop(0, '#cf9d72');
        deckGrad.addColorStop(1, '#a6744c');
    }
    ctx.fillStyle = deckGrad;
    ctx.beginPath();
    ctx.roundRect(-8, pierDeckY - 3, pierWidth + 10, 14, [0, 6, 6, 0]);
    ctx.fill();
    ctx.strokeStyle = dark ? '#36261d' : '#6c472c';
    ctx.lineWidth = 1.6;
    ctx.stroke();

    // Plank seams
    ctx.strokeStyle = dark ? 'rgba(30,20,14,0.45)' : 'rgba(92,58,34,0.35)';
    ctx.lineWidth = 1.2;
    for (let x = 28; x < pierWidth - 10; x += 28) {
        ctx.beginPath();
        ctx.moveTo(x, pierDeckY - 2);
        ctx.lineTo(x - 4, pierDeckY + 10);
        ctx.stroke();
    }

    // Subtle top edge highlight
    ctx.strokeStyle = dark ? 'rgba(255,228,200,0.16)' : 'rgba(255,244,228,0.45)';
    ctx.lineWidth = 1.4;
    ctx.beginPath();
    ctx.moveTo(0, pierDeckY - 1.5);
    ctx.lineTo(pierWidth - 4, pierDeckY - 1.5);
    ctx.stroke();

    ctx.restore();
}

export default function FishingStage({onClose}: FishingStageProps) {
    useLocale();
    const isEn = readLocale() === 'en';
    const token = getAuthToken();
    const isLoggedIn = Boolean(token);

    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const dredgeCanvasRef = useRef<HTMLCanvasElement | null>(null);
    const catRef = useRef<HTMLDivElement | null>(null);
    const bagPillRef = useRef<HTMLButtonElement | null>(null);
    const qteTimerRef = useRef<HTMLSpanElement | null>(null);

    const [dark, setDark] = useState(isDarkTheme);
    const [phase, setPhase] = useState<Phase>('aim');
    const [catPose, setCatPose] = useState<CatPose>('idle');
    const [caughtFishId, setCaughtFishId] = useState<FishId>('sardine');
    const [speech, setSpeech] = useState<string>(() => pickLine(isEn ? EN_STALK_LINES.aim : STALK_LINES.aim));
    const [stats, setStats] = useState<FishingStateData>(() =>
        isLoggedIn
            ? {
                  inventoryTotal: 0,
                  stolenTotal: 0,
                  lifetimeStolen: 0,
                  crabPinches: 0,
                  trashTotal: 0,
                  inventoryCounts: {},
                  stolenCounts: {},
                  discoveredIds: [],
                  baitCount: DAILY_BAIT_REFRESH,
                  baitCap: MAX_BAIT_CAP,
              }
            : loadGuestFishingState(),
    );
    const [dredgeUi, setDredgeUi] = useState<DredgeUiState | null>(null);
    const [drawerOpen, setDrawerOpen] = useState(false);
    const [drawerTab, setDrawerTab] = useState<DrawerTab>('dex');
    const [lbSort, setLbSort] = useState<LeaderboardSort>('inventory');
    const [lbItems, setLbItems] = useState<LeaderboardEntry[]>([]);
    const [lbLoading, setLbLoading] = useState(false);
    const [lbError, setLbError] = useState('');
    const [muted, setMuted] = useState(false);
    const [resultBanner, setResultBanner] = useState<ActiveResultBanner | null>(null);
    const [settlingUi, setSettlingUi] = useState(false);
    const [bagPulseTick, setBagPulseTick] = useState(0);

    // Preload all base + per-fish catch sprites
    useEffect(() => {
        [...Object.values(BASE_SPRITE_URLS), ...Object.values(FISH_CATCH_SPRITE_URLS)].forEach(url => {
            const img = new Image();
            img.src = url;
        });
    }, []);

    // Load authenticated user's persisted stats + listen for agent bait grants
    const refreshServerStats = useCallback(() => {
        if (!token) return;
        void fetchMyFishingStats(token)
            .then(data => setStats(data))
            .catch(() => {});
    }, [token]);

    useEffect(() => {
        refreshServerStats();
        const onBaitUpdated = () => refreshServerStats();
        window.addEventListener('saudade-fishing-bait-updated', onBaitUpdated);
        return () => window.removeEventListener('saudade-fishing-bait-updated', onBaitUpdated);
    }, [refreshServerStats]);

    // Fetch public leaderboard only when Leaderboard tab is open
    useEffect(() => {
        if (!drawerOpen || drawerTab !== 'leaderboard') return;
        let cancelled = false;
        const load = async () => {
            setLbLoading(true);
            setLbError('');
            try {
                const items = await fetchFishingLeaderboard(lbSort);
                if (!cancelled) setLbItems(items);
            } catch (err) {
                if (!cancelled) setLbError(err instanceof Error ? err.message : '加载失败');
            } finally {
                if (!cancelled) setLbLoading(false);
            }
        };
        void load();
        return () => {
            cancelled = true;
        };
    }, [drawerOpen, drawerTab, lbSort]);

    useEffect(() => {
        const update = () => setDark(isDarkTheme());
        window.addEventListener('darkmode-change', update);
        return () => window.removeEventListener('darkmode-change', update);
    }, []);

    // Plan A handoff: hide Live2D canvas while fishing, restore on exit
    useEffect(() => {
        document.body.classList.add('saudade-fishing-active');
        const onEsc = (ev: KeyboardEvent) => {
            if (ev.key === 'Escape') {
                ev.preventDefault();
                onClose();
            }
        };
        window.addEventListener('keydown', onEsc);
        return () => {
            document.body.classList.remove('saudade-fishing-active');
            window.removeEventListener('keydown', onEsc);
        };
    }, [onClose]);

    const statsRef = useRef(stats);
    useEffect(() => {
        statsRef.current = stats;
    }, [stats]);

    const dredgeWheelRef = useRef<DredgeWheelState | null>(null);

    const simRef = useRef({
        phase: 'aim' as Phase,
        dark: isDarkTheme(),
        muted: false,
        castingBusy: false,
        settlingBusy: false,
        pointerX: typeof window !== 'undefined' ? window.innerWidth * 0.56 : 700,
        pointerY: typeof window !== 'undefined' ? window.innerHeight * 0.72 : 540,
        // Graceful full-size rod that follows pointer smoothly before cast and locks after cast!
        rodBaseX: typeof window !== 'undefined' ? window.innerWidth * 0.64 : 800,
        lockedRodBaseX: typeof window !== 'undefined' ? window.innerWidth * 0.64 : 800,
        rodAngle: -1.96,
        lockedRodAngle: -1.96,
        lineSwing: 0,
        lineSwingVel: 0,
        lastPointerX: typeof window !== 'undefined' ? window.innerWidth * 0.56 : 700,
        // Bobber
        bobberX: typeof window !== 'undefined' ? window.innerWidth * 0.56 : 700,
        bobberY: typeof window !== 'undefined' ? window.innerHeight - 84 : 620,
        biteAt: 0,
        biteDeadline: 0,
        // Active challenge
        activeCastId: '' as string,
        pendingSequence: [] as Direction[],
        pendingQteWindowMs: 6500,
        biteStartedAt: 0,
        localRolledItem: null as CatchItem | null,
        // Pounce & Settlement animation (2-segment exact collision arc!)
        pounceStartAt: 0,
        snatchedTriggered: false,
        resultUntil: 0,
        currentCatch: null as CatchItem | null,
        currentOutcome: 'stolen' as CatchOutcome,
        currentRecoveredIds: [] as FishId[],
        // Cat coordinates (sits on bench in idle, stalks/lands on wooden pier)
        catX: 150,
        catY: typeof window !== 'undefined' ? window.innerHeight - 180 : 520,
        catStartX: 150,
        catStartY: typeof window !== 'undefined' ? window.innerHeight - 180 : 520,
        catTargetX: 240,
        catTargetY: typeof window !== 'undefined' ? window.innerHeight - 180 : 520,
        catFlip: 1 as 1 | -1,
        catRot: 0,
        fishApexX: 460,
        fishApexY: 260,
        escapedFishActive: false,
        escapedFishStartAt: 0,
        trashActive: false,
        trashX: 0,
        trashY: 0,
        trashVx: 0,
        trashVy: 0,
        trashRot: 0,
        crabBurst: null as {x: number; y: number; startAt: number} | null,
        flyingDrops: [] as FlyingDropFish[],
        floatingBadges: [] as FloatingBadge[],
        particles: [] as Particle[],
        bgFish: Array.from({length: 7}, (_, idx): BgFish => ({
            x: (idx + 1) * 165,
            yOffset: 42 + (idx % 3) * 30,
            speed: 0.45 + (idx % 4) * 0.2,
            size: 14 + (idx % 3) * 5,
            dir: idx % 2 === 0 ? 1 : -1,
            phase: idx * 1.4,
        })),
    });

    useEffect(() => {
        simRef.current.dark = dark;
    }, [dark]);

    useEffect(() => {
        simRef.current.muted = muted;
    }, [muted]);

    const spawnParticles = useCallback(
        (x: number, y: number, kind: Particle['kind'], count: number, color: string) => {
            const list = simRef.current.particles;
            for (let i = 0; i < count; i++) {
                if (kind === 'ring') {
                    list.push({
                        x, y, vx: 0, vy: 0, size: 10 + i * 8,
                        alpha: 0.78, life: 0, maxLife: 0.65 + i * 0.14, color, kind,
                    });
                } else {
                    const angle = (Math.PI * 2 * i) / count + (Math.random() - 0.5) * 0.6;
                    const speed = kind === 'sparkle' ? 2.4 + Math.random() * 4.5 : 1.5 + Math.random() * 3.8;
                    list.push({
                        x,
                        y,
                        vx: Math.cos(angle) * speed,
                        vy: Math.sin(angle) * speed - (kind === 'drop' ? 3.2 : 1.4),
                        size: kind === 'sparkle' ? 3.5 + Math.random() * 3.5 : 2.5 + Math.random() * 2.5,
                        alpha: 1,
                        life: 0,
                        maxLife: 0.45 + Math.random() * 0.45,
                        color,
                        kind,
                    });
                }
            }
            if (list.length > 160) list.splice(0, list.length - 160);
        },
        [],
    );

    const getBagTarget = useCallback((w: number) => {
        const rect = bagPillRef.current?.getBoundingClientRect();
        if (rect && rect.width > 0) {
            return {x: rect.left + rect.width * 0.5, y: rect.top + rect.height * 0.5};
        }
        return {x: Math.max(w - 280, w * 0.66), y: 34};
    }, []);

    const pushBagFloatingBadge = useCallback(
        (text: string, color: string, now: number, targetX: number, targetY: number) => {
            const list = simRef.current.floatingBadges;
            const baseY = targetY + 30;
            // Cascade existing active badges downward so multi-fish crab drops NEVER overlap!
            const sorted = [...list].sort((a, b) => a.y - b.y);
            let minY = baseY + BAG_BADGE_ROW_GAP;
            for (const existing of sorted) {
                if (existing.y < minY) {
                    existing.y = minY;
                }
                minY = existing.y + BAG_BADGE_ROW_GAP;
            }
            list.push({
                x: targetX,
                y: baseY,
                text,
                color,
                startAt: now,
                duration: 1850,
            });
            if (list.length > 8) list.splice(0, list.length - 8);
        },
        [],
    );

    const resetToAim = useCallback(
        (customSpeech?: string) => {
            const s = simRef.current;
            s.phase = 'aim';
            s.currentCatch = null;
            s.localRolledItem = null;
            s.activeCastId = '';
            s.trashActive = false;
            s.escapedFishActive = false;
            s.settlingBusy = false;
            s.castingBusy = false;
            dredgeWheelRef.current = null;
            setSettlingUi(false);
            setDredgeUi(null);
            setPhase('aim');
            setCatPose('idle');
            setResultBanner(null);
            setSpeech(customSpeech ?? pickLine(isEn ? EN_STALK_LINES.aim : STALK_LINES.aim));
        },
        [isEn],
    );

    const launchPounceSequence = useCallback(
        (item: CatchItem, outcome: CatchOutcome, recoveredIds: FishId[], nextStats: FishingStateData) => {
            const s = simRef.current;
            const now = performance.now();
            const w = window.innerWidth;
            const h = window.innerHeight;
            const {waterTop, pierWidth, pierDeckY} = getPierMetrics(w, h);

            s.currentCatch = item;
            s.currentOutcome = outcome;
            s.currentRecoveredIds = recoveredIds;
            s.phase = 'pouncing';
            s.pounceStartAt = now;
            s.snatchedTriggered = false;
            s.escapedFishActive = false;
            s.trashActive = false;

            // Fish leaps high right above the bobber (works both out in open water AND under the pier!)
            s.fishApexX = Math.max(88, Math.min(w - 96, s.bobberX * 0.85 + s.catX * 0.15));
            s.fishApexY = Math.max(135, waterTop - Math.min(220, h * 0.28));

            s.catStartX = s.catX;
            s.catStartY = s.catY;
            // Land cleanly back on the wooden pier deck (never standing on water!)
            s.catTargetX = Math.max(82, Math.min(pierWidth - 44, s.fishApexX));
            s.catTargetY = pierDeckY;
            s.catFlip = s.fishApexX >= s.catStartX ? 1 : -1;

            dredgeWheelRef.current = null;
            setDredgeUi(null);
            setPhase('pouncing');
            setCatPose('pounce');
            setSpeech(isEn ? 'POUNCE!!' : '看本喵从栈桥飞扑拦截！！');
            spawnParticles(s.bobberX, s.bobberY, 'drop', 14, s.dark ? '#89d4ff' : '#d2f1ff');
            playFishingSfx('pounce', s.muted);

            statsRef.current = nextStats;
        },
        [isEn, spawnParticles],
    );

    const commitReelSuccess = useCallback(async () => {
        const s = simRef.current;
        if (s.phase !== 'biting' || s.settlingBusy) return;
        s.settlingBusy = true;
        setSettlingUi(true);

        if (token && s.activeCastId) {
            try {
                const settled = await settleServerReel(token, s.activeCastId, s.pendingSequence);
                const item = getCatchItemById(settled.catchId);
                launchPounceSequence(item, settled.outcome, settled.recoveredIds, settled.stats);
            } catch (err) {
                playFishingSfx('miss', s.muted);
                const msg =
                    err instanceof Error && err.message && !/failed to fetch/i.test(err.message)
                        ? err.message
                        : isEn
                          ? 'Network hiccup—try casting again, nya~'
                          : '网络抖了一下，鱼溜走啦，再抛一竿喵～';
                resetToAim(msg);
            } finally {
                s.settlingBusy = false;
                setSettlingUi(false);
            }
            return;
        }

        const item = s.localRolledItem ?? rollCatch(Math.random, statsRef.current.stolenTotal);
        const local = settleLocalCatch(statsRef.current, item);
        saveGuestFishingState(local.nextState);
        s.settlingBusy = false;
        setSettlingUi(false);
        launchPounceSequence(local.item, local.outcome, local.recoveredIds, local.nextState);
    }, [isEn, launchPounceSequence, resetToAim, token]);

    const handleDredgeTap = useCallback(() => {
        const s = simRef.current;
        const wheel = dredgeWheelRef.current;
        if (s.phase !== 'biting' || !wheel || s.settlingBusy) return;

        const now = performance.now();
        const result = evaluateDredgeTap(wheel, now);
        if (result.kind === 'ignored') return;

        if (result.kind === 'miss') {
            s.biteDeadline = Math.max(now, s.biteDeadline - result.penaltyMs);
            playFishingSfx('qte_err', s.muted);
            setDredgeUi(prev =>
                prev
                    ? {
                          ...prev,
                          errorTick: prev.errorTick + 1,
                          feedback: 'miss',
                      }
                    : prev,
            );
            return;
        }

        // Hit green or golden perfect zone -> advance inward into next concentric ring!
        if (result.bonusMs > 0) {
            const maxDeadline = s.biteStartedAt + s.pendingQteWindowMs;
            s.biteDeadline = Math.min(maxDeadline, s.biteDeadline + result.bonusMs);
        }
        playFishingSfx('qte_step', s.muted, Math.max(0, result.nextRing - 1));
        spawnParticles(
            s.bobberX,
            s.bobberY,
            result.kind === 'perfect' ? 'sparkle' : 'drop',
            result.kind === 'perfect' ? 12 : 7,
            result.kind === 'perfect' ? '#fbbf24' : s.dark ? '#6ee7b7' : '#34d399',
        );
        setDredgeUi(prev =>
            prev
                ? {
                      ...prev,
                      activeRing: result.nextRing,
                      feedback: result.kind,
                  }
                : prev,
        );
        if (result.completed) {
            void commitReelSuccess();
        }
    }, [commitReelSuccess, spawnParticles]);

    const handleBegForBait = useCallback(() => {
        onClose();
        window.dispatchEvent(
            new CustomEvent('saudade-chat-prompt', {
                detail: {
                    message: isEn
                        ? 'Lingyue, I ran out of fishing bait! Could you spare me a few baits so I can keep fishing?'
                        : '泠月喵，我今天的鱼饵用光啦，能不能赏我几个鱼饵继续钓鱼呀～',
                    autoSend: false,
                },
            }),
        );
    }, [isEn, onClose]);

    const handleCast = useCallback(
        async (clientX: number, clientY: number) => {
            if (drawerOpen) {
                setDrawerOpen(false);
                return;
            }
            const s = simRef.current;
            if (s.castingBusy) return;
            if (s.phase !== 'aim' && s.phase !== 'result') return;

            if (statsRef.current.baitCount <= 0) {
                setSpeech(
                    isEn
                        ? 'Out of bait! Ask me in chat if you want extra bait, nya~'
                        : '鱼饵用光啦！去对话框向本喵撒娇说不定会赏你几个哦～',
                );
                playFishingSfx('miss', s.muted);
                return;
            }

            const w = window.innerWidth;
            const h = window.innerHeight;
            const {waterTop} = getPierMetrics(w, h);
            // Fishable EVERYWHERE in the water, including directly underneath the wooden pier!
            const targetX = Math.max(46, Math.min(w - 48, clientX));
            const targetY = Math.max(waterTop + 26, Math.min(h - 26, Math.max(clientY, waterTop + 36)));

            s.castingBusy = true;
            try {
                let waitMs = 1800 + Math.random() * 5400;
                let sequence: Direction[];
                let qteWindowMs: number;
                let castId = '';

                if (token) {
                    const challenge = await startServerCast(token);
                    castId = challenge.castId;
                    waitMs = challenge.waitMs;
                    sequence = challenge.sequence;
                    qteWindowMs = challenge.qteWindowMs;
                    s.localRolledItem = null;
                    setStats(prev => ({
                        ...prev,
                        baitCount: challenge.baitCount,
                        baitCap: challenge.baitCap,
                    }));
                } else {
                    const nextBait = Math.max(0, statsRef.current.baitCount - 1);
                    const nextGuest: FishingStateData = {...statsRef.current, baitCount: nextBait};
                    statsRef.current = nextGuest;
                    setStats(nextGuest);
                    saveGuestFishingState(nextGuest);

                    const rolled = rollCatch(Math.random, statsRef.current.stolenTotal);
                    s.localRolledItem = rolled;
                    sequence = rollDirectionSequence(rolled.qteLength);
                    qteWindowMs = rolled.qteWindowMs;
                }

                const now = performance.now();
                s.bobberX = targetX;
                s.bobberY = targetY;
                // Lock BOTH rod base and angle on cast so moving the mouse never drags or stretches the rod!
                s.lockedRodBaseX = s.rodBaseX;
                s.lockedRodAngle = s.rodAngle;
                s.activeCastId = castId;
                s.pendingSequence = sequence;
                s.pendingQteWindowMs = qteWindowMs;
                s.biteAt = now + waitMs;
                s.biteDeadline = 0;
                s.phase = 'waiting';
                s.trashActive = false;
                s.escapedFishActive = false;
                s.currentCatch = null;

                setResultBanner(null);
                dredgeWheelRef.current = null;
                setDredgeUi(null);
                setPhase('waiting');
                setCatPose('stalk');
                setSpeech(pickLine(isEn ? EN_STALK_LINES.waiting : STALK_LINES.waiting));
                spawnParticles(targetX, targetY, 'ring', 2, s.dark ? '#8cd6ff' : '#ffffff');
                spawnParticles(targetX, targetY, 'drop', 8, s.dark ? '#7cc5f5' : '#bfe8ff');
                playFishingSfx('cast', s.muted);
            } catch (err) {
                const msg =
                    err instanceof Error && err.message && !/failed to fetch/i.test(err.message)
                        ? err.message
                        : isEn
                          ? 'Network hiccup—try casting again, nya~'
                          : '网络有点抖，刚刚没抛出去，再点一次水面喵～';
                setSpeech(msg);
                playFishingSfx('miss', s.muted);
            } finally {
                s.castingBusy = false;
            }
        },
        [drawerOpen, isEn, spawnParticles, token],
    );

    // Keyboard controls
    useEffect(() => {
        const onKey = (ev: KeyboardEvent) => {
            const s = simRef.current;
            if (s.phase === 'biting') {
                if (ev.code === 'Space' || ev.code === 'Enter') {
                    ev.preventDefault();
                    handleDredgeTap();
                    return;
                }
            } else if (ev.code === 'Space' && (s.phase === 'aim' || s.phase === 'result')) {
                ev.preventDefault();
                void handleCast(s.pointerX, s.pointerY);
            }
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, [handleCast, handleDredgeTap]);

    // Main 60fps Canvas + Sprite + QTE Progress Bar loop
    useEffect(() => {
        let rafId = 0;
        let lastTime = performance.now();

        const syncSize = () => {
            const canvas = canvasRef.current;
            if (!canvas) return;
            const dpr = Math.min(window.devicePixelRatio || 1, 2);
            const w = window.innerWidth;
            const h = window.innerHeight;
            if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
                canvas.width = Math.floor(w * dpr);
                canvas.height = Math.floor(h * dpr);
            }
            const {pierWidth, pierDeckY, benchX} = getPierMetrics(w, h);
            const s = simRef.current;
            if (s.phase === 'aim') {
                s.catX = benchX;
                s.catY = pierDeckY;
            } else if (s.phase === 'waiting' || s.phase === 'biting') {
                s.catY = pierDeckY;
                s.catX = Math.min(s.catX, pierWidth - 40);
            }
        };

        syncSize();
        window.addEventListener('resize', syncSize);

        const tick = (now: number) => {
            const dt = Math.min(0.05, Math.max(0.001, (now - lastTime) / 1000));
            lastTime = now;

            const canvas = canvasRef.current;
            const ctx = canvas?.getContext('2d');
            if (canvas && ctx) {
                const dpr = Math.min(window.devicePixelRatio || 1, 2);
                const w = window.innerWidth;
                const h = window.innerHeight;
                const {isMobile, waterTop, pierWidth, pierDeckY, benchX, benchSeatY, benchW} = getPierMetrics(w, h);
                const s = simRef.current;

                ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
                ctx.clearRect(0, 0, w, h);

                // ── State Transitions & 60fps Dredge Concentric-Ring Wheel ──
                if (s.phase === 'waiting' && now >= s.biteAt) {
                    s.phase = 'biting';
                    s.biteStartedAt = now;
                    s.biteDeadline = now + s.pendingQteWindowMs;
                    const wheel = createDredgeWheel(s.pendingSequence, s.pendingQteWindowMs);
                    dredgeWheelRef.current = wheel;
                    setDredgeUi({
                        totalRings: wheel.rings.length,
                        activeRing: 0,
                        windowMs: s.pendingQteWindowMs,
                        errorTick: 0,
                        feedback: null,
                    });
                    setPhase('biting');
                    setCatPose('alert');
                    setSpeech(pickLine(isEn ? EN_STALK_LINES.biting : STALK_LINES.biting));
                    spawnParticles(s.bobberX, s.bobberY, 'ring', 3, '#ffcf6e');
                    spawnParticles(s.bobberX, s.bobberY, 'drop', 12, s.dark ? '#8cd8ff' : '#d6f2ff');
                    playFishingSfx('bite', s.muted);
                } else if (s.phase === 'biting') {
                    const remaining = Math.max(0, s.biteDeadline - now);
                    const ratio = Math.max(0, Math.min(1, remaining / Math.max(1, s.pendingQteWindowMs)));
                    const wheel = dredgeWheelRef.current;
                    if (wheel) {
                        if (!s.settlingBusy) {
                            advanceDredgeWheel(wheel, dt);
                        }
                        const dCanvas = dredgeCanvasRef.current;
                        const dCtx = dCanvas?.getContext('2d');
                        if (dCanvas && dCtx) {
                            const dDpr = Math.min(window.devicePixelRatio || 1, 2);
                            const targetPx = Math.floor(DREDGE_CANVAS_SIZE * dDpr);
                            if (dCanvas.width !== targetPx || dCanvas.height !== targetPx) {
                                dCanvas.width = targetPx;
                                dCanvas.height = targetPx;
                            }
                            dCtx.setTransform(dDpr, 0, 0, dDpr, 0, 0);
                            drawDredgeWheel(dCtx, DREDGE_CANVAS_SIZE, wheel, ratio, now, s.dark);
                        }
                    }
                    if (qteTimerRef.current) {
                        qteTimerRef.current.textContent = `${(Math.ceil(remaining / 100) / 10).toFixed(1)}s`;
                    }
                    if (remaining <= 0 && !s.settlingBusy) {
                        playFishingSfx('miss', s.muted);
                        resetToAim(pickLine(isEn ? EN_STALK_LINES.miss_qte : STALK_LINES.miss_qte));
                    }
                }

                // ── Cat Movement: Sit on Bench (aim) → Stalk Pier Edge (waiting) → Exact 2-Segment Intercept Arc (pouncing) ──
                const ambushPierX = Math.max(96, Math.min(pierWidth - 46, s.bobberX > pierWidth ? pierWidth - 46 : Math.max(96, s.bobberX + (s.bobberX < benchX ? 70 : -70))));
                if (s.phase === 'aim') {
                    s.catX += (benchX - s.catX) * Math.min(1, dt * 5);
                    s.catY += (pierDeckY - s.catY) * Math.min(1, dt * 6);
                    // idle.webp naturally faces LEFT (tail on right), so flip (-1) to face RIGHT toward the rod/pointer!
                    s.catFlip = s.pointerX >= s.catX ? -1 : 1;
                    s.catRot = 0;
                } else if (s.phase === 'waiting' || s.phase === 'biting') {
                    const speed = s.phase === 'biting' ? 3.5 : 1.7;
                    s.catX += (ambushPierX - s.catX) * Math.min(1, dt * speed);
                    s.catY += (pierDeckY - s.catY) * Math.min(1, dt * 6);
                    s.catFlip = s.bobberX >= s.catX ? 1 : -1;
                    s.catRot = 0;
                } else if (s.phase === 'pouncing') {
                    const u = Math.min(1, (now - s.pounceStartAt) / POUNCE_DURATION_MS);
                    // Two-segment parabolic flight:
                    // Segment 1 (0 -> SNATCH_T): launches straight INTO exact (fishApexX, fishApexY)!
                    // Segment 2 (SNATCH_T -> 1): lands cleanly back onto the wooden pier (catTargetX, pierDeckY)!
                    if (u <= SNATCH_T) {
                        const u1 = u / SNATCH_T;
                        const c1x = (s.catStartX + s.fishApexX) * 0.5;
                        const c1y = Math.min(s.catStartY, s.fishApexY) - 70;
                        s.catX = quadBezier(s.catStartX, c1x, s.fishApexX, u1);
                        s.catY = quadBezier(s.catStartY, c1y, s.fishApexY + 64, u1);
                        s.catRot = (-16 + u1 * 8) * s.catFlip;
                    } else {
                        const u2 = (u - SNATCH_T) / (1 - SNATCH_T);
                        const c2x = (s.fishApexX + s.catTargetX) * 0.5;
                        const c2y = Math.min(s.fishApexY + 64, s.catTargetY) - 65;
                        s.catX = quadBezier(s.fishApexX, c2x, s.catTargetX, u2);
                        s.catY = quadBezier(s.fishApexY + 64, c2y, s.catTargetY, u2);
                        s.catRot = (1 - u2) * 10 * s.catFlip;
                    }

                    // Pixel-accurate mid-air snatch collision right at (fishApexX, fishApexY)!
                    if (u >= SNATCH_T && !s.snatchedTriggered && s.currentCatch) {
                        s.snatchedTriggered = true;
                        const caught = s.currentCatch;
                        const outcome = s.currentOutcome;
                        const recovered = s.currentRecoveredIds;

                        setStats(statsRef.current);
                        setResultBanner({item: caught, outcome, recoveredIds: recovered});

                        if (outcome === 'crab_revenge') {
                            setCatPose('crab_cry');
                            setSpeech(isEn ? caught.enCatLine : caught.catLine);
                            s.crabBurst = {x: s.fishApexX, y: s.fishApexY, startAt: now};
                            spawnParticles(s.fishApexX, s.fishApexY, 'ring', 3, '#ff4d4f');
                            spawnParticles(s.fishApexX, s.fishApexY, 'sparkle', 26, '#ff645c');
                            spawnParticles(s.fishApexX, s.fishApexY, 'sparkle', 14, '#ffd447');
                            playFishingSfx('crab_cry', s.muted);
                            const bagTarget = getBagTarget(w);
                            const dropCount = recovered.length;
                            recovered.forEach((fid, idx) => {
                                const fishItem = CATCH_BY_ID[fid];
                                if (!fishItem) return;
                                const spread = (idx - (dropCount - 1) * 0.5) * 72;
                                const originX = Math.max(76, Math.min(w - 76, s.catTargetX + (idx - 1) * 14));
                                const originY = Math.max(120, s.catTargetY - 98);
                                const bounceX = Math.max(82, Math.min(w - 92, originX + 105 + spread));
                                const bounceY = Math.min(waterTop - 22, s.catTargetY - 12);
                                s.flyingDrops.push({
                                    item: fishItem,
                                    originX,
                                    originY,
                                    bounceX,
                                    bounceY,
                                    targetX: bagTarget.x,
                                    targetY: bagTarget.y,
                                    startAt: now + 260 + idx * 210,
                                    dropDuration: 760,
                                    flyDuration: 840,
                                    lastTrailAt: 0,
                                });
                            });
                        } else if (outcome === 'empty') {
                            setCatPose('miss');
                            setSpeech(isEn ? caught.enCatLine : caught.catLine);
                            spawnParticles(s.fishApexX, s.fishApexY, 'drop', 14, s.dark ? '#93c5fd' : '#d8f2ff');
                            playFishingSfx('miss', s.muted);
                        } else if (outcome === 'trash') {
                            setCatPose('disgust');
                            setSpeech(isEn ? caught.enCatLine : caught.catLine);
                            s.trashActive = true;
                            s.trashX = s.fishApexX;
                            s.trashY = s.fishApexY;
                            s.trashVx = s.catFlip * 5.4;
                            s.trashVy = -7.8;
                            s.trashRot = 0;
                            spawnParticles(s.fishApexX, s.fishApexY, 'sparkle', 14, '#c0b2cc');
                            playFishingSfx('trash', s.muted);
                        } else if (outcome === 'escaped_to_user') {
                            setCatPose('miss');
                            setSpeech(isEn ? caught.enMissLine : caught.missLine);
                            s.escapedFishActive = true;
                            s.escapedFishStartAt = now;
                            spawnParticles(s.fishApexX, s.fishApexY, 'sparkle', 22, '#34d399');
                            playFishingSfx('escape', s.muted);
                        } else {
                            setCaughtFishId(caught.id as FishId);
                            setCatPose('catch');
                            setSpeech(isEn ? caught.enCatLine : caught.catLine);
                            const sparkleColor =
                                caught.rarity === 'legendary'
                                    ? '#ffd447'
                                    : caught.rarity === 'epic'
                                      ? '#ff85c0'
                                      : '#78c9ff';
                            spawnParticles(s.fishApexX, s.fishApexY, 'ring', 2, sparkleColor);
                            spawnParticles(s.fishApexX, s.fishApexY, 'sparkle', caught.rarity === 'legendary' ? 28 : 18, sparkleColor);
                            playFishingSfx(caught.rarity === 'legendary' ? 'legendary' : 'catch', s.muted);
                        }
                    }

                    if (u >= 1) {
                        s.phase = 'result';
                        s.catRot = 0;
                        s.lastPointerX = s.pointerX;
                        s.resultUntil =
                            now + (s.currentOutcome === 'crab_revenge' ? CRAB_RESULT_AUTO_RESET_MS : RESULT_AUTO_RESET_MS);
                        setPhase('result');
                    }
                } else if (s.phase === 'result') {
                    if (s.currentOutcome === 'stolen') {
                        if (Math.abs(benchX - s.catX) > 4) {
                            s.catFlip = benchX >= s.catX ? 1 : -1;
                            s.catX += (benchX - s.catX) * Math.min(1, dt * 2.2);
                        }
                    }
                    s.catY += (pierDeckY - s.catY) * Math.min(1, dt * 6);
                    if (now >= s.resultUntil && !s.castingBusy) {
                        resetToAim();
                    }
                }

                // ── Update Lingyue DOM transform (ground-flush contact on bench/pier) ──
                if (catRef.current) {
                    const halfW = isMobile ? 73 : 96;
                    const spriteH = isMobile ? 146 : 192;
                    // Idle sits flush on top of the wooden bench; other poses stand/kneel flush on deck
                    const footAdjust = s.phase === 'aim' ? 3 : 5;
                    catRef.current.style.transform = `translate3d(${(s.catX - halfW).toFixed(1)}px, ${(s.catY - spriteH + footAdjust).toFixed(1)}px, 0) scaleX(${s.catFlip}) rotate(${s.catRot.toFixed(1)}deg)`;
                    const bubble = catRef.current.querySelector<HTMLElement>('.saudade-fishing-speech');
                    if (bubble) {
                        bubble.style.transform = `translateX(-50%) scaleX(${s.catFlip})`;
                    }
                }

                // ── Draw Translucent Bottom Water Band ──
                const grad = ctx.createLinearGradient(0, waterTop, 0, h);
                if (s.dark) {
                    grad.addColorStop(0, 'rgba(32, 74, 118, 0.72)');
                    grad.addColorStop(0.45, 'rgba(20, 48, 86, 0.84)');
                    grad.addColorStop(1, 'rgba(13, 28, 56, 0.92)');
                } else {
                    grad.addColorStop(0, 'rgba(104, 198, 238, 0.64)');
                    grad.addColorStop(0.5, 'rgba(66, 166, 222, 0.76)');
                    grad.addColorStop(1, 'rgba(42, 128, 194, 0.86)');
                }

                ctx.beginPath();
                ctx.moveTo(0, h);
                for (let x = 0; x <= w; x += 20) {
                    const wave =
                        Math.sin(x * 0.014 + now * 0.0024) * 5.2 +
                        Math.cos(x * 0.028 - now * 0.0018) * 2.3;
                    ctx.lineTo(x, waterTop + wave);
                }
                ctx.lineTo(w, h);
                ctx.closePath();
                ctx.fillStyle = grad;
                ctx.fill();

                ctx.beginPath();
                for (let x = 0; x <= w; x += 18) {
                    const wave =
                        Math.sin(x * 0.014 + now * 0.0024) * 5.2 +
                        Math.cos(x * 0.028 - now * 0.0018) * 2.3;
                    if (x === 0) ctx.moveTo(x, waterTop + wave);
                    else ctx.lineTo(x, waterTop + wave);
                }
                ctx.strokeStyle = s.dark ? 'rgba(166, 224, 255, 0.5)' : 'rgba(255, 255, 255, 0.82)';
                ctx.lineWidth = 2.5;
                ctx.stroke();

                // Gliding underwater fish silhouettes (swimming everywhere including under pier!)
                ctx.save();
                for (const bf of s.bgFish) {
                    bf.x += bf.speed * bf.dir;
                    if (bf.dir === 1 && bf.x > w + 40) bf.x = -40;
                    if (bf.dir === -1 && bf.x < -40) bf.x = w + 40;
                    const fy = waterTop + bf.yOffset + Math.sin(now * 0.002 + bf.phase) * 5;
                    ctx.save();
                    ctx.translate(bf.x, fy);
                    ctx.scale(bf.dir, 1);
                    ctx.fillStyle = s.dark ? 'rgba(148, 212, 255, 0.14)' : 'rgba(22, 86, 138, 0.16)';
                    ctx.beginPath();
                    ctx.ellipse(0, 0, bf.size, bf.size * 0.44, 0, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.beginPath();
                    ctx.moveTo(-bf.size + 2, 0);
                    ctx.lineTo(-bf.size - 8, -bf.size * 0.4);
                    ctx.lineTo(-bf.size - 8, bf.size * 0.4);
                    ctx.closePath();
                    ctx.fill();
                    ctx.restore();
                }
                ctx.restore();

                // ── Draw Extended Wooden Pier + Sitting Bench ──
                drawWoodenPierAndBench(ctx, pierWidth, pierDeckY, benchX, benchSeatY, benchW, waterTop, h, s.dark);

                // ── Graceful Fixed-Length Fishing Rod (follows pointer in aim AND result, locks after cast!) ──
                const rodLen = isMobile ? 228 : 345;
                const rodBaseY = h + 20;
                const canMoveRod = s.phase === 'aim' || s.phase === 'result';

                if (canMoveRod) {
                    const desiredBaseX = Math.max(150, Math.min(w - 32, s.pointerX + (isMobile ? 76 : 118)));
                    s.rodBaseX += (desiredBaseX - s.rodBaseX) * Math.min(1, dt * 8.5);
                    const rawAngle = Math.atan2(Math.min(waterTop - 30, s.pointerY) - rodBaseY, s.pointerX - s.rodBaseX);
                    const clampedAngle = Math.max(-2.18, Math.min(-1.72, rawAngle));
                    s.rodAngle += (clampedAngle - s.rodAngle) * Math.min(1, dt * 10);

                    const ptrDx = s.pointerX - s.lastPointerX;
                    s.lastPointerX = s.pointerX;
                    s.lineSwingVel += (-ptrDx * 0.09 - s.lineSwing * 14 - s.lineSwingVel * 4.5) * dt;
                    s.lineSwing = Math.max(-36, Math.min(36, s.lineSwing + s.lineSwingVel * dt * 10));
                } else {
                    s.rodBaseX += (s.lockedRodBaseX - s.rodBaseX) * Math.min(1, dt * 8);
                    s.rodAngle += (s.lockedRodAngle - s.rodAngle) * Math.min(1, dt * 8);
                }

                const bendAmount =
                    s.phase === 'biting'
                        ? 34 + Math.sin(now * 0.045) * 11
                        : s.phase === 'pouncing'
                          ? -18
                          : s.phase === 'waiting'
                            ? 8
                            : 3;

                const rodTipX = s.rodBaseX + Math.cos(s.rodAngle) * rodLen - bendAmount * 0.55;
                const rodTipY = rodBaseY + Math.sin(s.rodAngle) * rodLen + bendAmount;
                const rodCtrlX = (s.rodBaseX + rodTipX) * 0.5 + 18;
                const rodCtrlY = (rodBaseY + rodTipY) * 0.5 - 32 + bendAmount * 0.4;

                // Tapered rod shaft (thick cork handle -> sleek carbon blank -> delicate tip)
                ctx.save();
                ctx.lineCap = 'round';
                // Main shaft shadow/outline
                ctx.beginPath();
                ctx.moveTo(s.rodBaseX, rodBaseY);
                ctx.quadraticCurveTo(rodCtrlX, rodCtrlY, rodTipX, rodTipY);
                ctx.strokeStyle = s.dark ? '#3c2a1e' : '#4a2e1a';
                ctx.lineWidth = 8.5;
                ctx.stroke();

                // Warm bamboo/graphite core
                ctx.beginPath();
                ctx.moveTo(s.rodBaseX, rodBaseY);
                ctx.quadraticCurveTo(rodCtrlX, rodCtrlY, rodTipX, rodTipY);
                ctx.strokeStyle = s.dark ? '#d9a566' : '#a86f3c';
                ctx.lineWidth = 5.4;
                ctx.stroke();

                // Specular highlight stripe
                ctx.beginPath();
                ctx.moveTo(s.rodBaseX, rodBaseY);
                ctx.quadraticCurveTo(rodCtrlX, rodCtrlY, rodTipX, rodTipY);
                ctx.strokeStyle = s.dark ? '#fae1be' : '#e6be8a';
                ctx.lineWidth = 1.8;
                ctx.stroke();

                // Cork handle wrap + golden spinning reel near bottom 22%
                const hEndX = quadBezier(s.rodBaseX, rodCtrlX, rodTipX, 0.22);
                const hEndY = quadBezier(rodBaseY, rodCtrlY, rodTipY, 0.22);
                ctx.beginPath();
                ctx.moveTo(s.rodBaseX, rodBaseY);
                ctx.lineTo(hEndX, hEndY);
                ctx.strokeStyle = '#6b4226';
                ctx.lineWidth = 11;
                ctx.stroke();
                ctx.fillStyle = '#e5b84b';
                ctx.strokeStyle = '#735316';
                ctx.lineWidth = 1.6;
                ctx.beginPath();
                ctx.arc(hEndX - 9, hEndY + 4, 8.5, 0, Math.PI * 2);
                ctx.fill();
                ctx.stroke();

                // Ceramic line guides along the rod
                for (const gT of [0.46, 0.72, 1.0]) {
                    const gx = quadBezier(s.rodBaseX, rodCtrlX, rodTipX, gT);
                    const gy = quadBezier(rodBaseY, rodCtrlY, rodTipY, gT);
                    ctx.fillStyle = '#f1f5f9';
                    ctx.strokeStyle = '#475569';
                    ctx.lineWidth = 1.3;
                    ctx.beginPath();
                    ctx.arc(gx, gy, gT === 1 ? 3.8 : 2.8, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.stroke();
                }
                ctx.restore();

                // ── Line, Bobber, Sinker, Hook & Bait ──
                if (canMoveRod) {
                    const lineLen = isMobile ? 105 : 132;
                    const swing = s.lineSwing + Math.sin(now * 0.0032) * 4;
                    const hookX = rodTipX + swing;
                    const hookY = rodTipY + lineLen;
                    const midX = rodTipX + swing * 0.45;
                    const midY = rodTipY + lineLen * 0.5;

                    ctx.beginPath();
                    ctx.moveTo(rodTipX, rodTipY + 3);
                    ctx.quadraticCurveTo(midX, midY, hookX, hookY);
                    ctx.strokeStyle = s.dark ? 'rgba(232, 245, 255, 0.84)' : 'rgba(54, 72, 98, 0.76)';
                    ctx.lineWidth = 1.6;
                    ctx.stroke();

                    // Red-and-white bobber on line
                    const bobX = quadBezier(rodTipX, midX, hookX, 0.44);
                    const bobY = quadBezier(rodTipY + 3, midY, hookY, 0.44);
                    ctx.save();
                    ctx.translate(bobX, bobY);
                    ctx.fillStyle = '#fff';
                    ctx.beginPath();
                    ctx.arc(0, 0, 8, 0, Math.PI);
                    ctx.fill();
                    ctx.fillStyle = '#eb4b68';
                    ctx.beginPath();
                    ctx.arc(0, 0, 8, Math.PI, Math.PI * 2);
                    ctx.fill();
                    ctx.strokeStyle = '#5c2635';
                    ctx.lineWidth = 1.4;
                    ctx.beginPath();
                    ctx.arc(0, 0, 8, 0, Math.PI * 2);
                    ctx.stroke();
                    ctx.restore();

                    // Lead sinker bead
                    const sinkX = quadBezier(rodTipX, midX, hookX, 0.74);
                    const sinkY = quadBezier(rodTipY + 3, midY, hookY, 0.74);
                    ctx.fillStyle = '#64748b';
                    ctx.beginPath();
                    ctx.arc(sinkX, sinkY, 3.2, 0, Math.PI * 2);
                    ctx.fill();

                    // Silver J-hook + pink shrimp bait
                    ctx.save();
                    ctx.translate(hookX, hookY);
                    ctx.strokeStyle = s.dark ? '#e2e8f0' : '#475569';
                    ctx.lineWidth = 2;
                    ctx.lineCap = 'round';
                    ctx.beginPath();
                    ctx.moveTo(0, 0);
                    ctx.lineTo(0, 11);
                    ctx.arc(-4.5, 11, 4.5, 0, Math.PI, false);
                    ctx.lineTo(-9, 8);
                    ctx.stroke();
                    ctx.fillStyle = '#ff8fab';
                    ctx.strokeStyle = '#c94a6a';
                    ctx.lineWidth = 1.2;
                    ctx.beginPath();
                    ctx.ellipse(-4.5, 14, 6.4, 3.8, 0.25, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.stroke();
                    ctx.restore();

                    // Cast landing target ripple hint anywhere on the water (including under pier!)
                    const hintX = Math.max(46, Math.min(w - 48, s.pointerX));
                    const hintY = Math.max(waterTop + 26, Math.min(h - 26, Math.max(s.pointerY, waterTop + 44)));
                    ctx.save();
                    ctx.strokeStyle = s.dark ? 'rgba(180, 232, 255, 0.62)' : 'rgba(255, 255, 255, 0.88)';
                    ctx.setLineDash([5, 5]);
                    ctx.lineWidth = 1.7;
                    ctx.beginPath();
                    ctx.ellipse(hintX, hintY, 21, 7.8, 0, 0, Math.PI * 2);
                    ctx.stroke();
                    ctx.restore();
                } else if (s.phase === 'waiting' || s.phase === 'biting') {
                    const floatWave = Math.sin(now * 0.0045) * 3.4;
                    const biteJitter = s.phase === 'biting' ? Math.sin(now * 0.065) * 4.5 : 0;
                    const by = s.bobberY + floatWave + (s.phase === 'biting' ? 12 + Math.sin(now * 0.05) * 5 : 0);
                    const bx = s.bobberX + biteJitter;

                    ctx.beginPath();
                    ctx.moveTo(rodTipX, rodTipY);
                    const sag = s.phase === 'biting' ? 0 : 18;
                    ctx.quadraticCurveTo((rodTipX + bx) * 0.5, (rodTipY + by) * 0.5 + sag, bx, by - 7);
                    ctx.strokeStyle = s.dark ? 'rgba(228, 244, 255, 0.78)' : 'rgba(56, 78, 106, 0.68)';
                    ctx.lineWidth = 1.5;
                    ctx.stroke();

                    ctx.strokeStyle = s.phase === 'biting' ? 'rgba(255, 220, 110, 0.85)' : 'rgba(255, 255, 255, 0.65)';
                    ctx.lineWidth = 1.8;
                    ctx.beginPath();
                    const ringR = 13 + ((now * 0.025) % 14);
                    ctx.ellipse(bx, by + 4, ringR, ringR * 0.36, 0, 0, Math.PI * 2);
                    ctx.stroke();

                    ctx.save();
                    ctx.translate(bx, by);
                    ctx.fillStyle = '#fff';
                    ctx.beginPath();
                    ctx.arc(0, 0, 9, 0, Math.PI);
                    ctx.fill();
                    ctx.fillStyle = '#eb4b68';
                    ctx.beginPath();
                    ctx.arc(0, 0, 9, Math.PI, Math.PI * 2);
                    ctx.fill();
                    ctx.strokeStyle = '#5c2635';
                    ctx.lineWidth = 1.4;
                    ctx.beginPath();
                    ctx.arc(0, 0, 9, 0, Math.PI * 2);
                    ctx.stroke();
                    ctx.beginPath();
                    ctx.moveTo(0, -9);
                    ctx.lineTo(0, -16);
                    ctx.strokeStyle = '#ffd65c';
                    ctx.lineWidth = 2.2;
                    ctx.stroke();
                    ctx.restore();

                    if (s.phase === 'biting') {
                        ctx.save();
                        const pop = 1 + Math.sin(now * 0.03) * 0.16;
                        ctx.translate(bx, by - 36);
                        ctx.scale(pop, pop);
                        ctx.fillStyle = '#ff5474';
                        ctx.beginPath();
                        ctx.arc(0, 0, 14, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.fillStyle = '#fff';
                        ctx.font = '900 17px system-ui, sans-serif';
                        ctx.textAlign = 'center';
                        ctx.textBaseline = 'middle';
                        ctx.fillText('!', 0, 1);
                        ctx.restore();
                    }
                } else if (s.phase === 'pouncing' && s.currentCatch && !s.snatchedTriggered) {
                    const u = Math.min(1, (now - s.pounceStartAt) / (POUNCE_DURATION_MS * SNATCH_T));
                    const fx = quadBezier(s.bobberX, (s.bobberX + s.fishApexX) * 0.5, s.fishApexX, u);
                    const fy = quadBezier(s.bobberY, s.fishApexY - 64, s.fishApexY, u);

                    ctx.beginPath();
                    ctx.moveTo(rodTipX, rodTipY);
                    ctx.lineTo(fx, fy);
                    ctx.strokeStyle = s.dark ? 'rgba(228, 244, 255, 0.72)' : 'rgba(56, 78, 106, 0.58)';
                    ctx.lineWidth = 1.4;
                    ctx.stroke();

                    drawCatchGraphic(ctx, s.currentCatch, fx, fy, -0.5 + u * 0.8, now);
                }

                // 10% cat miss: fish escapes right into user's real bag pill!
                if (s.escapedFishActive && s.currentCatch) {
                    const u = Math.min(1, (now - s.escapedFishStartAt) / 820);
                    const bagTarget = getBagTarget(w);
                    const fx = quadBezier(s.fishApexX, (s.fishApexX + bagTarget.x) * 0.5, bagTarget.x, u);
                    const fy = quadBezier(s.fishApexY, Math.min(s.fishApexY, bagTarget.y) - 75, bagTarget.y, u);
                    drawCatchGraphic(ctx, s.currentCatch, fx, fy, u * Math.PI * 1.4, now, 1.08 - u * 0.34);
                    if (u >= 1) {
                        s.escapedFishActive = false;
                        spawnParticles(bagTarget.x, bagTarget.y, 'sparkle', 16, '#34d399');
                        pushBagFloatingBadge(
                            isEn ? `+1 ${s.currentCatch.enName}` : `+1 ${s.currentCatch.name} 进鱼篓!`,
                            '#10b981',
                            now,
                            bagTarget.x,
                            bagTarget.y,
                        );
                        setBagPulseTick(v => v + 1);
                    }
                }

                // Crab pinch drops: 2-stage dramatic spectacle!
                // Stage 1 (0 -> dropDuration): shaken loose from crying Lingyue, arcs outward & bounces visibly!
                // Stage 2 (dropDuration -> total): luminous swoop straight into the real `我的鱼篓` HUD pill!
                for (let i = s.flyingDrops.length - 1; i >= 0; i--) {
                    const drop = s.flyingDrops[i];
                    if (now < drop.startAt) continue;
                    const elapsed = now - drop.startAt;
                    const bagTarget = getBagTarget(w);
                    drop.targetX = bagTarget.x;
                    drop.targetY = bagTarget.y;

                    if (elapsed < drop.dropDuration) {
                        const u1 = elapsed / drop.dropDuration;
                        const peakY = Math.min(drop.originY, drop.bounceY) - 115;
                        const fx = quadBezier(drop.originX, (drop.originX + drop.bounceX) * 0.5, drop.bounceX, u1);
                        const fy = quadBezier(drop.originY, peakY, drop.bounceY, u1);
                        // Bright golden halo so dropped fish pop vividly against any page background
                        ctx.save();
                        ctx.globalAlpha = 0.42;
                        ctx.fillStyle = '#ffe066';
                        ctx.beginPath();
                        ctx.arc(fx, fy, 30, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.restore();
                        drawCatchGraphic(ctx, drop.item, fx, fy, u1 * Math.PI * 2.4, now, 1.15);

                        // Species name pill under each shaken-out fish!
                        ctx.save();
                        ctx.font = '800 12px system-ui, -apple-system, sans-serif';
                        ctx.textAlign = 'center';
                        const label = isEn ? drop.item.enName : `掉落 ${drop.item.name}`;
                        const tw = ctx.measureText(label).width + 14;
                        ctx.fillStyle = 'rgba(255, 250, 240, 0.94)';
                        ctx.strokeStyle = '#f59e0b';
                        ctx.lineWidth = 1.4;
                        ctx.beginPath();
                        ctx.roundRect(fx - tw * 0.5, fy + 22, tw, 20, 10);
                        ctx.fill();
                        ctx.stroke();
                        ctx.fillStyle = '#b45309';
                        ctx.textBaseline = 'middle';
                        ctx.fillText(label, fx, fy + 32);
                        ctx.restore();

                        if (now - drop.lastTrailAt > 95) {
                            drop.lastTrailAt = now;
                            spawnParticles(fx, fy, 'sparkle', 2, '#ffd447');
                        }
                    } else {
                        const u2 = Math.min(1, (elapsed - drop.dropDuration) / drop.flyDuration);
                        const ease = u2 < 0.5 ? 2 * u2 * u2 : 1 - Math.pow(-2 * u2 + 2, 2) / 2;
                        const ctrlX = (drop.bounceX + drop.targetX) * 0.5 + 48;
                        const ctrlY = Math.min(drop.bounceY, drop.targetY) - 95;
                        const fx = quadBezier(drop.bounceX, ctrlX, drop.targetX, ease);
                        const fy = quadBezier(drop.bounceY, ctrlY, drop.targetY, ease);

                        // Luminous emerald-gold trail halo
                        ctx.save();
                        ctx.globalAlpha = 0.45 * (1 - ease * 0.4);
                        ctx.fillStyle = '#34d399';
                        ctx.beginPath();
                        ctx.arc(fx, fy, 26 * (1 - ease * 0.3), 0, Math.PI * 2);
                        ctx.fill();
                        ctx.restore();

                        drawCatchGraphic(ctx, drop.item, fx, fy, ease * Math.PI * 1.6, now, 1.12 - ease * 0.44);

                        if (now - drop.lastTrailAt > 70) {
                            drop.lastTrailAt = now;
                            spawnParticles(fx, fy, 'sparkle', 2, '#34d399');
                        }

                        if (u2 >= 1) {
                            spawnParticles(drop.targetX, drop.targetY, 'ring', 2, '#34d399');
                            spawnParticles(drop.targetX, drop.targetY, 'sparkle', 16, '#ffd447');
                            playFishingSfx('qte_step', s.muted, 2);
                            pushBagFloatingBadge(
                                isEn ? `+1 ${drop.item.enName}` : `+1 ${drop.item.name} 进鱼篓!`,
                                '#10b981',
                                now,
                                drop.targetX,
                                drop.targetY,
                            );
                            setBagPulseTick(v => v + 1);
                            s.flyingDrops.splice(i, 1);
                        }
                    }
                }

                // Floating "+1 进鱼篓!" badges stacked cleanly below the bag pill (zero overlap!)
                for (let i = s.floatingBadges.length - 1; i >= 0; i--) {
                    const b = s.floatingBadges[i];
                    const u = (now - b.startAt) / b.duration;
                    if (u >= 1) {
                        s.floatingBadges.splice(i, 1);
                        continue;
                    }
                    const alpha = u > 0.72 ? Math.max(0, 1 - (u - 0.72) / 0.28) : 1;
                    const by = b.y + u * 16;
                    ctx.save();
                    ctx.globalAlpha = alpha;
                    ctx.font = '800 12.5px system-ui, -apple-system, sans-serif';
                    ctx.textAlign = 'center';
                    ctx.textBaseline = 'middle';
                    const tw = ctx.measureText(b.text).width + 18;
                    const bx = Math.max(tw * 0.5 + 12, Math.min(w - tw * 0.5 - 12, b.x));
                    ctx.shadowColor = s.dark ? 'rgba(0, 0, 0, 0.45)' : 'rgba(15, 23, 42, 0.16)';
                    ctx.shadowBlur = 10;
                    ctx.shadowOffsetY = 3;
                    ctx.fillStyle = s.dark ? 'rgba(20, 28, 40, 0.96)' : 'rgba(255, 255, 255, 0.97)';
                    ctx.strokeStyle = b.color;
                    ctx.lineWidth = 1.6;
                    ctx.beginPath();
                    ctx.roundRect(bx - tw * 0.5, by - 12, tw, 24, 12);
                    ctx.fill();
                    ctx.stroke();
                    ctx.shadowColor = 'transparent';
                    ctx.fillStyle = s.dark ? '#6ee7b7' : '#059669';
                    ctx.fillText(b.text, bx, by + 0.5);
                    ctx.restore();
                }

                // Dramatic comic starburst when crab pinches Lingyue!
                if (s.crabBurst) {
                    const elapsed = now - s.crabBurst.startAt;
                    const burstDur = 1150;
                    if (elapsed >= burstDur) {
                        s.crabBurst = null;
                    } else {
                        const progress = elapsed / burstDur;
                        const popScale = progress < 0.16 ? 0.55 + (progress / 0.16) * 0.55 : 1.1 - (progress - 0.16) * 0.12;
                        const alpha = progress > 0.72 ? Math.max(0, 1 - (progress - 0.72) / 0.28) : 1;
                        const bx = s.crabBurst.x;
                        const by = s.crabBurst.y - 26 - progress * 24;
                        ctx.save();
                        ctx.globalAlpha = alpha;
                        ctx.translate(bx, by);
                        ctx.scale(popScale, popScale);
                        // Comic spiky starburst badge
                        ctx.beginPath();
                        const spikes = 12;
                        for (let k = 0; k < spikes * 2; k++) {
                            const r = k % 2 === 0 ? 52 : 34;
                            const a = (k * Math.PI) / spikes;
                            const px = Math.cos(a) * r * 1.45;
                            const py = Math.sin(a) * r * 0.68;
                            if (k === 0) ctx.moveTo(px, py);
                            else ctx.lineTo(px, py);
                        }
                        ctx.closePath();
                        ctx.fillStyle = '#ff4d4f';
                        ctx.fill();
                        ctx.strokeStyle = '#fff59d';
                        ctx.lineWidth = 2.6;
                        ctx.stroke();

                        ctx.fillStyle = '#fff';
                        ctx.font = '900 15px system-ui, -apple-system, sans-serif';
                        ctx.textAlign = 'center';
                        ctx.textBaseline = 'middle';
                        ctx.fillText(isEn ? 'SNAP! PINCHED!' : '咔嚓！夹住嘴啦！', 0, 1);
                        ctx.restore();
                    }
                }

                // Rejected trash spinning away
                if (s.trashActive && s.currentCatch) {
                    s.trashX += s.trashVx;
                    s.trashY += s.trashVy;
                    s.trashVy += 0.36;
                    s.trashRot += 0.24 * s.catFlip;
                    drawCatchGraphic(ctx, s.currentCatch, s.trashX, s.trashY, s.trashRot, now);
                    if (s.trashY > h + 80) s.trashActive = false;
                }

                // ── Particles ──
                for (let i = s.particles.length - 1; i >= 0; i--) {
                    const p = s.particles[i];
                    p.life += dt;
                    if (p.life >= p.maxLife) {
                        s.particles.splice(i, 1);
                        continue;
                    }
                    const ratio = 1 - p.life / p.maxLife;
                    if (p.kind === 'ring') {
                        p.size += dt * 65;
                        ctx.save();
                        ctx.globalAlpha = ratio * 0.75;
                        ctx.strokeStyle = p.color;
                        ctx.lineWidth = 2;
                        ctx.beginPath();
                        ctx.ellipse(p.x, p.y, p.size, p.size * 0.36, 0, 0, Math.PI * 2);
                        ctx.stroke();
                        ctx.restore();
                    } else {
                        p.x += p.vx;
                        p.y += p.vy;
                        if (p.kind === 'drop') p.vy += 0.22;
                        else p.vy += 0.06;
                        ctx.save();
                        ctx.globalAlpha = ratio;
                        ctx.fillStyle = p.color;
                        if (p.kind === 'sparkle') {
                            ctx.translate(p.x, p.y);
                            ctx.rotate(p.life * 6);
                            ctx.beginPath();
                            for (let k = 0; k < 4; k++) {
                                const a = (k * Math.PI) / 2;
                                ctx.lineTo(Math.cos(a) * p.size * 1.5, Math.sin(a) * p.size * 1.5);
                                ctx.lineTo(Math.cos(a + Math.PI / 4) * p.size * 0.45, Math.sin(a + Math.PI / 4) * p.size * 0.45);
                            }
                            ctx.closePath();
                            ctx.fill();
                        } else {
                            ctx.beginPath();
                            ctx.arc(p.x, p.y, p.size, 0, Math.PI * 2);
                            ctx.fill();
                        }
                        ctx.restore();
                    }
                }
            }

            rafId = requestAnimationFrame(tick);
        };

        rafId = requestAnimationFrame(tick);
        return () => {
            cancelAnimationFrame(rafId);
            window.removeEventListener('resize', syncSize);
        };
    }, [getBagTarget, isEn, pushBagFloatingBadge, resetToAim, spawnParticles]);

    const activeSpriteUrl =
        catPose === 'idle'
            ? BASE_SPRITE_URLS.idle
            : catPose === 'pounce'
              ? BASE_SPRITE_URLS.pounce
              : catPose === 'catch'
                ? FISH_CATCH_SPRITE_URLS[caughtFishId]
                : catPose === 'miss'
                  ? BASE_SPRITE_URLS.miss
                  : catPose === 'crab_cry'
                    ? BASE_SPRITE_URLS.crab_cry
                    : catPose === 'disgust'
                      ? BASE_SPRITE_URLS.disgust
                      : BASE_SPRITE_URLS.stalk;

    const discoveredSet = new Set(stats.discoveredIds);
    const unlockedCount = discoveredSet.size;
    const outOfBait = stats.baitCount <= 0;

    const toggleDrawerTab = useCallback((tab: DrawerTab) => {
        setDrawerOpen(open => {
            if (open && drawerTab === tab) return false;
            setDrawerTab(tab);
            return true;
        });
    }, [drawerTab]);

    const myBagEntries = FISH_IDS.map(fid => ({
        item: CATCH_BY_ID[fid],
        count: stats.inventoryCounts[fid] ?? 0,
    })).filter(entry => entry.count > 0);

    const catStashEntries = FISH_IDS.map(fid => ({
        item: CATCH_BY_ID[fid],
        count: stats.stolenCounts[fid] ?? 0,
    })).filter(entry => entry.count > 0);

    return (
        <div
            className={`saudade-fishing-stage${dark ? ' is-dark' : ''}${phase === 'aim' || phase === 'result' ? ' is-aiming' : ''}`}
            role="dialog"
            aria-label={t('泠月喵钓鱼小游戏')}
            onPointerMove={ev => {
                simRef.current.pointerX = ev.clientX;
                simRef.current.pointerY = ev.clientY;
            }}
            onPointerDown={ev => {
                if ((ev.target as HTMLElement | null)?.closest('.saudade-fishing-hud, .saudade-fishing-drawer, .saudade-fishing-dredge, .saudade-fishing-prompt')) {
                    return;
                }
                if (phase === 'biting') {
                    handleDredgeTap();
                    return;
                }
                if (phase === 'aim' || phase === 'result') {
                    void handleCast(ev.clientX, ev.clientY);
                }
            }}
        >
            <canvas ref={canvasRef} className="saudade-fishing-canvas" />

            {/* Cat-Mode Maid Lingyue Sprite Layer (dedicated hand-drawn sprite per fish species!) */}
            <div ref={catRef} className={`saudade-fishing-cat pose-${catPose}`} aria-hidden="true">
                {speech && <div className="saudade-fishing-speech">{speech}</div>}
                <div className="saudade-fishing-cat-body">
                    <img className="saudade-fishing-cat-img" src={activeSpriteUrl} alt="" draggable={false} />
                </div>
            </div>

            {/* Aiming / Out-of-Bait Prompt */}
            {phase === 'aim' && (
                outOfBait ? (
                    <div className="saudade-fishing-prompt is-interactive" onPointerDown={ev => ev.stopPropagation()}>
                        <span>
                            {isEn ? 'Out of bait today!' : '今天的鱼饵用光啦！'}
                        </span>
                        <button type="button" className="saudade-fishing-beg-btn" onClick={handleBegForBait}>
                            {isEn ? 'Ask Lingyue for Bait' : '向泠月喵讨鱼饵'}
                        </button>
                    </div>
                ) : (
                    <div className="saudade-fishing-prompt">
                        {isEn ? 'Click anywhere on the water to cast (or press Space)' : '点击任意水面抛竿（栈桥下也能钓，也可按空格）'}
                    </div>
                )
            )}

            {/* Dredge-Style Concentric-Ring Fishing Minigame */}
            {phase === 'biting' && dredgeUi && (
                <div
                    className={`saudade-fishing-dredge${dredgeUi.feedback === 'miss' ? ' is-shake' : ''}`}
                    role="group"
                    aria-label={isEn ? 'Concentric ring reel challenge' : '同心圆环收线挑战'}
                    onPointerDown={ev => {
                        ev.stopPropagation();
                        handleDredgeTap();
                    }}
                >
                    <div className="saudade-fishing-dredge-header">
                        <span>
                            {settlingUi
                                ? isEn
                                    ? 'Reeling in…'
                                    : '提竿收线中…'
                                : isEn
                                  ? `Ring ${Math.min(dredgeUi.activeRing + 1, dredgeUi.totalRings)}/${dredgeUi.totalRings}`
                                  : `咬钩！第 ${Math.min(dredgeUi.activeRing + 1, dredgeUi.totalRings)}/${dredgeUi.totalRings} 环`}
                        </span>
                        <span ref={qteTimerRef} className="saudade-fishing-dredge-timer">
                            {(dredgeUi.windowMs / 1000).toFixed(1)}s
                        </span>
                    </div>

                    <button
                        type="button"
                        className="saudade-fishing-dredge-wheel-btn"
                        disabled={settlingUi}
                        aria-label={isEn ? 'Tap when needle enters green zone' : '指针进入绿区时点击收线'}
                        onPointerDown={ev => {
                            ev.stopPropagation();
                            handleDredgeTap();
                        }}
                    >
                        <canvas
                            ref={dredgeCanvasRef}
                            className="saudade-fishing-dredge-canvas"
                            style={{width: DREDGE_CANVAS_SIZE, height: DREDGE_CANVAS_SIZE}}
                        />
                    </button>

                    <div className="saudade-fishing-dredge-status">
                        {dredgeUi.feedback === 'perfect' ? (
                            <span className="is-perfect">{isEn ? 'PERFECT! +0.35s' : '完美入环！+0.35s'}</span>
                        ) : dredgeUi.feedback === 'hit' ? (
                            <span className="is-hit">{isEn ? 'Nice! Stepping inward…' : '命中绿区！切入内环～'}</span>
                        ) : dredgeUi.feedback === 'miss' ? (
                            <span className="is-miss">{isEn ? 'Missed! -0.55s' : '偏了一点！-0.55s'}</span>
                        ) : (
                            <span>
                                {isEn
                                    ? 'Click anywhere or press Space in the green/gold zone'
                                    : '指针划入绿/金区时点击屏幕或按空格，逐环收线！'}
                            </span>
                        )}
                    </div>
                </div>
            )}

            {/* Settlement Result Banner */}
            {resultBanner && (
                <div
                    className={`saudade-fishing-result${resultBanner.outcome === 'crab_revenge' ? ' is-crab' : ''}`}
                    role="status"
                    aria-live="polite"
                >
                    <div className="saudade-fishing-result-header">
                        <CatchSvgIcon id={resultBanner.item.id} size={34} />
                        <span
                            className="saudade-fishing-rarity"
                            style={{backgroundColor: RARITY_META[resultBanner.item.rarity].color}}
                        >
                            {isEn ? RARITY_META[resultBanner.item.rarity].enLabel : RARITY_META[resultBanner.item.rarity].label}
                        </span>
                        <span className="saudade-fishing-result-title">
                            {isEn ? resultBanner.item.enName : resultBanner.item.name}
                        </span>
                    </div>
                    <p className="saudade-fishing-result-sub">
                        {resultBanner.outcome === 'crab_revenge'
                            ? resultBanner.recoveredIds.length > 0
                                ? isEn
                                    ? `Crab pinched Lingyue! Recovered ${resultBanner.recoveredIds.length} fish: ${resultBanner.recoveredIds.map(id => CATCH_BY_ID[id].enName).join(', ')}!`
                                    : `大螃蟹夹哭了泠月喵！趁乱夺回 ${resultBanner.recoveredIds.length} 条鱼（${resultBanner.recoveredIds.map(id => CATCH_BY_ID[id].name).join('、')}）进你背包！`
                                : isEn
                                  ? 'Crab pinched Lingyue to tears—she clutched her stash tightly (0 fish dropped)!'
                                  : '大螃蟹把泠月喵夹得眼泪汪汪！但她死死护着兜，这次掉落 0 条鱼～'
                            : resultBanner.outcome === 'escaped_to_user'
                              ? isEn
                                  ? '10% Lucky Escape! Lingyue whiffed—fish safely added to YOUR bag!'
                                  : '10% 欧气失手！泠月喵扑空啦，这条鱼稳稳收入你的背包！'
                              : resultBanner.outcome === 'empty'
                                ? isEn
                                    ? 'Only water droplets on the hook—Lingyue pounced at thin air! Cast again!'
                                    : '钩子上光秃秃的，泠月喵扑了个寂寞！点击水面再抛一竿吧～'
                              : resultBanner.outcome === 'trash'
                                ? isEn
                                    ? 'Lingyue kicked the junk away in disgust!'
                                    : '泠月喵飞机耳嫌弃踢飞了！点击水面继续抛竿'
                                : isEn
                                  ? 'Snatched mid-air by Lingyue into her secret stash!'
                                  : '已被泠月喵半空叼走囤进私房鱼库！快钓只螃蟹治治她～'}
                    </p>
                </div>
            )}

            {/* Top-Right Compact HUD */}
            <div className="saudade-fishing-hud">
                <div
                    className={`saudade-fishing-pill is-bait${outOfBait ? ' is-empty' : ''}`}
                    title={isEn ? 'Daily 20 bait refresh (cap 25). Ask Lingyue in chat if you need more!' : '每日刷新 20 个鱼饵（上限 25），不够可以找泠月喵撒娇要～'}
                >
                    <span>
                        {stats.baitCount > stats.baitCap
                            ? isEn
                                ? `Bait ${stats.baitCount}`
                                : `鱼饵 ${stats.baitCount}`
                            : isEn
                              ? `Bait ${stats.baitCount}/${stats.baitCap}`
                              : `鱼饵 ${stats.baitCount}/${stats.baitCap}`}
                    </span>
                </div>

                <button
                    ref={bagPillRef}
                    type="button"
                    key={`bag-${bagPulseTick}`}
                    className={`saudade-fishing-pill is-bag is-clickable${bagPulseTick > 0 ? ' is-pulse' : ''}${drawerOpen && drawerTab === 'bag' ? ' is-open' : ''}`}
                    aria-expanded={drawerOpen && drawerTab === 'bag'}
                    title={isEn ? 'Open your fish basket' : '点击查看我的鱼篓'}
                    onClick={ev => {
                        ev.stopPropagation();
                        toggleDrawerTab('bag');
                    }}
                >
                    <span>{isEn ? `My Bag: ${stats.inventoryTotal}` : `我的鱼篓 ${stats.inventoryTotal}`}</span>
                </button>

                <button
                    type="button"
                    className={`saudade-fishing-pill is-cat is-clickable${drawerOpen && drawerTab === 'cat' ? ' is-open' : ''}`}
                    aria-expanded={drawerOpen && drawerTab === 'cat'}
                    title={
                        isEn
                            ? `Open Lingyue's stash (${stats.stolenTotal} held · ${stats.lifetimeStolen} lifetime)`
                            : `点击查看泠月喵顺走的私房鱼库（当前囤货 ${stats.stolenTotal} 条，历史共抢走 ${stats.lifetimeStolen} 条）`
                    }
                    onClick={ev => {
                        ev.stopPropagation();
                        toggleDrawerTab('cat');
                    }}
                >
                    <span>{isEn ? `Cat Stash: ${stats.stolenTotal}` : `猫顺走 ${stats.stolenTotal}`}</span>
                </button>

                <button
                    type="button"
                    className={`saudade-fishing-btn${drawerOpen && (drawerTab === 'dex' || drawerTab === 'leaderboard') ? ' is-open' : ''}`}
                    aria-expanded={drawerOpen && (drawerTab === 'dex' || drawerTab === 'leaderboard')}
                    onClick={ev => {
                        ev.stopPropagation();
                        if (drawerOpen && (drawerTab === 'dex' || drawerTab === 'leaderboard')) {
                            setDrawerOpen(false);
                        } else {
                            setDrawerTab('dex');
                            setDrawerOpen(true);
                        }
                    }}
                >
                    {isEn ? `Dex & Rank (${unlockedCount}/${CATCH_CATALOG.length})` : `图鉴与排行 (${unlockedCount}/${CATCH_CATALOG.length})`}
                </button>

                <button
                    type="button"
                    className="saudade-fishing-btn is-icon"
                    title={muted ? (isEn ? 'Unmute SFX' : '开启音效') : isEn ? 'Mute SFX' : '静音'}
                    aria-label={muted ? (isEn ? 'Unmute SFX' : '开启音效') : isEn ? 'Mute SFX' : '静音'}
                    onClick={ev => {
                        ev.stopPropagation();
                        setMuted(v => !v);
                    }}
                >
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
                        {muted ? (
                            <path d="M11 5 6 9H3v6h3l5 4V5ZM22 9l-6 6M16 9l6 6" />
                        ) : (
                            <path d="M11 5 6 9H3v6h3l5 4V5ZM15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13" />
                        )}
                    </svg>
                </button>

                <button
                    type="button"
                    className="saudade-fishing-btn is-exit"
                    onClick={ev => {
                        ev.stopPropagation();
                        onClose();
                    }}
                >
                    {isEn ? 'Exit (Esc)' : '收竿退出'}
                </button>
            </div>

            {/* Dual-Tab Drawer: My Bag & Dex / Global Leaderboard */}
            {drawerOpen && (
                <aside
                    className="saudade-fishing-drawer"
                    aria-label={isEn ? 'Fishing Collection and Leaderboard' : '钓鱼图鉴与全站排行榜'}
                    onPointerDown={ev => ev.stopPropagation()}
                >
                    <div className="saudade-fishing-tabs">
                        <button
                            type="button"
                            className={`saudade-fishing-tab${drawerTab === 'bag' ? ' is-active' : ''}`}
                            onClick={() => setDrawerTab('bag')}
                        >
                            {isEn ? 'My Bag' : '我的鱼篓'}
                        </button>
                        <button
                            type="button"
                            className={`saudade-fishing-tab${drawerTab === 'cat' ? ' is-active' : ''}`}
                            onClick={() => setDrawerTab('cat')}
                        >
                            {isEn ? 'Cat Stash' : '猫顺走'}
                        </button>
                        <button
                            type="button"
                            className={`saudade-fishing-tab${drawerTab === 'dex' ? ' is-active' : ''}`}
                            onClick={() => setDrawerTab('dex')}
                        >
                            {isEn ? 'Fish Dex' : '鱼类图鉴'}
                        </button>
                        <button
                            type="button"
                            className={`saudade-fishing-tab${drawerTab === 'leaderboard' ? ' is-active' : ''}`}
                            onClick={() => setDrawerTab('leaderboard')}
                        >
                            {isEn ? 'Leaderboard' : '全站排行榜'}
                        </button>
                    </div>

                    {!isLoggedIn && (
                        <p className="saudade-fishing-guest-note">
                            {isEn
                                ? 'Guest mode: saved only in this browser (zero server writes). Sign in to sync your bag and join the leaderboard!'
                                : '当前为访客模式：成绩仅保存在本机浏览器，不上传服务器；登录后自动记入账号并参与全站排行榜！'}
                        </p>
                    )}

                    {drawerTab === 'bag' ? (
                        <div className="saudade-fishing-stash-view">
                            <div className="saudade-fishing-summary">
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.inventoryTotal}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'Total Fish' : '鱼篓总数'}</span>
                                </div>
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{myBagEntries.length}/{FISH_IDS.length}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'Species Held' : '拥有鱼种'}</span>
                                </div>
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.crabPinches}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'Crab Drops' : '螃蟹追回'}</span>
                                </div>
                            </div>
                            {myBagEntries.length === 0 ? (
                                <div className="saudade-fishing-lb-empty">
                                    {isEn
                                        ? 'Your fish basket is empty! Wait for Lingyue to whiff (10%) or reel up a crab to shake fish loose!'
                                        : '鱼篓里还是空的！触发 10% 扑空欧气，或钓只霸道大螃蟹夹哭泠月喵就能把鱼收进鱼篓啦～'}
                                </div>
                            ) : (
                                <ul className="saudade-fishing-stash-list">
                                    {myBagEntries.map(({item, count}) => {
                                        const meta = RARITY_META[item.rarity];
                                        return (
                                            <li key={item.id} className="saudade-fishing-stash-row">
                                                <span className="saudade-fishing-dex-icon">
                                                    <CatchSvgIcon id={item.id} size={40} />
                                                </span>
                                                <div className="saudade-fishing-stash-info">
                                                    <div className="saudade-fishing-stash-title">
                                                        <span>{isEn ? item.enName : item.name}</span>
                                                        <span className="saudade-fishing-rarity" style={{backgroundColor: meta.color}}>
                                                            {isEn ? meta.enLabel : meta.label}
                                                        </span>
                                                    </div>
                                                    <span className="saudade-fishing-dex-flavor">
                                                        {isEn ? item.enFlavor : item.flavor}
                                                    </span>
                                                </div>
                                                <span className="saudade-fishing-stash-count is-bag">×{count}</span>
                                            </li>
                                        );
                                    })}
                                </ul>
                            )}
                        </div>
                    ) : drawerTab === 'cat' ? (
                        <div className="saudade-fishing-stash-view">
                            <div className="saudade-fishing-summary">
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.stolenTotal}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'Held Now' : '当前囤货'}</span>
                                </div>
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.lifetimeStolen}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'Lifetime Snatched' : '历史共顺走'}</span>
                                </div>
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.crabPinches}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'Crab Pinches' : '被螃蟹夹哭'}</span>
                                </div>
                            </div>
                            <p className="saudade-fishing-lb-caption">
                                {isEn
                                    ? 'Lingyue hides snatched fish here. Reel up a Pinchy Red Crab to shake 0–3 fish back into your basket!'
                                    : '这里是泠月喵偷偷藏起来的私房鱼库！钓起霸道大螃蟹把她夹哭，就能趁乱夺回 0–3 条鱼～'}
                            </p>
                            {catStashEntries.length === 0 ? (
                                <div className="saudade-fishing-lb-empty">
                                    {isEn
                                        ? 'Lingyue’s secret stash is empty right now—either she hasn’t snatched any yet, or your crabs cleaned her out!'
                                        : '泠月喵兜里现在一条鱼也没有——要么还没开张，要么已经被你的大螃蟹洗劫一空啦喵！'}
                                </div>
                            ) : (
                                <ul className="saudade-fishing-stash-list">
                                    {catStashEntries.map(({item, count}) => {
                                        const meta = RARITY_META[item.rarity];
                                        return (
                                            <li key={item.id} className="saudade-fishing-stash-row">
                                                <span className="saudade-fishing-dex-icon">
                                                    <CatchSvgIcon id={item.id} size={40} />
                                                </span>
                                                <div className="saudade-fishing-stash-info">
                                                    <div className="saudade-fishing-stash-title">
                                                        <span>{isEn ? item.enName : item.name}</span>
                                                        <span className="saudade-fishing-rarity" style={{backgroundColor: meta.color}}>
                                                            {isEn ? meta.enLabel : meta.label}
                                                        </span>
                                                    </div>
                                                    <span className="saudade-fishing-dex-flavor">
                                                        {isEn ? item.enCatLine : item.catLine}
                                                    </span>
                                                </div>
                                                <span className="saudade-fishing-stash-count is-cat">×{count}</span>
                                            </li>
                                        );
                                    })}
                                </ul>
                            )}
                        </div>
                    ) : drawerTab === 'dex' ? (
                        <>
                            <div className="saudade-fishing-summary">
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.inventoryTotal}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'In My Bag' : '背包拥有'}</span>
                                </div>
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.stolenTotal}</span>
                                    <span className="saudade-fishing-stat-label">
                                        {isEn ? `Cat Stash (${stats.lifetimeStolen})` : `猫囤货 (累${stats.lifetimeStolen})`}
                                    </span>
                                </div>
                                <div className="saudade-fishing-stat-box">
                                    <span className="saudade-fishing-stat-num">{stats.crabPinches}</span>
                                    <span className="saudade-fishing-stat-label">{isEn ? 'Crab Pinches' : '螃蟹复仇'}</span>
                                </div>
                            </div>

                            <div className="saudade-fishing-dex-grid">
                                {CATCH_CATALOG.map(item => {
                                    const found = discoveredSet.has(item.id as CatchId);
                                    const meta = RARITY_META[item.rarity];
                                    const bagCount = item.kind === 'fish' ? (stats.inventoryCounts[item.id as FishId] ?? 0) : 0;
                                    const catCount = item.kind === 'fish' ? (stats.stolenCounts[item.id as FishId] ?? 0) : 0;
                                    return (
                                        <div key={item.id} className={`saudade-fishing-dex-card${found ? '' : ' is-locked'}`}>
                                            <div className="saudade-fishing-dex-top">
                                                <div className="saudade-fishing-dex-icon-row">
                                                    <span className="saudade-fishing-dex-icon">
                                                        <CatchSvgIcon id={item.id} size={38} />
                                                    </span>
                                                    <span className="saudade-fishing-dex-name">
                                                        {found ? (isEn ? item.enName : item.name) : '???'}
                                                    </span>
                                                </div>
                                                <span
                                                    className="saudade-fishing-rarity"
                                                    style={{backgroundColor: found ? meta.color : '#9c92a6'}}
                                                >
                                                    {isEn ? meta.enLabel : meta.label}
                                                </span>
                                            </div>
                                            <p className="saudade-fishing-dex-flavor">
                                                {found
                                                    ? isEn
                                                        ? item.enFlavor
                                                        : item.flavor
                                                    : isEn
                                                      ? 'Keep fishing to discover…'
                                                      : '继续垂钓解锁未知物种…'}
                                            </p>
                                            {found && item.kind === 'fish' && (
                                                <div className="saudade-fishing-dex-badges">
                                                    <span className="saudade-fishing-badge-bag">
                                                        {isEn ? `Bag ×${bagCount}` : `背包 ×${bagCount}`}
                                                    </span>
                                                    <span className="saudade-fishing-badge-cat">
                                                        {isEn ? `Cat ×${catCount}` : `被抢 ×${catCount}`}
                                                    </span>
                                                </div>
                                            )}
                                            {found && item.kind === 'crab' && (
                                                <div className="saudade-fishing-dex-badges">
                                                    <span className="saudade-fishing-badge-cat">
                                                        {isEn ? `Pinched ×${stats.crabPinches}` : `夹哭猫 ×${stats.crabPinches}`}
                                                    </span>
                                                </div>
                                            )}
                                        </div>
                                    );
                                })}
                            </div>
                        </>
                    ) : (
                        <>
                            <div className="saudade-fishing-lb-sorts">
                                {(
                                    [
                                        ['inventory', isEn ? 'Top Bag' : '背包榜'],
                                        ['stolen', isEn ? 'Most Snatched' : '被抢榜'],
                                        ['crab', isEn ? 'Crab Revenge' : '螃蟹复仇榜'],
                                    ] as const
                                ).map(([key, label]) => (
                                    <button
                                        key={key}
                                        type="button"
                                        className={`saudade-fishing-lb-sort${lbSort === key ? ' is-active' : ''}`}
                                        onClick={() => setLbSort(key)}
                                    >
                                        {label}
                                    </button>
                                ))}
                            </div>

                            <p className="saudade-fishing-lb-caption">
                                {lbSort === 'inventory'
                                    ? isEn
                                        ? 'Ranked by fish safely stored in your own bag'
                                        : '按钓手自己背包里成功保住的鱼数量排行'
                                    : lbSort === 'stolen'
                                      ? isEn
                                          ? 'Ranked by total fish snatched by Lingyue'
                                          : '按历史被泠月喵半空顺走的总鱼数排行'
                                      : isEn
                                        ? 'Ranked by times your crab pinched Lingyue to tears'
                                        : '按用霸道大螃蟹夹哭泠月喵的复仇次数排行'}
                            </p>

                            {lbLoading ? (
                                <div className="saudade-fishing-lb-empty">{isEn ? 'Loading leaderboard…' : '排行榜加载中…'}</div>
                            ) : lbError ? (
                                <div className="saudade-fishing-lb-empty">{lbError}</div>
                            ) : lbItems.length === 0 ? (
                                <div className="saudade-fishing-lb-empty">
                                    {lbSort === 'crab'
                                        ? isEn
                                            ? 'No one has pinched Lingyue with a crab yet—be the first!'
                                            : '还没有钓手用大螃蟹夹哭过泠月喵，快来抢先上榜！'
                                        : lbSort === 'stolen'
                                          ? isEn
                                              ? 'Lingyue hasn’t snatched any fish yet—cast a line!'
                                              : '泠月喵还没抢到任何鱼，快抛竿投喂她吧～'
                                          : isEn
                                            ? 'No fish in any angler’s bag yet—claim #1!'
                                            : '还没有钓手把鱼收入背包，快来抢占榜一！'}
                                </div>
                            ) : (
                                <ol className="saudade-fishing-lb-list">
                                    {lbItems.map(entry => {
                                        const avatarSrc = resolveApiAssetUrl(entry.avatar || '') || DEFAULT_AVATAR_URL;
                                        const primaryBadge =
                                            lbSort === 'inventory'
                                                ? isEn
                                                    ? `Bag ${entry.inventory_total}`
                                                    : `背包 ${entry.inventory_total} 条`
                                                : lbSort === 'stolen'
                                                  ? isEn
                                                      ? `Snatched ${entry.lifetime_stolen}`
                                                      : `被抢 ${entry.lifetime_stolen} 条`
                                                  : isEn
                                                    ? `Pinched ×${entry.crab_pinches}`
                                                    : `夹哭猫 ${entry.crab_pinches} 次`;
                                        const secondaryLine =
                                            lbSort === 'inventory'
                                                ? isEn
                                                    ? `Dex ${entry.discovered_count}/${CATCH_CATALOG.length}`
                                                    : `图鉴 ${entry.discovered_count}/${CATCH_CATALOG.length}`
                                                : lbSort === 'stolen'
                                                  ? isEn
                                                      ? `Cat holds ${entry.stolen_total} now`
                                                      : `猫当前囤 ${entry.stolen_total} 条`
                                                  : isEn
                                                    ? `Bag ${entry.inventory_total} · Dex ${entry.discovered_count}/${CATCH_CATALOG.length}`
                                                    : `背包 ${entry.inventory_total} 条 · 图鉴 ${entry.discovered_count}/${CATCH_CATALOG.length}`;
                                        return (
                                            <li key={entry.user_id} className="saudade-fishing-lb-row">
                                                <span
                                                    className={`saudade-fishing-lb-rank${entry.rank <= 3 ? ` is-top${entry.rank}` : ''}`}
                                                >
                                                    {entry.rank}
                                                </span>
                                                <img
                                                    className="saudade-fishing-lb-avatar"
                                                    src={avatarSrc}
                                                    alt={entry.nickname}
                                                    loading="lazy"
                                                    onError={ev => {
                                                        const img = ev.currentTarget;
                                                        if (!img.src.endsWith(DEFAULT_AVATAR_URL)) {
                                                            img.src = DEFAULT_AVATAR_URL;
                                                        }
                                                    }}
                                                />
                                                <div className="saudade-fishing-lb-info">
                                                    <span className="saudade-fishing-lb-name">{entry.nickname}</span>
                                                    <span className="saudade-fishing-lb-sub">{secondaryLine}</span>
                                                </div>
                                                <span className={`saudade-fishing-lb-badge is-${lbSort}`}>
                                                    {primaryBadge}
                                                </span>
                                            </li>
                                        );
                                    })}
                                </ol>
                            )}
                        </>
                    )}
                </aside>
            )}
        </div>
    );
}
