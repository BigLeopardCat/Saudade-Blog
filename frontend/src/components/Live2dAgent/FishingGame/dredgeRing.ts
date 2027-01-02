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
    /** Radius ratio relative to wheel max radius (e.g. 0.93 down to 0.29). */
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

export const DREDGE_MIN_RINGS = 3;
export const DREDGE_MAX_RINGS = 5;
const EDGE_FORGIVENESS_DEG = 3.5;
const GOLD_FORGIVENESS_DEG = 2.5;
export const DREDGE_MISS_PENALTY_MS = 450;
export const DREDGE_MISS_COOLDOWN_MS = 220;
export const DREDGE_PERFECT_BONUS_MS = 300;

const MIN_SEGMENT_GAP_DEG = 22;
const RING0_START_SAFE_DEG = 48;
const RING0_TAIL_SAFE_DEG = 14;

function randRange(random: () => number, min: number, max: number): number {
    const r = Math.max(0, Math.min(0.999999, random()));
    return min + r * (max - min);
}

function circularArcGapDeg(startA: number, spanA: number, startB: number, spanB: number): number {
    const a0 = normalizeDeg(startA);
    const a1 = a0 + spanA;
    const b0 = normalizeDeg(startB);
    const b1 = b0 + spanB;
    // Check overlap across periodic shifts (-360, 0, +360)
    let minGap = 360;
    for (const shift of [-360, 0, 360]) {
        const s = b0 + shift;
        const e = b1 + shift;
        if (s < a1 && e > a0) return -1; // overlapping
        const gap = s >= a1 ? s - a1 : a0 - e;
        if (gap < minGap) minGap = gap;
    }
    return minGap;
}

function buildVariedSegments(
    ringIdx: number,
    ringCount: number,
    random: () => number,
): DredgeArcSegment[] {
    const isInnermost = ringIdx === ringCount - 1;
    const isOuter = ringIdx === 0;
    const rCount = Math.max(0, Math.min(0.999999, random()));
    // Variable cadence: outer/mid rings spawn 2–4 varied segments;
    // innermost core spawns 2 (or 2–3 on 3–4 ring casts) readable arcs so players aren't stuck on a 2-frame sliver.
    let targetCount: number;
    if (isInnermost) {
        targetCount = ringCount >= 5 ? 2 : rCount < 0.65 ? 2 : 3;
    } else if (isOuter) {
        targetCount = rCount < 0.25 ? 2 : rCount < 0.7 ? 3 : 4;
    } else {
        targetCount = rCount < 0.3 ? 2 : rCount < 0.78 ? 3 : 4;
    }

    // Mix short micro-taps, medium arcs, and longer arcs while keeping innermost ring fair (>= 24°).
    const tierShrink = ringCount >= 5 ? 3 : ringCount >= 4 ? 1.5 : 0;
    const innerShrink = Math.min(6, ringIdx * 1.5);
    const shortSpan = () => Math.max(18, Math.round(randRange(random, 20, 26) - tierShrink * 0.4));
    const medSpan = () => Math.max(24, Math.round(randRange(random, 28, 35) - innerShrink * 0.5 - tierShrink * 0.4));
    const longSpan = () => Math.max(32, Math.round(randRange(random, 36, 45) - innerShrink * 0.6 - tierShrink * 0.5));
    const coreSpan = (primary: boolean) => {
        const baseMin = ringCount >= 5 ? 24 : 26;
        const baseMax = ringCount >= 5 ? (primary ? 32 : 28) : (primary ? 36 : 31);
        return Math.max(24, Math.round(randRange(random, baseMin, baseMax)));
    };

    const spans: number[] = [];
    for (let i = 0; i < targetCount; i++) {
        if (isInnermost) {
            spans.push(coreSpan(i === 0));
        } else if (i === 0) {
            spans.push(random() < 0.55 ? longSpan() : medSpan());
        } else if (i === 1) {
            spans.push(shortSpan());
        } else {
            const pick = random();
            spans.push(pick < 0.52 ? shortSpan() : pick < 0.85 ? medSpan() : longSpan());
        }
    }

    const makeSegment = (start: number, span: number): DredgeArcSegment => {
        const goldRatio = span <= 17 ? 0.42 : 0.3;
        const goldSpan = Math.max(6, Math.min(span - 3, Math.round(span * goldRatio)));
        const goldStart = normalizeDeg(start + (span - goldSpan) * 0.5);
        return {
            startDeg: normalizeDeg(start),
            spanDeg: span,
            goldStartDeg: goldStart,
            goldSpanDeg: goldSpan,
        };
    };

    const placed: DredgeArcSegment[] = [];
    const minStart = isOuter ? RING0_START_SAFE_DEG : 0;
    const maxEnd = isOuter ? 360 - RING0_TAIL_SAFE_DEG : 360;

    for (const span of spans) {
        let chosenStart: number | null = null;
        for (let attempt = 0; attempt < 48; attempt++) {
            const candidate = isOuter
                ? randRange(random, minStart, Math.max(minStart + 1, maxEnd - span))
                : randRange(random, 0, 360);
            const ok = placed.every(
                seg => circularArcGapDeg(candidate, span, seg.startDeg, seg.spanDeg) >= MIN_SEGMENT_GAP_DEG,
            );
            if (ok) {
                chosenStart = candidate;
                break;
            }
        }
        if (chosenStart !== null) {
            placed.push(makeSegment(chosenStart, span));
        }
    }

    // Guarantee at least one valid catchable segment even under degenerate random inputs.
    if (placed.length === 0) {
        const fallbackStart = isOuter ? 68 : 42 + ringIdx * 55;
        placed.push(makeSegment(fallbackStart, medSpan()));
    }

    placed.sort((a, b) => a.startDeg - b.startDeg);
    return placed;
}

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
 * Enforces a 3-ring minimum (3 / 4 / 5 concentric rings) stepping outer -> inner,
 * with randomized multi-segment short/long rhythm targets and higher angular tension.
 */
