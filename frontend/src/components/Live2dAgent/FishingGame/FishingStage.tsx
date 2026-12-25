import {useCallback, useEffect, useRef, useState} from 'react';
import {readLocale, t, useLocale} from '../../../i18n';
import {
    CATCH_CATALOG,
    type CatchItem,
    EN_STALK_LINES,
    type FishingDex,
    RARITY_META,
    STALK_LINES,
    getUnlockedCount,
    loadFishingDex,
    pickLine,
    recordCatch,
    rollCatch,
    saveFishingDex,
} from './catalog';
import {playFishingSfx} from './sound';
import './FishingStage.css';

type Phase = 'aim' | 'waiting' | 'biting' | 'pouncing' | 'result';
type CatPose = 'stalk' | 'alert' | 'pounce' | 'catch' | 'disgust';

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

interface BgFish {
    x: number;
    yOffset: number;
    speed: number;
    size: number;
    dir: 1 | -1;
    phase: number;
}

interface FishingStageProps {
    onClose: () => void;
}

const SPRITE_URLS: Record<'stalk' | 'pounce' | 'catch' | 'disgust', string> = {
    stalk: '/mascot-fishing/stalk.webp',
    pounce: '/mascot-fishing/pounce.webp',
    catch: '/mascot-fishing/catch.webp',
    disgust: '/mascot-fishing/disgust.webp',
};

const WATER_HEIGHT_DESKTOP = 158;
const WATER_HEIGHT_MOBILE = 132;
const BITE_WINDOW_MS = 2300;
const POUNCE_DURATION_MS = 980;
const SNATCH_T = 0.56;
const RESULT_AUTO_RESET_MS = 2500;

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

