import type {Direction} from './catalog';

export interface DredgeArcSegment {
    /** Start angle in degrees [0, 360), where 0° is 12 o'clock and increases clockwise. */
    startDeg: number;
    /** Total catchable green arc span in degrees. */
    spanDeg: number;
    /** Centered golden perfect-hit sub-arc start in degrees. */
    goldStartDeg: number;
    /** Centered golden perfect-hit sub-arc span in degrees. */
    goldSpanDeg: number;
}

export interface DredgeRing {
    /** 0 = outermost ring, increasing inward toward the center core. */
    index: number;
    /** Radius ratio relative to wheel max radius (e.g. 0.88 down to 0.34). */
    radiusRatio: number;
    /** Catchable green/gold arc segments on this ring. */
    segments: DredgeArcSegment[];
    /** Pointer angular speed in degrees per second while on this ring. */
    speedDegPerSec: number;
    /** Sweep direction: 1 = clockwise, -1 = counter-clockwise. */
    direction: 1 | -1;
    /** True once the player has cleared this ring and stepped inward. */
    cleared: boolean;
}

export interface DredgeFeedback {
    kind: 'hit' | 'perfect' | 'miss';
    ringIndex: number;
    at: number;
}

export interface DredgeWheelState {
    rings: DredgeRing[];
    /** Current active ring index (0 = outermost). Equals `rings.length` once all rings are cleared. */
    activeRing: number;
    /** Current sweeping needle angle in degrees [0, 360), 0° = 12 o'clock. */
    pointerDeg: number;
    /** Brief lockout timestamp (ms) after a missed click to prevent blind spam-clicking. */
    cooldownUntil: number;
    /** Last hit/miss feedback for ring flash & floating cue. */
    lastFeedback: DredgeFeedback | null;
    /** Total challenge window (ms). */
    windowMs: number;
}

export type DredgeTapResult =
    | {kind: 'ignored'}
    | {kind: 'miss'; penaltyMs: number}
    | {kind: 'hit' | 'perfect'; completed: boolean; nextRing: number; bonusMs: number};

const EDGE_FORGIVENESS_DEG = 3.5;
export const DREDGE_MISS_PENALTY_MS = 550;
export const DREDGE_MISS_COOLDOWN_MS = 260;
export const DREDGE_PERFECT_BONUS_MS = 350;

const DIR_SEED_OFFSET: Record<Direction, number> = {
    up: 22,
    right: 68,
    down: 118,
    left: 164,
};

export function normalizeDeg(deg: number): number {
    const m = deg % 360;
    return m < 0 ? m + 360 : m;
}

export function isAngleInArc(angleDeg: number, startDeg: number, spanDeg: number, toleranceDeg = 0): boolean {
    const a = normalizeDeg(angleDeg);
    const start = normalizeDeg(startDeg - toleranceDeg);
    const effectiveSpan = Math.min(360, spanDeg + toleranceDeg * 2);
    const delta = normalizeDeg(a - start);
    return delta <= effectiveSpan;
}

/**
 * Build a Dredge-inspired concentric-ring wheel derived from the cast challenge.
 * Outer ring (index 0) -> inner rings (index N-1): each successful tap in a green/gold segment
 * steps inward one ring until the core is reached.
 */