export function createDredgeWheel(
    sequence: Direction[],
    windowMs: number,
    random: () => number = Math.random,
): DredgeWheelState {
    const count = Math.max(DREDGE_MIN_RINGS, Math.min(DREDGE_MAX_RINGS, sequence.length || DREDGE_MIN_RINGS));
    const radiusPresets: Record<number, number[]> = {
        3: [0.89, 0.66, 0.43],
        4: [0.92, 0.74, 0.56, 0.38],
        5: [0.94, 0.79, 0.64, 0.49, 0.34],
    };
    const radii = radiusPresets[count] ?? radiusPresets[3];

    const rings: DredgeRing[] = Array.from({length: count}, (_, idx) => {
        const direction: 1 | -1 = idx % 2 === 0 ? 1 : -1;
        // Balanced Dredge cadence: brisk outer-to-inner ramp that stays readable (~105–190ms inner hit window).
        const tierBoost = count >= 5 ? 20 : count >= 4 ? 10 : 0;
        const jitter = Math.round(randRange(random, -5, 8));
        const speedDegPerSec = 178 + idx * 24 + tierBoost + jitter;
        const segments = buildVariedSegments(idx, count, random);

        return {
            index: idx,
            radiusRatio: radii[idx] ?? Math.max(0.28, 0.9 - idx * 0.16),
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
        if (isAngleInArc(state.pointerDeg, seg.goldStartDeg, seg.goldSpanDeg, GOLD_FORGIVENESS_DEG)) {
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
 * High-contrast 3-tier visual hierarchy so only the ACTIVE ring is vivid colored:
 * - Cleared (past) rings: thin calm cyan bezel, zero green/gold clutter.
 * - Future (locked) rings: desaturated slate dashed track + muted grey preview.
 * - Active (current) ring: thick framed dark channel, luminous emerald/gold arcs,
 *   directional comet trail, and crisp caret reticle anchored strictly on this ring.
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
    const maxR = size * 0.43;
    const clampedRatio = Math.max(0, Math.min(1, timeRatio));

    ctx.clearRect(0, 0, size, size);

    // Deep abyssal backing disc for strong foreground contrast
    ctx.save();
    const bgGrad = ctx.createRadialGradient(cx, cy, maxR * 0.08, cx, cy, maxR * 1.12);
    if (dark) {
        bgGrad.addColorStop(0, 'rgba(9, 17, 29, 0.96)');
        bgGrad.addColorStop(1, 'rgba(5, 11, 20, 0.98)');
    } else {
        bgGrad.addColorStop(0, 'rgba(14, 24, 40, 0.95)');
        bgGrad.addColorStop(1, 'rgba(8, 15, 27, 0.98)');
    }
    ctx.fillStyle = bgGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, maxR * 1.1, 0, Math.PI * 2);
    ctx.fill();

    // Outer countdown progress rim
    const rimR = maxR * 1.055;
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.2)';
    ctx.lineWidth = 4;
    ctx.beginPath();
    ctx.arc(cx, cy, rimR, 0, Math.PI * 2);
    ctx.stroke();

    const rimColor = clampedRatio > 0.4 ? '#22f3a8' : clampedRatio > 0.2 ? '#f59e0b' : '#f43f5e';
    ctx.strokeStyle = rimColor;
    ctx.lineCap = 'round';
    ctx.lineWidth = 4;
    ctx.beginPath();
    ctx.arc(cx, cy, rimR, -Math.PI * 0.5, -Math.PI * 0.5 + Math.PI * 2 * clampedRatio);
    ctx.stroke();

    const fb = state.lastFeedback;
    const fbAge = fb ? nowMs - fb.at : 9999;

    const ringCount = state.rings.length;
    const activeTrackW = ringCount >= 5 ? 11.5 : ringCount >= 4 ? 12.5 : 14;

    // Pass 1: draw non-active rings first (cleared past rings & locked future rings)
    for (const ring of state.rings) {
        const r = maxR * ring.radiusRatio;
        const isActive = ring.index === state.activeRing;
        if (isActive) continue;

        const isCleared = ring.cleared;
        const isClearedFlash = (fb?.kind === 'hit' || fb?.kind === 'perfect') && fb.ringIndex === ring.index && fbAge < 340;

        if (isCleared) {
            // Past / cleared ring: recede into a calm, ultra-thin closed cyan hair-ring (no green/gold arcs)
            ctx.save();
            ctx.beginPath();
            ctx.arc(cx, cy, r, 0, Math.PI * 2);
            ctx.lineWidth = isClearedFlash ? 4.5 : 3;
            ctx.strokeStyle = isClearedFlash ? 'rgba(110, 231, 183, 0.85)' : 'rgba(56, 189, 248, 0.26)';
            ctx.stroke();
            ctx.restore();

            if (isClearedFlash) {
                const t = fbAge / 340;
                ctx.save();
                ctx.globalAlpha = 1 - t;
                ctx.strokeStyle = fb?.kind === 'perfect' ? '#fde047' : '#6ee7b7';
                ctx.lineWidth = 3 * (1 - t);
                ctx.beginPath();
                ctx.arc(cx, cy, r + t * 13, 0, Math.PI * 2);
                ctx.stroke();
                ctx.restore();
            }
        } else {
            // Future / locked ring: strictly monochrome slate dashed track + subtle grey preview (zero green/gold)
            ctx.save();
            ctx.beginPath();
            ctx.setLineDash([4, 6]);
            ctx.arc(cx, cy, r, 0, Math.PI * 2);
            ctx.lineWidth = 3;
            ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
            ctx.stroke();
            ctx.setLineDash([]);

            for (const seg of ring.segments) {
                const startRad = ((seg.startDeg - 90) * Math.PI) / 180;
                const endRad = ((seg.startDeg + seg.spanDeg - 90) * Math.PI) / 180;
                ctx.beginPath();
                ctx.arc(cx, cy, r, startRad, endRad);
                ctx.lineCap = 'butt';
                ctx.lineWidth = 4;
                ctx.strokeStyle = 'rgba(148, 163, 184, 0.24)';
                ctx.stroke();
            }
            ctx.restore();
        }
    }

    // Pass 2: draw the ACTIVE ring on top as the sole vivid hero element
    const activeRingObj = state.rings[state.activeRing];
    if (activeRingObj) {
        const r = maxR * activeRingObj.radiusRatio;
        const isMissedFlash = fb?.kind === 'miss' && fb.ringIndex === activeRingObj.index && fbAge < 260;

        // Contrasting dark channel gutter so the active ring physically separates from neighbors
        ctx.save();
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.lineWidth = activeTrackW + 6;
        ctx.strokeStyle = 'rgba(2, 6, 23, 0.88)';
        ctx.stroke();

        // Active track fill
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.lineWidth = activeTrackW;
        ctx.strokeStyle = isMissedFlash ? 'rgba(244, 63, 94, 0.55)' : 'rgba(51, 78, 108, 0.52)';
        ctx.stroke();

        // Crisp focus halo borders framing outer & inner edges of the active track
        const borderColor = isMissedFlash ? 'rgba(251, 113, 133, 0.85)' : 'rgba(226, 232, 240, 0.42)';
        ctx.strokeStyle = borderColor;
        ctx.lineWidth = 1.3;
        ctx.beginPath();
        ctx.arc(cx, cy, r + activeTrackW * 0.5 + 1.2, 0, Math.PI * 2);
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(cx, cy, Math.max(8, r - activeTrackW * 0.5 - 1.2), 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();

        // High-saturation emerald catch zones + blazing gold perfect sweet spots
        for (const seg of activeRingObj.segments) {
            const startRad = ((seg.startDeg - 90) * Math.PI) / 180;
            const endRad = ((seg.startDeg + seg.spanDeg - 90) * Math.PI) / 180;

            ctx.save();
            ctx.beginPath();
            ctx.arc(cx, cy, r, startRad, endRad);
            ctx.lineCap = 'butt';
            ctx.lineWidth = activeTrackW;
            ctx.strokeStyle = '#18e69d';
            ctx.shadowColor = 'rgba(24, 230, 157, 0.78)';
            ctx.shadowBlur = 12;
            ctx.stroke();

            // Blazing gold perfect core
            const gStartRad = ((seg.goldStartDeg - 90) * Math.PI) / 180;
            const gEndRad = ((seg.goldStartDeg + seg.goldSpanDeg - 90) * Math.PI) / 180;
            ctx.beginPath();
            ctx.arc(cx, cy, r, gStartRad, gEndRad);
            ctx.lineWidth = activeTrackW + 1.5;
            ctx.strokeStyle = '#fde047';
            ctx.shadowColor = 'rgba(253, 224, 71, 0.92)';
            ctx.shadowBlur = 14;
            ctx.stroke();

            // Crisp dark-edge boundary ticks at exact green-arc edges so stopping borders are unmistakable
            ctx.shadowBlur = 0;
            ctx.strokeStyle = 'rgba(2, 6, 23, 0.9)';
            ctx.lineWidth = 2;
            for (const edgeRad of [startRad, endRad]) {
                ctx.beginPath();
                ctx.moveTo(cx + Math.cos(edgeRad) * (r - activeTrackW * 0.55), cy + Math.sin(edgeRad) * (r - activeTrackW * 0.55));
                ctx.lineTo(cx + Math.cos(edgeRad) * (r + activeTrackW * 0.55), cy + Math.sin(edgeRad) * (r + activeTrackW * 0.55));
                ctx.stroke();
            }
            ctx.restore();
        }

        // Directional comet trail + sweeping reticle anchored STRICTLY on the active ring
        const rad = ((state.pointerDeg - 90) * Math.PI) / 180;
        const trailSpanRad = (22 * Math.PI) / 180;
        const trailStart = activeRingObj.direction === 1 ? rad - trailSpanRad : rad;
        const trailEnd = activeRingObj.direction === 1 ? rad : rad + trailSpanRad;

        const isCooldown = nowMs < state.cooldownUntil;
        const beamColor = isCooldown ? '#fb7185' : '#ffffff';

        ctx.save();
        ctx.beginPath();
        ctx.arc(cx, cy, r, trailStart, trailEnd);
        ctx.lineWidth = activeTrackW * 0.55;
        ctx.lineCap = 'round';
        ctx.strokeStyle = isCooldown ? 'rgba(251, 113, 133, 0.35)' : 'rgba(255, 255, 255, 0.32)';
        ctx.stroke();

        // Crisp glowing Dredge bar spanning strictly across the active ring
        const innerTip = Math.max(10, r - activeTrackW * 0.72);
        const outerTip = r + activeTrackW * 0.78;
        ctx.strokeStyle = beamColor;
        ctx.lineWidth = 4.2;
        ctx.lineCap = 'round';
        ctx.shadowColor = isCooldown ? 'rgba(244, 63, 94, 0.95)' : 'rgba(255, 255, 255, 0.98)';
        ctx.shadowBlur = 11;
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(rad) * innerTip, cy + Math.sin(rad) * innerTip);
        ctx.lineTo(cx + Math.cos(rad) * outerTip, cy + Math.sin(rad) * outerTip);
        ctx.stroke();

        // Outer inward-pointing triangular caret locked on the active ring's outside edge
        const tipR = r + activeTrackW * 0.58;
        const baseR = r + activeTrackW * 1.15;
        const spread = 0.085;
        ctx.fillStyle = beamColor;
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(rad) * tipR, cy + Math.sin(rad) * tipR);
        ctx.lineTo(cx + Math.cos(rad - spread) * baseR, cy + Math.sin(rad - spread) * baseR);
        ctx.lineTo(cx + Math.cos(rad + spread) * baseR, cy + Math.sin(rad + spread) * baseR);
        ctx.closePath();
        ctx.fill();
        ctx.restore();
    }

    // Center hub progress badge
    const coreR = Math.max(15, maxR * 0.17);
    ctx.beginPath();
    ctx.arc(cx, cy, coreR, 0, Math.PI * 2);
    ctx.fillStyle = state.activeRing >= state.rings.length ? '#10b981' : 'rgba(15, 23, 42, 0.96)';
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