function drawCatchGraphic(
    ctx: CanvasRenderingContext2D,
    item: CatchItem,
    x: number,
    y: number,
    rotation: number,
    now: number,
): void {
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(rotation);
    const s = item.scale;
    ctx.scale(s, s);

    if (!item.isTrash) {
        // Soft aura for epic / legendary fish
        if (item.rarity === 'epic' || item.rarity === 'legendary') {
            ctx.save();
            ctx.globalAlpha = 0.35 + Math.sin(now * 0.015) * 0.15;
            ctx.fillStyle = item.rarity === 'legendary' ? '#ffd95e' : '#ff9ad5';
            ctx.beginPath();
            ctx.arc(0, 0, 32, 0, Math.PI * 2);
            ctx.fill();
            ctx.restore();
        }
        // Tail fin
        const wag = Math.sin(now * 0.03) * 0.25;
        ctx.save();
        ctx.translate(-22, 0);
        ctx.rotate(wag);
        ctx.fillStyle = item.bodyColor;
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(-14, -12);
        ctx.lineTo(-10, 0);
        ctx.lineTo(-14, 12);
        ctx.closePath();
        ctx.fill();
        ctx.restore();

        // Fish body
        ctx.fillStyle = item.bodyColor;
        ctx.beginPath();
        ctx.ellipse(0, 0, 24, 13, 0, 0, Math.PI * 2);
        ctx.fill();

        // Belly highlight
        ctx.fillStyle = item.accentColor;
        ctx.beginPath();
        ctx.ellipse(2, 4, 16, 6.5, 0, 0, Math.PI * 2);
        ctx.fill();

        // Koi / Golden markings
        if (item.id === 'koi') {
            ctx.fillStyle = '#fff9f2';
            ctx.beginPath();
            ctx.arc(-6, -3, 6, 0, Math.PI * 2);
            ctx.arc(7, -4, 5, 0, Math.PI * 2);
            ctx.fill();
        }

        // Dorsal fin
        ctx.fillStyle = item.bodyColor;
        ctx.beginPath();
        ctx.moveTo(-6, -11);
        ctx.quadraticCurveTo(2, -22, 10, -10);
        ctx.closePath();
        ctx.fill();

        // Cute anime eye
        ctx.fillStyle = '#fff';
        ctx.beginPath();
        ctx.arc(13, -3, 4.2, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = '#1f2338';
        ctx.beginPath();
        ctx.arc(14, -3, 2.2, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = '#fff';
        ctx.beginPath();
        ctx.arc(14.8, -4, 0.9, 0, Math.PI * 2);
        ctx.fill();
    } else if (item.id === 'boot') {
        ctx.fillStyle = item.bodyColor;
        ctx.strokeStyle = item.accentColor;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.roundRect(-12, -20, 18, 28, 4);
        ctx.roundRect(-12, 2, 30, 13, 6);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = '#3a2419';
        ctx.fillRect(-13, 12, 32, 4);
    } else if (item.id === 'can') {
        ctx.fillStyle = item.bodyColor;
        ctx.strokeStyle = '#733140';
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.roundRect(-11, -17, 22, 34, 5);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = item.accentColor;
        ctx.fillRect(-11, -17, 22, 5);
        ctx.fillRect(-11, 12, 22, 5);
        ctx.fillStyle = '#fff';
        ctx.fillRect(-7, -3, 14, 6);
    } else {
        // Drifting 404 Signpost
        ctx.fillStyle = '#9e7c5a';
        ctx.fillRect(-2.5, 4, 5, 22);
        ctx.fillStyle = item.accentColor;
        ctx.strokeStyle = item.bodyColor;
        ctx.lineWidth = 2.5;
        ctx.beginPath();
        ctx.roundRect(-24, -18, 48, 24, 6);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = item.bodyColor;
        ctx.font = 'bold 13px system-ui, sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText('404', 0, -6);
    }

    ctx.restore();
}

export default function FishingStage({onClose}: FishingStageProps) {
    useLocale();
    const isEn = readLocale() === 'en';
    const lines = isEn ? EN_STALK_LINES : STALK_LINES;

    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const catRef = useRef<HTMLDivElement | null>(null);

    const [dark, setDark] = useState(isDarkTheme);
    const [phase, setPhase] = useState<Phase>('aim');
    const [catPose, setCatPose] = useState<CatPose>('stalk');
    const [speech, setSpeech] = useState<string>(() => pickLine(lines.aim));
    const [dex, setDex] = useState<FishingDex>(() => loadFishingDex());
    const [dexOpen, setDexOpen] = useState(false);
    const [muted, setMuted] = useState(false);
    const [lastResult, setLastResult] = useState<CatchItem | null>(null);

    // Preload all 4 transparent maid catgirl sprites as soon as stage mounts
    useEffect(() => {
        Object.values(SPRITE_URLS).forEach(url => {
            const img = new Image();
            img.src = url;
        });
    }, []);

    // Track dark mode changes dynamically
    useEffect(() => {
        const update = () => setDark(isDarkTheme());
        window.addEventListener('darkmode-change', update);
        return () => window.removeEventListener('darkmode-change', update);
    }, []);

    // Plan A handoff: smoothly hide Live2D canvas while fishing, restore cleanly on exit
    useEffect(() => {
        document.body.classList.add('saudade-fishing-active');
        const onKeyDown = (ev: KeyboardEvent) => {
            if (ev.key === 'Escape') {
                ev.preventDefault();
                onClose();
            }
        };
        window.addEventListener('keydown', onKeyDown);
        return () => {
            document.body.classList.remove('saudade-fishing-active');
            window.removeEventListener('keydown', onKeyDown);
        };
    }, [onClose]);

    // Mutable high-frequency animation state (kept outside React state for 60fps Canvas)
    const simRef = useRef({
        phase: 'aim' as Phase,
        dark: isDarkTheme(),
        muted: false,
        pointerX: typeof window !== 'undefined' ? window.innerWidth * 0.62 : 760,
        pointerY: typeof window !== 'undefined' ? window.innerHeight * 0.68 : 540,
        bobberX: typeof window !== 'undefined' ? window.innerWidth * 0.62 : 760,
        bobberY: typeof window !== 'undefined' ? window.innerHeight - 90 : 620,
        bobberDip: 0,
        biteAt: 0,
        biteDeadline: 0,
        pounceStartAt: 0,
        snatchedTriggered: false,
        resultUntil: 0,
        currentCatch: null as CatchItem | null,
        catX: 118,
        catY: typeof window !== 'undefined' ? window.innerHeight - 170 : 520,
        catBaseX: 118,
        catStartX: 118,
        catStartY: typeof window !== 'undefined' ? window.innerHeight - 170 : 520,
        catTargetX: 118,
        catTargetY: typeof window !== 'undefined' ? window.innerHeight - 170 : 520,
        catFlip: 1 as 1 | -1,
        catRot: 0,
        fishApexX: 400,
        fishApexY: 280,
        trashVx: 0,
        trashVy: 0,
        trashX: 0,
        trashY: 0,
        trashRot: 0,
        trashActive: false,
        particles: [] as Particle[],
        bgFish: Array.from({length: 6}, (_, idx): BgFish => ({
            x: (idx + 1) * 180,
            yOffset: 42 + (idx % 3) * 32,
            speed: 0.45 + (idx % 4) * 0.22,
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
            if (list.length > 140) list.splice(0, list.length - 140);
        },
        [],
    );

    const resetToAim = useCallback(
        (customSpeech?: string) => {
            const s = simRef.current;
            s.phase = 'aim';
            s.bobberDip = 0;
            s.currentCatch = null;
            s.trashActive = false;
            setPhase('aim');
            setCatPose('stalk');
            setLastResult(null);
            setSpeech(customSpeech ?? pickLine(isEn ? EN_STALK_LINES.aim : STALK_LINES.aim));
        },
        [isEn],
    );

    const handleStageInteract = useCallback(
        (clientX: number, clientY: number) => {
            if (dexOpen) {
                setDexOpen(false);
                return;
            }
            const s = simRef.current;
            const now = performance.now();
            const w = window.innerWidth;
            const h = window.innerHeight;
            const waterH = w <= 640 ? WATER_HEIGHT_MOBILE : WATER_HEIGHT_DESKTOP;
            const waterTop = h - waterH;

            if (s.phase === 'aim' || s.phase === 'result') {
                const targetX = Math.max(84, Math.min(w - 56, clientX));
                const targetY = Math.max(waterTop + 26, Math.min(h - 26, Math.max(clientY, waterTop + 34)));
                s.bobberX = targetX;
                s.bobberY = targetY;
                s.bobberDip = 0;
                s.phase = 'waiting';
                s.biteAt = now + 1700 + Math.random() * 2600;
                s.biteDeadline = 0;
                s.trashActive = false;
                s.currentCatch = null;
                setLastResult(null);
                setPhase('waiting');
                setCatPose('stalk');
                setSpeech(pickLine(isEn ? EN_STALK_LINES.waiting : STALK_LINES.waiting));
                spawnParticles(targetX, targetY, 'ring', 2, s.dark ? '#8cd6ff' : '#ffffff');
                spawnParticles(targetX, targetY, 'drop', 8, s.dark ? '#7cc5f5' : '#bfe8ff');
                playFishingSfx('cast', s.muted);
                return;
            }

            if (s.phase === 'biting') {
                const item = rollCatch();
                s.currentCatch = item;
                s.phase = 'pouncing';
                s.pounceStartAt = now;
                s.snatchedTriggered = false;
                s.bobberDip = 0;

                // Pick dramatic mid-air apex above the water
                s.fishApexX = Math.max(110, Math.min(w - 110, s.bobberX * 0.78 + s.catX * 0.22));
                s.fishApexY = Math.max(145, waterTop - Math.min(220, h * 0.28));

                s.catStartX = s.catX;
                s.catStartY = s.catY;
                // Land slightly past the apex back toward the shoreline
                const shoreY = waterTop - 52;
                s.catTargetX = Math.max(96, Math.min(w - 108, s.fishApexX + (s.fishApexX >= s.catStartX ? 46 : -46)));
                s.catTargetY = shoreY;
                s.catFlip = s.fishApexX >= s.catStartX ? 1 : -1;

                setPhase('pouncing');
                setCatPose('pounce');
                setSpeech(isEn ? 'POUNCE!!' : '看本喵飞扑拦截！！');
                spawnParticles(s.bobberX, s.bobberY, 'drop', 14, s.dark ? '#89d4ff' : '#d2f1ff');
                playFishingSfx('pounce', s.muted);
            }
        },
        [dexOpen, isEn, spawnParticles],
    );

    // Spacebar shortcut to cast / reel when playing
    useEffect(() => {
        const onKey = (ev: KeyboardEvent) => {
            if (ev.code === 'Space') {
                ev.preventDefault();
                const s = simRef.current;
                handleStageInteract(s.pointerX, s.pointerY);
            }
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, [handleStageInteract]);

    // Main 60fps animation loop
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
            const waterH = w <= 640 ? WATER_HEIGHT_MOBILE : WATER_HEIGHT_DESKTOP;
            const s = simRef.current;
            s.catBaseX = Math.max(88, Math.min(150, w * 0.14));
            if (s.phase === 'aim' || s.phase === 'waiting' || s.phase === 'biting') {
                s.catY = h - waterH - 52;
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
                const waterH = w <= 640 ? WATER_HEIGHT_MOBILE : WATER_HEIGHT_DESKTOP;
                const waterTop = h - waterH;
                const s = simRef.current;

                ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
                ctx.clearRect(0, 0, w, h);

                // ── State transitions ──
                if (s.phase === 'waiting' && now >= s.biteAt) {
                    s.phase = 'biting';
                    s.biteDeadline = now + BITE_WINDOW_MS;
                    s.bobberDip = 18;
                    setPhase('biting');
                    setCatPose('alert');
                    setSpeech(pickLine(isEn ? EN_STALK_LINES.biting : STALK_LINES.biting));
                    spawnParticles(s.bobberX, s.bobberY, 'ring', 3, '#ffcf6e');
                    spawnParticles(s.bobberX, s.bobberY, 'drop', 12, s.dark ? '#8cd8ff' : '#d6f2ff');
                    playFishingSfx('bite', s.muted);
                } else if (s.phase === 'biting' && now >= s.biteDeadline) {
                    playFishingSfx('miss', s.muted);
                    resetToAim(pickLine(isEn ? EN_STALK_LINES.miss : STALK_LINES.miss));
                }

                // ── Cat movement & pose transforms ──
                const shoreY = waterTop - 52;
                if (s.phase === 'aim') {
                    s.catX += (s.catBaseX - s.catX) * Math.min(1, dt * 4.5);
                    s.catY += (shoreY - s.catY) * Math.min(1, dt * 6);
                    s.catFlip = s.pointerX >= s.catX ? 1 : -1;
                    s.catRot = 0;
                } else if (s.phase === 'waiting' || s.phase === 'biting') {
                    // Creep gently closer to the bobber along the shoreline while keeping stalking distance
                    const desiredOffset = s.bobberX > w * 0.45 ? -155 : 155;
                    const desiredX = Math.max(86, Math.min(w - 104, s.bobberX + desiredOffset));
                    const creepSpeed = s.phase === 'biting' ? 2.8 : 1.35;
                    s.catX += (desiredX - s.catX) * Math.min(1, dt * creepSpeed);
                    s.catY += (shoreY - s.catY) * Math.min(1, dt * 6);
                    s.catFlip = s.bobberX >= s.catX ? 1 : -1;
                    s.catRot = 0;
                } else if (s.phase === 'pouncing') {
                    const u = Math.min(1, (now - s.pounceStartAt) / POUNCE_DURATION_MS);
                    // Bezier flight arc: passes right through the fish apex around u = SNATCH_T
                    const ctrlX = s.fishApexX;
                    const ctrlY = Math.min(s.catStartY, s.fishApexY) - 115;
                    s.catX = quadBezier(s.catStartX, ctrlX, s.catTargetX, u);
                    s.catY = quadBezier(s.catStartY, ctrlY, s.catTargetY, u);
                    s.catRot = u < SNATCH_T ? -14 * s.catFlip : (u - SNATCH_T) * 26 * s.catFlip;

                    // Trigger mid-air snatch collision!
                    if (u >= SNATCH_T && !s.snatchedTriggered && s.currentCatch) {
                        s.snatchedTriggered = true;
                        const caught = s.currentCatch;
                        if (caught.isTrash) {
                            setCatPose('disgust');
                            setSpeech(isEn ? caught.enCatLine : caught.catLine);
                            s.trashActive = true;
                            s.trashX = s.fishApexX;
                            s.trashY = s.fishApexY;
                            s.trashVx = s.catFlip * 5.2;
                            s.trashVy = -7.8;
                            s.trashRot = 0;
                            spawnParticles(s.fishApexX, s.fishApexY, 'sparkle', 14, '#c0b2cc');
                            playFishingSfx('trash', s.muted);
                        } else {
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
                        setDex(prev => {
                            const updated = recordCatch(prev, caught);
                            saveFishingDex(updated);
                            return updated;
                        });
                        setLastResult(caught);
                    }

                    if (u >= 1) {
                        s.phase = 'result';
                        s.catRot = 0;
                        s.resultUntil = now + RESULT_AUTO_RESET_MS;
                        setPhase('result');
                    }
                } else if (s.phase === 'result') {
                    // Trot proudly back toward the left perch if holding a fish
                    if (s.currentCatch && !s.currentCatch.isTrash) {
                        const targetPerch = Math.max(96, s.catBaseX + 18);
                        if (Math.abs(targetPerch - s.catX) > 4) {
                            s.catFlip = targetPerch >= s.catX ? 1 : -1;
                            s.catX += (targetPerch - s.catX) * Math.min(1, dt * 2.2);
                        }
                    }
                    s.catY += (shoreY - s.catY) * Math.min(1, dt * 6);
                    if (now >= s.resultUntil) {
                        resetToAim();
                    }
                }

                // ── Update DOM sprite transform directly for butter-smooth 60fps ──
                if (catRef.current) {
                    const halfW = w <= 640 ? 74 : 98;
                    const spriteH = w <= 640 ? 148 : 196;
                    catRef.current.style.transform = `translate3d(${(s.catX - halfW).toFixed(1)}px, ${(s.catY - spriteH + 56).toFixed(1)}px, 0) scaleX(${s.catFlip}) rotate(${s.catRot.toFixed(1)}deg)`;
                    // Keep speech bubble un-mirrored even when sprite flips left!
                    const bubble = catRef.current.querySelector<HTMLElement>('.saudade-fishing-speech');
                    if (bubble) {
                        bubble.style.transform = `translateX(-50%) scaleX(${s.catFlip})`;
                    }
                }

                // ── Draw translucent bottom water band ──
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
                        Math.sin(x * 0.014 + now * 0.0024) * 5.5 +
                        Math.cos(x * 0.028 - now * 0.0018) * 2.5;
                    ctx.lineTo(x, waterTop + wave);
                }
                ctx.lineTo(w, h);
                ctx.closePath();
                ctx.fillStyle = grad;
                ctx.fill();

                // Soft foam crest line
                ctx.beginPath();
                for (let x = 0; x <= w; x += 18) {
                    const wave =
                        Math.sin(x * 0.014 + now * 0.0024) * 5.5 +
                        Math.cos(x * 0.028 - now * 0.0018) * 2.5;
                    if (x === 0) ctx.moveTo(x, waterTop + wave);
                    else ctx.lineTo(x, waterTop + wave);
                }
                ctx.strokeStyle = s.dark ? 'rgba(166, 224, 255, 0.5)' : 'rgba(255, 255, 255, 0.82)';
                ctx.lineWidth = 2.6;
                ctx.stroke();

                // Gliding underwater fish silhouettes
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

                // ── Draw Fishing Rod & Line ──
                const rodBaseX = Math.min(w - 20, Math.max(w * 0.72, s.pointerX + 135));
                const rodBaseY = h + 12;
                const aimX = s.phase === 'aim' ? s.pointerX : s.bobberX;
                const tipPull = s.phase === 'biting' ? 28 + Math.sin(now * 0.04) * 8 : s.phase === 'pouncing' ? -24 : 0;
                const rodTipX = Math.max(60, Math.min(w - 40, aimX + 42));
                const rodTipY = Math.max(120, waterTop - 165 + tipPull);
                const rodCtrlX = (rodBaseX + rodTipX) * 0.5 + 32;
                const rodCtrlY = (rodBaseY + rodTipY) * 0.5 - 38;

                // Rod shaft
                ctx.save();
                ctx.lineCap = 'round';
                ctx.beginPath();
                ctx.moveTo(rodBaseX, rodBaseY);
                ctx.quadraticCurveTo(rodCtrlX, rodCtrlY, rodTipX, rodTipY);
                ctx.strokeStyle = s.dark ? '#d4a373' : '#8b5a2b';
                ctx.lineWidth = 6.5;
                ctx.stroke();
                ctx.beginPath();
                ctx.moveTo(rodBaseX, rodBaseY);
                ctx.quadraticCurveTo(rodCtrlX, rodCtrlY, rodTipX, rodTipY);
                ctx.strokeStyle = s.dark ? '#f6d6ad' : '#c9935b';
                ctx.lineWidth = 2.2;
                ctx.stroke();
                ctx.restore();

                // Fishing line & bobber
                if (s.phase === 'aim') {
                    // Gently dangling hook under rod tip
                    const hookY = rodTipY + 62 + Math.sin(now * 0.005) * 4;
                    ctx.beginPath();
                    ctx.moveTo(rodTipX, rodTipY);
                    ctx.quadraticCurveTo(rodTipX + 6, (rodTipY + hookY) * 0.5, rodTipX, hookY);
                    ctx.strokeStyle = s.dark ? 'rgba(225, 240, 255, 0.72)' : 'rgba(65, 86, 112, 0.65)';
                    ctx.lineWidth = 1.4;
                    ctx.stroke();

                    // Target ripple hint on water
                    const hintX = Math.max(84, Math.min(w - 56, s.pointerX));
                    const hintY = waterTop + 54;
                    ctx.save();
                    ctx.strokeStyle = s.dark ? 'rgba(180, 232, 255, 0.55)' : 'rgba(255, 255, 255, 0.82)';
                    ctx.setLineDash([5, 5]);
                    ctx.lineWidth = 1.6;
                    ctx.beginPath();
                    ctx.ellipse(hintX, hintY, 20, 7.5, 0, 0, Math.PI * 2);
                    ctx.stroke();
                    ctx.restore();
                } else if (s.phase === 'waiting' || s.phase === 'biting') {
                    const floatWave = Math.sin(now * 0.0045) * 3.5;
                    const biteJitter = s.phase === 'biting' ? Math.sin(now * 0.065) * 4.5 : 0;
                    const by = s.bobberY + floatWave + (s.phase === 'biting' ? 12 + Math.sin(now * 0.05) * 5 : 0);
                    const bx = s.bobberX + biteJitter;

                    // Line
                    ctx.beginPath();
                    ctx.moveTo(rodTipX, rodTipY);
                    const sag = s.phase === 'biting' ? 0 : 18;
                    ctx.quadraticCurveTo((rodTipX + bx) * 0.5, (rodTipY + by) * 0.5 + sag, bx, by - 7);
                    ctx.strokeStyle = s.dark ? 'rgba(228, 244, 255, 0.78)' : 'rgba(56, 78, 106, 0.68)';
                    ctx.lineWidth = 1.5;
                    ctx.stroke();

                    // Water ring around bobber
                    ctx.strokeStyle = s.phase === 'biting' ? 'rgba(255, 220, 110, 0.85)' : 'rgba(255, 255, 255, 0.65)';
                    ctx.lineWidth = 1.8;
                    ctx.beginPath();
                    const ringR = 13 + ((now * 0.025) % 14);
                    ctx.ellipse(bx, by + 4, ringR, ringR * 0.36, 0, 0, Math.PI * 2);
                    ctx.stroke();

                    // Classic red-and-white fishing bobber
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
                    // Antenna pin
                    ctx.beginPath();
                    ctx.moveTo(0, -9);
                    ctx.lineTo(0, -16);
                    ctx.strokeStyle = '#ffd65c';
                    ctx.lineWidth = 2.2;
                    ctx.stroke();
                    ctx.restore();

                    // Pulsing exclamation cue above bobber when biting
                    if (s.phase === 'biting') {
                        ctx.save();
                        const pop = 1 + Math.sin(now * 0.03) * 0.16;
                        ctx.translate(bx, by - 38);
                        ctx.scale(pop, pop);
                        ctx.fillStyle = '#ff5474';
                        ctx.beginPath();
                        ctx.arc(0, 0, 15, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.fillStyle = '#fff';
                        ctx.font = '900 18px system-ui, sans-serif';
                        ctx.textAlign = 'center';
                        ctx.textBaseline = 'middle';
                        ctx.fillText('!', 0, 1);
                        ctx.restore();
                    }
                } else if (s.phase === 'pouncing' && s.currentCatch && !s.snatchedTriggered) {
                    // Draw flying fish/trash arcing from water straight to mid-air apex before Lingyue snatches it!
                    const u = Math.min(1, (now - s.pounceStartAt) / (POUNCE_DURATION_MS * SNATCH_T));
                    const fx = quadBezier(s.bobberX, (s.bobberX + s.fishApexX) * 0.5, s.fishApexX, u);
                    const fy = quadBezier(s.bobberY, s.fishApexY - 70, s.fishApexY, u);

                    // Taut line snapping upward with the fish
                    ctx.beginPath();
                    ctx.moveTo(rodTipX, rodTipY);
                    ctx.lineTo(fx, fy);
                    ctx.strokeStyle = s.dark ? 'rgba(228, 244, 255, 0.7)' : 'rgba(56, 78, 106, 0.58)';
                    ctx.lineWidth = 1.4;
                    ctx.stroke();

                    drawCatchGraphic(ctx, s.currentCatch, fx, fy, -0.5 + u * 0.8, now);
                }

                // Tossed-away trash spinning off screen after disgust recoil
                if (s.trashActive && s.currentCatch) {
                    s.trashX += s.trashVx;
                    s.trashY += s.trashVy;
                    s.trashVy += 0.36;
                    s.trashRot += 0.24 * s.catFlip;
                    drawCatchGraphic(ctx, s.currentCatch, s.trashX, s.trashY, s.trashRot, now);
                    if (s.trashY > h + 80) s.trashActive = false;
                }

                // ── Update & Draw Particles ──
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
    }, [isEn, resetToAim, spawnParticles]);

    const activeSpriteUrl =
        catPose === 'pounce'
            ? SPRITE_URLS.pounce
            : catPose === 'catch'
              ? SPRITE_URLS.catch
              : catPose === 'disgust'
                ? SPRITE_URLS.disgust
                : SPRITE_URLS.stalk;

    const unlocked = getUnlockedCount(dex);

    return (
        <div
            className={`saudade-fishing-stage${dark ? ' is-dark' : ''}${phase === 'aim' ? ' is-aiming' : ''}${phase === 'biting' ? ' is-biting' : ''}`}
            role="dialog"
            aria-label={t('泠月喵钓鱼小游戏')}
            onPointerMove={ev => {
                simRef.current.pointerX = ev.clientX;
                simRef.current.pointerY = ev.clientY;
            }}
            onPointerDown={ev => {
                // Ignore clicks on HUD / Dex controls
                if ((ev.target as HTMLElement | null)?.closest('.saudade-fishing-hud, .saudade-fishing-dex')) return;
                handleStageInteract(ev.clientX, ev.clientY);
            }}
        >
            <canvas ref={canvasRef} className="saudade-fishing-canvas" />

            {/* Cat-Mode Maid Lingyue Sprite Layer */}
            <div ref={catRef} className={`saudade-fishing-cat pose-${catPose}`} aria-hidden="true">
                {speech && <div className="saudade-fishing-speech">{speech}</div>}
                <img className="saudade-fishing-cat-img" src={activeSpriteUrl} alt="" draggable={false} />
            </div>

            {/* Action Prompt Pill */}
            {phase === 'aim' && (
                <div className="saudade-fishing-prompt">
                    {isEn ? 'Click anywhere on the water to cast (or press Space)' : '点击下方水面抛竿钓鱼（也可按空格键）'}
                </div>
            )}
            {phase === 'biting' && (
                <div className="saudade-fishing-prompt is-bite">
                    {isEn ? 'Bite! Click anywhere or press Space to reel!' : '咬钩了！快点击屏幕或按空格提竿！'}
                </div>
            )}

            {/* Catch Result Banner */}
            {lastResult && (
                <div className="saudade-fishing-result" role="status" aria-live="polite">
                    <div className="saudade-fishing-result-header">
                        <span
                            className="saudade-fishing-rarity"
                            style={{backgroundColor: RARITY_META[lastResult.rarity].color}}
                        >
                            {isEn ? RARITY_META[lastResult.rarity].enLabel : RARITY_META[lastResult.rarity].label}
                        </span>
                        <span className="saudade-fishing-result-title">
                            {isEn ? lastResult.enName : lastResult.name}
                        </span>
                    </div>
                    <p className="saudade-fishing-result-sub">
                        {lastResult.isTrash
                            ? isEn
                                ? 'Lingyue rejected it in disgust! Click to cast again.'
                                : '泠月喵嫌弃地一脚踢飞了！点击水面继续抛竿'
                            : isEn
                              ? `Snatched by Lingyue! (Stolen ×${dex.counts[lastResult.id] ?? 1})`
                              : `已被泠月喵半空抢走！（累计顺走 ${dex.counts[lastResult.id] ?? 1} 条）`}
                    </p>
                </div>
            )}

            {/* Top-Right Compact HUD */}
            <div className="saudade-fishing-hud">
                <div className="saudade-fishing-pill" title={isEn ? 'Fish snatched by Lingyue' : '被泠月喵顺走的鱼总数'}>
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.9" aria-hidden="true">
                        <path d="M6.5 12c2.5-4.5 7.5-5.5 12.5-2.5-1.5 1.8-1.5 3.2 0 5-5 3-10 2-12.5-2.5ZM6.5 12 3 9v6l3.5-3ZM14.5 11h.01" />
                    </svg>
                    <span>
                        {isEn ? `Snatched: ${dex.stolenTotal}` : `被抢走 ${dex.stolenTotal} 条`}
                    </span>
                </div>

                <button
                    type="button"
                    className="saudade-fishing-btn"
                    aria-expanded={dexOpen}
                    onClick={ev => {
                        ev.stopPropagation();
                        setDexOpen(open => !open);
                    }}
                >
                    {isEn ? `Fish Dex (${unlocked}/${CATCH_CATALOG.length})` : `抢鱼图鉴 (${unlocked}/${CATCH_CATALOG.length})`}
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

            {/* Snatched Fish Dex Popover */}
            {dexOpen && (
                <aside
                    className="saudade-fishing-dex"
                    aria-label={isEn ? 'Snatched Fish Collection' : '泠月喵抢鱼图鉴'}
                    onPointerDown={ev => ev.stopPropagation()}
                >
                    <div className="saudade-fishing-dex-head">
                        <h3>{isEn ? 'Lingyue’s Snatched Fish Dex' : '泠月喵战利品图鉴'}</h3>
                        <span className="saudade-fishing-dex-count">
                            {unlocked}/{CATCH_CATALOG.length}
                        </span>
                    </div>
                    <div className="saudade-fishing-dex-grid">
                        {CATCH_CATALOG.map(item => {
                            const count = dex.counts[item.id] ?? 0;
                            const found = count > 0;
                            const meta = RARITY_META[item.rarity];
                            return (
                                <div key={item.id} className={`saudade-fishing-dex-card${found ? '' : ' is-locked'}`}>
                                    <div className="saudade-fishing-dex-top">
                                        <span className="saudade-fishing-dex-name">
                                            {found ? (isEn ? item.enName : item.name) : '???'}
                                        </span>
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
                                              : '继续钓鱼解锁未知图鉴…'}
                                    </p>
                                    {found && (
                                        <span className="saudade-fishing-dex-count">
                                            {item.isTrash
                                                ? isEn
                                                    ? `Rejected ×${count}`
                                                    : `嫌弃 ×${count}`
                                                : isEn
                                                  ? `Snatched ×${count}`
                                                  : `被抢 ×${count}`}
                                        </span>
                                    )}
                                </div>
                            );
                        })}
                    </div>
                </aside>
            )}
        </div>
    );
}