export function createDredgeWheel(sequence: Direction[], windowMs: number): DredgeWheelState {
    const count = Math.max(2, Math.min(4, sequence.length || 2));
    const radiusPresets: Record<number, number[]> = {
        2: [0.84, 0.54],
        3: [0.88, 0.64, 0.40],
        4: [0.90, 0.70, 0.50, 0.31],
    };
    const radii = radiusPresets[count] ?? radiusPresets[3];

    const rings: DredgeRing[] = Array.from({length: count}, (_, idx) => {
        const dirToken = sequence[idx] ?? 'up';
        const direction: 1 | -1 = idx % 2 === 0 ? 1 : -1;
        // Progressive Dredge rhythm: outermost ring is welcoming, inner rings speed up briskly.
        const speedDegPerSec = 132 + idx * 28 + (count >= 4 ? 14 : 0);
        // Outer ring always starts safely ahead of 0° so the player gets a fair first sweep.
        const seed = DIR_SEED_OFFSET[dirToken] ?? 45;
        const primarySpan = count >= 4 ? Math.max(36, 48 - idx * 4) : Math.max(40, 52 - idx * 5);
        const primaryStart =
            idx === 0
                ? normalizeDeg(58 + (seed % 72))
                : normalizeDeg(seed + idx * 97 + (direction === -1 ? 40 : 0));

        const makeSegment = (start: number, span: number): DredgeArcSegment => {
            const goldSpan = Math.max(12, Math.round(span * 0.3));
            const goldStart = normalizeDeg(start + (span - goldSpan) * 0.5);
            return {
                startDeg: normalizeDeg(start),
                spanDeg: span,
                goldStartDeg: goldStart,
                goldSpanDeg: goldSpan,
            };
        };

        // Outer & middle rings feature 2 opposite catch zones (classic Dredge cadence);
        // innermost 4th ring (epic/legendary) has 1 focused high-tension zone.
        const segments: DredgeArcSegment[] = [makeSegment(primaryStart, primarySpan)];
        if (idx < count - 1 || count <= 2) {
            const secondSpan = Math.max(32, primarySpan - 6);
            const secondStart = normalizeDeg(primaryStart + 180 + ((idx % 2 === 0 ? 16 : -16)));
            segments.push(makeSegment(secondStart, secondSpan));
        }

        return {
            index: idx,
            radiusRatio: radii[idx] ?? Math.max(0.3, 0.88 - idx * 0.2),
            segments,
            speedDegPerSec,
            direction,
            cleared: false,
        };
    });

    return {
        rings,
        activeRing: 0,
        pointerDeg: 0,
        cooldownUntil: 0,
        lastFeedback: null,
        windowMs,
    };
}

/** Advance sweeping pointer angle according to the currently active ring's speed & direction. */
export function advanceDredgeWheel(state: DredgeWheelState, dtSec: number): void {
    const ring = state.rings[state.activeRing];
    if (!ring) return;
    state.pointerDeg = normalizeDeg(state.pointerDeg + ring.direction * ring.speedDegPerSec * dtSec);
}

/** Evaluate a player click / Space tap against the active concentric ring. */
export function evaluateDredgeTap(state: DredgeWheelState, nowMs: number): DredgeTapResult {
    const ring = state.rings[state.activeRing];
    if (!ring) return {kind: 'ignored'};
    if (nowMs < state.cooldownUntil) return {kind: 'ignored'};

    for (const seg of ring.segments) {
        if (isAngleInArc(state.pointerDeg, seg.goldStartDeg, seg.goldSpanDeg, 2)) {
            ring.cleared = true;
            const ringIdx = state.activeRing;
            state.activeRing += 1;
            state.lastFeedback = {kind: 'perfect', ringIndex: ringIdx, at: nowMs};
            return {
                kind: 'perfect',
                completed: state.activeRing >= state.rings.length,
                nextRing: state.activeRing,
                bonusMs: DREDGE_PERFECT_BONUS_MS,
            };
        }
        if (isAngleInArc(state.pointerDeg, seg.startDeg, seg.spanDeg, EDGE_FORGIVENESS_DEG)) {
            ring.cleared = true;
            const ringIdx = state.activeRing;
            state.activeRing += 1;
            state.lastFeedback = {kind: 'hit', ringIndex: ringIdx, at: nowMs};
            return {
                kind: 'hit',
                completed: state.activeRing >= state.rings.length,
                nextRing: state.activeRing,
                bonusMs: 0,
            };
        }
    }

    state.cooldownUntil = nowMs + DREDGE_MISS_COOLDOWN_MS;
    state.lastFeedback = {kind: 'miss', ringIndex: state.activeRing, at: nowMs};
    return {kind: 'miss', penaltyMs: DREDGE_MISS_PENALTY_MS};
}

/**
 * Draw the Dredge concentric-ring fishing wheel onto a HiDPI canvas.
 * Renders outer countdown bezel, concentric dark tracks, emerald/gold sweet arcs,
 * locked cleared rings, inward step flash, and sweeping luminous pointer beam.
 */
export function drawDredgeWheel(
    ctx: CanvasRenderingContext2D,
    size: number,
    state: DredgeWheelState,
    timeRatio: number,
    nowMs: number,
    dark: boolean,
): void {
    const cx = size * 0.5;
    const cy = size * 0.5;
    const maxR = size * 0.42;
    const clampedRatio = Math.max(0, Math.min(1, timeRatio));

    ctx.clearRect(0, 0, size, size);

    // Subtle abyssal backing disc
    ctx.save();
    const bgGrad = ctx.createRadialGradient(cx, cy, maxR * 0.1, cx, cy, maxR * 1.12);
    if (dark) {
        bgGrad.addColorStop(0, 'rgba(15, 26, 40, 0.92)');
        bgGrad.addColorStop(1, 'rgba(10, 18, 30, 0.96)');
    } else {
        bgGrad.addColorStop(0, 'rgba(24, 38, 56, 0.92)');
        bgGrad.addColorStop(1, 'rgba(14, 24, 38, 0.96)');
    }
    ctx.fillStyle = bgGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, maxR * 1.1, 0, Math.PI * 2);
    ctx.fill();

    // Outer countdown progress rim
    const rimR = maxR * 1.05;
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.22)';
    ctx.lineWidth = 4.5;
    ctx.beginPath();
    ctx.arc(cx, cy, rimR, 0, Math.PI * 2);
    ctx.stroke();

    const rimColor = clampedRatio > 0.4 ? '#34d399' : clampedRatio > 0.2 ? '#f59e0b' : '#f43f5e';
    ctx.strokeStyle = rimColor;
    ctx.lineCap = 'round';
    ctx.lineWidth = 4.5;
    ctx.beginPath();
    ctx.arc(cx, cy, rimR, -Math.PI * 0.5, -Math.PI * 0.5 + Math.PI * 2 * clampedRatio);
    ctx.stroke();

    // Feedback flash age
    const fb = state.lastFeedback;
    const fbAge = fb ? nowMs - fb.at : 9999;

    // Draw each concentric ring from outer to inner
    const ringTrackW = state.rings.length >= 4 ? 11 : 13;
    for (const ring of state.rings) {
        const r = maxR * ring.radiusRatio;
        const isActive = ring.index === state.activeRing;
        const isCleared = ring.cleared;
        const isMissedFlash = fb?.kind === 'miss' && fb.ringIndex === ring.index && fbAge < 260;
        const isClearedFlash = (fb?.kind === 'hit' || fb?.kind === 'perfect') && fb.ringIndex === ring.index && fbAge < 360;

        // Base ring track
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.lineWidth = isActive ? ringTrackW + 2 : ringTrackW - 1;
        ctx.strokeStyle = isMissedFlash
            ? 'rgba(244, 63, 94, 0.55)'
            : isCleared
              ? 'rgba(52, 211, 153, 0.24)'
              : isActive
                ? 'rgba(148, 197, 238, 0.28)'
                : 'rgba(100, 116, 139, 0.2)';
        ctx.stroke();

        // Catchable green + gold segments
        for (const seg of ring.segments) {
            const startRad = ((seg.startDeg - 90) * Math.PI) / 180;
            const endRad = ((seg.startDeg + seg.spanDeg - 90) * Math.PI) / 180;

            ctx.save();
            ctx.beginPath();
            ctx.arc(cx, cy, r, startRad, endRad);
            ctx.lineCap = 'butt';
            ctx.lineWidth = isActive ? ringTrackW + 2.5 : ringTrackW - 1;
            if (isCleared) {
                ctx.strokeStyle = isClearedFlash ? '#6ee7b7' : 'rgba(52, 211, 153, 0.52)';
            } else if (isActive) {
                ctx.strokeStyle = '#10b981';
                ctx.shadowColor = 'rgba(16, 185, 129, 0.72)';
                ctx.shadowBlur = 10;
            } else {
                ctx.strokeStyle = 'rgba(16, 185, 129, 0.34)';
            }
            ctx.stroke();

            // Golden perfect sweet-spot inside the green arc
            if (!isCleared) {
                const gStartRad = ((seg.goldStartDeg - 90) * Math.PI) / 180;
                const gEndRad = ((seg.goldStartDeg + seg.goldSpanDeg - 90) * Math.PI) / 180;
                ctx.beginPath();
                ctx.arc(cx, cy, r, gStartRad, gEndRad);
                ctx.lineWidth = isActive ? ringTrackW + 3.5 : ringTrackW - 1;
                ctx.strokeStyle = isActive ? '#fbbf24' : 'rgba(251, 191, 36, 0.38)';
                if (isActive) {
                    ctx.shadowColor = 'rgba(251, 191, 36, 0.85)';
                    ctx.shadowBlur = 12;
                }
                ctx.stroke();
            }
            ctx.restore();
        }

        // Expanding celebratory ripple when a ring just locked in
        if (isClearedFlash) {
            const t = fbAge / 360;
            ctx.save();
            ctx.globalAlpha = 1 - t;
            ctx.strokeStyle = fb?.kind === 'perfect' ? '#fde047' : '#6ee7b7';
            ctx.lineWidth = 3 * (1 - t);
            ctx.beginPath();
            ctx.arc(cx, cy, r + t * 14, 0, Math.PI * 2);
            ctx.stroke();
            ctx.restore();
        }
    }

    // Sweeping Dredge pointer beam anchored on the active ring
    const activeRingObj = state.rings[state.activeRing];
    if (activeRingObj) {
        const activeR = maxR * activeRingObj.radiusRatio;
        const rad = ((state.pointerDeg - 90) * Math.PI) / 180;
        const innerTip = Math.max(12, activeR - ringTrackW * 0.85);
        const outerTip = activeR + ringTrackW * 0.95;

        const isCooldown = nowMs < state.cooldownUntil;
        const beamColor = isCooldown ? '#fb7185' : '#ffffff';

        // Faint radial guide ray from center to active ring
        ctx.save();
        ctx.strokeStyle = isCooldown ? 'rgba(251, 113, 133, 0.32)' : 'rgba(255, 255, 255, 0.22)';
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(cx, cy);
        ctx.lineTo(cx + Math.cos(rad) * activeR, cy + Math.sin(rad) * activeR);
        ctx.stroke();

        // Crisp glowing Dredge marker across the active ring
        ctx.strokeStyle = beamColor;
        ctx.lineWidth = 4.2;
        ctx.lineCap = 'round';
        ctx.shadowColor = isCooldown ? 'rgba(244, 63, 94, 0.9)' : 'rgba(255, 255, 255, 0.95)';
        ctx.shadowBlur = 10;
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(rad) * innerTip, cy + Math.sin(rad) * innerTip);
        ctx.lineTo(cx + Math.cos(rad) * outerTip, cy + Math.sin(rad) * outerTip);
        ctx.stroke();

        // Bright diamond pip right on the ring centerline
        const px = cx + Math.cos(rad) * activeR;
        const py = cy + Math.sin(rad) * activeR;
        ctx.fillStyle = beamColor;
        ctx.beginPath();
        ctx.arc(px, py, 4.4, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
    }

    // Center hub button indicator
    const coreR = Math.max(15, maxR * 0.19);
    ctx.beginPath();
    ctx.arc(cx, cy, coreR, 0, Math.PI * 2);
    ctx.fillStyle = state.activeRing >= state.rings.length ? '#10b981' : 'rgba(30, 41, 59, 0.96)';
    ctx.fill();
    ctx.strokeStyle =
        state.activeRing >= state.rings.length ? '#a7f3d0' : 'rgba(148, 197, 238, 0.55)';
    ctx.lineWidth = 2;
    ctx.stroke();

    ctx.fillStyle = '#f8fafc';
    ctx.font = '800 12px system-ui, -apple-system, sans-serif';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const coreLabel =
        state.activeRing >= state.rings.length
            ? '✓'
            : `${Math.min(state.activeRing + 1, state.rings.length)}/${state.rings.length}`;
    ctx.fillText(coreLabel, cx, cy + 0.5);

    ctx.restore();
}
