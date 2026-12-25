import type {CatchItem, RollableCatchId} from './catalog';

/**
 * Shared visual art for all catches (9 species + empty hook):
 * - `CatchSvgIcon`: rendered in the Fish Dex, user bag, and result banner.
 * - `drawCatchGraphic`: matching Canvas vector rendering for airborne catches!
 */
export function CatchSvgIcon({
    id,
    size = 42,
    className,
}: {
    id: RollableCatchId;
    size?: number;
    className?: string;
}) {
    switch (id) {
        case 'sardine':
            return (
                <svg viewBox="0 0 64 40" width={size} height={(size * 40) / 64} className={className} aria-hidden="true">
                    <path d="M14 20 3 11l3 9-3 9 11-9Z" fill="#5490d6" stroke="#2c4f7a" strokeWidth="1.6" strokeLinejoin="round" />
                    <ellipse cx="36" cy="20" rx="22" ry="11" fill="#77b1ef" stroke="#2c4f7a" strokeWidth="1.8" />
                    <path d="M18 22c6 6 24 7 37 0-5 7-26 8-37 0Z" fill="#e6f3ff" />
                    <path d="M24 14c7-2 15-2 22 0" stroke="#3a6ea8" strokeWidth="2.2" strokeLinecap="round" fill="none" />
                    <path d="M30 9q6-7 13 0" fill="#5490d6" stroke="#2c4f7a" strokeWidth="1.4" />
                    <circle cx="48" cy="17" r="3.4" fill="#fff" />
                    <circle cx="49" cy="17" r="1.8" fill="#1e273d" />
                    <circle cx="49.7" cy="16.2" r="0.7" fill="#fff" />
                </svg>
            );
        case 'mackerel':
            return (
                <svg viewBox="0 0 68 36" width={size} height={(size * 36) / 68} className={className} aria-hidden="true">
                    <path d="M13 18 2 9l4 9-4 9 11-9Z" fill="#2f639e" stroke="#1e3c61" strokeWidth="1.5" strokeLinejoin="round" />
                    <ellipse cx="38" cy="18" rx="26" ry="8.5" fill="#467ec2" stroke="#1e3c61" strokeWidth="1.8" />
                    <path d="M16 19.5c9 5 30 5.5 45 0-8 5.5-33 6-45 0Z" fill="#d9efff" />
                    {/* Sleek blue saury stripes */}
                    <path d="M23 11l2 5M30 10l2 5M37 10l2 5M44 11l2 4" stroke="#1e4473" strokeWidth="1.8" strokeLinecap="round" />
                    <circle cx="55" cy="16" r="3" fill="#fff" />
                    <circle cx="56" cy="16" r="1.6" fill="#1b2336" />
                </svg>
            );
        case 'salmon':
            return (
                <svg viewBox="0 0 64 42" width={size} height={(size * 42) / 64} className={className} aria-hidden="true">
                    <path d="M15 21 3 10l4 11-4 11 12-11Z" fill="#d96448" stroke="#6e2e20" strokeWidth="1.6" strokeLinejoin="round" />
                    <path d="M27 8q8-7 15 1" fill="#e06b4f" stroke="#6e2e20" strokeWidth="1.5" />
                    <ellipse cx="37" cy="21" rx="22" ry="13.5" fill="#f38666" stroke="#6e2e20" strokeWidth="1.8" />
                    <path d="M20 24c7 8 24 8 36 0-6 7-26 8-36 0Z" fill="#ffe5d6" />
                    {/* Salmon marbling lines */}
                    <path d="M25 13q4 7 0 14M33 11q4 9 0 17M41 13q3 7 0 14" stroke="#ffd2bf" strokeWidth="2.1" strokeLinecap="round" fill="none" />
                    <circle cx="49" cy="17.5" r="3.6" fill="#fff" />
                    <circle cx="50" cy="17.5" r="2" fill="#231c24" />
                    <circle cx="50.7" cy="16.7" r="0.8" fill="#fff" />
                </svg>
            );
        case 'koi':
            return (
                <svg viewBox="0 0 66 44" width={size} height={(size * 44) / 66} className={className} aria-hidden="true">
                    {/* Flowing ribbon tail */}
                    <path d="M16 22C7 10 2 12 4 22c-2 10 3 12 12 0Z" fill="#fff7ed" stroke="#9e2f2b" strokeWidth="1.6" />
                    <path d="M16 22C9 15 6 17 7 22c-1 5 2 7 9 0Z" fill="#f2574c" />
                    <ellipse cx="38" cy="22" rx="22" ry="12.5" fill="#fff8f0" stroke="#9e2f2b" strokeWidth="1.8" />
                    {/* Crimson & gold koi spots */}
                    <ellipse cx="31" cy="17" rx="7" ry="5" fill="#f04b43" />
                    <ellipse cx="44" cy="18" rx="6" ry="4.5" fill="#f04b43" />
                    <circle cx="38" cy="24" r="3.5" fill="#f7b733" />
                    {/* Whiskers */}
                    <path d="M58 23q5 3 4 6M57 25q4 4 1 6" stroke="#c94b40" strokeWidth="1.5" strokeLinecap="round" fill="none" />
                    <circle cx="51" cy="19" r="3.4" fill="#fff" stroke="#9e2f2b" strokeWidth="1" />
                    <circle cx="52" cy="19" r="1.8" fill="#1e1a24" />
                </svg>
            );
        case 'golden_tuna':
            return (
                <svg viewBox="0 0 70 46" width={size} height={(size * 46) / 70} className={className} aria-hidden="true">
                    <path d="M16 23 3 9l6 14-6 14 13-14Z" fill="#e69e18" stroke="#7d4f08" strokeWidth="1.6" strokeLinejoin="round" />
                    <path d="M28 9 37 2l7 8M32 36l6 7 6-7" fill="#ffd447" stroke="#7d4f08" strokeWidth="1.5" strokeLinejoin="round" />
                    <ellipse cx="41" cy="23" rx="24" ry="14" fill="#f7bd31" stroke="#7d4f08" strokeWidth="1.9" />
                    <path d="M21 26c9 9 28 9 41 0-8 8-30 9-41 0Z" fill="#fff5b8" />
                    <path d="M26 16c8-3 18-3 26 0" stroke="#fff7c7" strokeWidth="2.4" strokeLinecap="round" fill="none" />
                    {/* Sparkle star on flank */}
                    <path d="M36 16l1.5 4 4 1.5-4 1.5-1.5 4-1.5-4-4-1.5 4-1.5Z" fill="#fffce0" />
                    <circle cx="54" cy="19" r="3.8" fill="#fff" />
                    <circle cx="55.2" cy="19" r="2.1" fill="#3a2107" />
                    <circle cx="56" cy="18" r="0.9" fill="#fff" />
                </svg>
            );
        case 'crab':
            return (
                <svg viewBox="0 0 64 48" width={size} height={(size * 48) / 64} className={className} aria-hidden="true">
                    {/* Legs */}
                    <path d="M18 30 8 36M20 34 11 42M46 30l10 6M44 34l9 8" stroke="#99231d" strokeWidth="2.4" strokeLinecap="round" />
                    {/* Raised big claws */}
                    <path d="M20 22 12 13" stroke="#99231d" strokeWidth="3" strokeLinecap="round" />
                    <path d="M44 22 52 13" stroke="#99231d" strokeWidth="3" strokeLinecap="round" />
                    <path d="M12 15c-6-2-8-9-2-12 2 4 4 4 6 0 4 4 2 10-4 12Z" fill="#eb483e" stroke="#7d1c17" strokeWidth="1.6" />
                    <path d="M52 15c6-2 8-9 2-12-2 4-4 4-6 0-4 4-2 10 4 12Z" fill="#eb483e" stroke="#7d1c17" strokeWidth="1.6" />
                    {/* Shell */}
                    <ellipse cx="32" cy="29" rx="18" ry="12" fill="#e64339" stroke="#7d1c17" strokeWidth="1.9" />
                    <ellipse cx="32" cy="31" rx="11" ry="6" fill="#ff9f80" opacity="0.65" />
                    {/* Angry cute eyes */}
                    <circle cx="25" cy="18" r="3.8" fill="#fff" stroke="#7d1c17" strokeWidth="1.4" />
                    <circle cx="39" cy="18" r="3.8" fill="#fff" stroke="#7d1c17" strokeWidth="1.4" />
                    <circle cx="25.5" cy="18" r="1.8" fill="#231214" />
                    <circle cx="38.5" cy="18" r="1.8" fill="#231214" />
                    <path d="M22 14l6 2M42 14l-6 2" stroke="#7d1c17" strokeWidth="1.8" strokeLinecap="round" />
                </svg>
            );
        case 'boot':
            return (
                <svg viewBox="0 0 56 50" width={size} height={(size * 50) / 56} className={className} aria-hidden="true">
                    <path d="M16 8h18v22h11a7 7 0 0 1 0 14H14a4 4 0 0 1-4-4V12a4 4 0 0 1 6-4Z" fill="#7c553d" stroke="#3e271a" strokeWidth="2" />
                    <rect x="11" y="40" width="38" height="5" rx="2" fill="#3a2419" />
                    <path d="M20 14h10M20 20h10" stroke="#b98a6b" strokeWidth="1.8" strokeLinecap="round" />
                </svg>
            );
        case 'can':
            return (
                <svg viewBox="0 0 46 52" width={size} height={(size * 52) / 46} className={className} aria-hidden="true">
                    <rect x="10" y="7" width="26" height="38" rx="6" fill="#dd677b" stroke="#6e2938" strokeWidth="2" />
                    <rect x="10" y="7" width="26" height="6" rx="2" fill="#e5edf5" stroke="#6e2938" strokeWidth="1.5" />
                    <rect x="10" y="39" width="26" height="6" rx="2" fill="#e5edf5" stroke="#6e2938" strokeWidth="1.5" />
                    <path d="M13 24h20" stroke="#fff" strokeWidth="5" strokeLinecap="round" />
                </svg>
            );
        case 'sign_404':
            return (
                <svg viewBox="0 0 60 52" width={size} height={(size * 52) / 60} className={className} aria-hidden="true">
                    <rect x="27" y="28" width="6" height="20" rx="2" fill="#9c7856" stroke="#57402c" strokeWidth="1.6" />
                    <rect x="6" y="7" width="48" height="26" rx="6" fill="#f5eefc" stroke="#6a5e85" strokeWidth="2.2" />
                    <text x="30" y="24" textAnchor="middle" fontSize="14" fontWeight="800" fill="#5c4f7a" fontFamily="system-ui, sans-serif">
                        404
                    </text>
                </svg>
            );
        case 'empty':
            return (
                <svg viewBox="0 0 56 52" width={size} height={(size * 52) / 56} className={className} aria-hidden="true">
                    <path d="M30 6v22a8 8 0 1 1-16 0v-3" fill="none" stroke="#64748b" strokeWidth="3.2" strokeLinecap="round" />
                    <path d="M14 25l4 3" stroke="#64748b" strokeWidth="2.6" strokeLinecap="round" />
                    <circle cx="30" cy="7" r="3" fill="#e2e8f0" stroke="#64748b" strokeWidth="1.8" />
                    <circle cx="41" cy="20" r="3" fill="#93c5fd" opacity="0.85" />
                    <circle cx="45" cy="31" r="2.2" fill="#bfdbfe" opacity="0.8" />
                    <circle cx="11" cy="16" r="2.4" fill="#93c5fd" opacity="0.75" />
                </svg>
            );
    }
}

/** Matching Canvas drawing for airborne catches during reel/snatch & crab drops. */
export function drawCatchGraphic(
    ctx: CanvasRenderingContext2D,
    item: CatchItem,
    x: number,
    y: number,
    rotation: number,
    now: number,
    scaleMultiplier = 1,
): void {
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(rotation);
    const s = item.scale * scaleMultiplier;
    ctx.scale(s, s);

    if (item.kind === 'empty') {
        // Bare silver J-hook with dripping water droplets (nothing caught!)
        ctx.strokeStyle = '#64748b';
        ctx.lineWidth = 2.8;
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(4, -14);
        ctx.lineTo(4, 6);
        ctx.arc(-4, 6, 8, 0, Math.PI, false);
        ctx.lineTo(-12, 2);
        ctx.stroke();
        ctx.fillStyle = '#93c5fd';
        ctx.beginPath();
        ctx.arc(13, -4, 3.2, 0, Math.PI * 2);
        ctx.arc(-14, -8, 2.5, 0, Math.PI * 2);
        ctx.arc(2, 17, 2.8, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
        return;
    }

    if (item.kind === 'fish') {
        if (item.rarity === 'epic' || item.rarity === 'legendary') {
            ctx.save();
            ctx.globalAlpha = 0.34 + Math.sin(now * 0.015) * 0.14;
            ctx.fillStyle = item.rarity === 'legendary' ? '#ffd95e' : '#ff9ad5';
            ctx.beginPath();
            ctx.arc(0, 0, 32, 0, Math.PI * 2);
            ctx.fill();
            ctx.restore();
        }
        const wag = Math.sin(now * 0.032) * 0.24;
        const bodyRx = item.id === 'mackerel' ? 27 : item.id === 'golden_tuna' ? 25 : 22;
        const bodyRy = item.id === 'mackerel' ? 9 : item.id === 'salmon' || item.id === 'golden_tuna' ? 14 : 11.5;

        // Tail
        ctx.save();
        ctx.translate(-bodyRx + 2, 0);
        ctx.rotate(wag);
        ctx.fillStyle = item.id === 'koi' ? '#fff7ed' : item.bodyColor;
        ctx.strokeStyle = 'rgba(30,36,56,0.55)';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(-14, -12);
        ctx.lineTo(-9, 0);
        ctx.lineTo(-14, 12);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();
        ctx.restore();

        // Dorsal fin
        ctx.fillStyle = item.id === 'golden_tuna' ? '#ffd447' : item.bodyColor;
        ctx.beginPath();
        ctx.moveTo(-6, -bodyRy + 1);
        ctx.quadraticCurveTo(3, -bodyRy - 11, 10, -bodyRy + 2);
        ctx.closePath();
        ctx.fill();

        // Body
        ctx.fillStyle = item.id === 'koi' ? '#fff8f0' : item.bodyColor;
        ctx.strokeStyle = 'rgba(30,36,56,0.55)';
        ctx.lineWidth = 1.7;
        ctx.beginPath();
        ctx.ellipse(0, 0, bodyRx, bodyRy, 0, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();

        // Belly highlight
        if (item.id !== 'koi') {
            ctx.fillStyle = item.accentColor;
            ctx.beginPath();
            ctx.ellipse(2, bodyRy * 0.34, bodyRx * 0.72, bodyRy * 0.45, 0, 0, Math.PI * 2);
            ctx.fill();
        }

        // Species markings
        if (item.id === 'mackerel') {
            ctx.strokeStyle = '#1e4473';
            ctx.lineWidth = 1.8;
            for (const sx of [-11, -4, 3, 10]) {
                ctx.beginPath();
                ctx.moveTo(sx, -bodyRy + 1);
                ctx.lineTo(sx + 2, -2);
                ctx.stroke();
            }
        } else if (item.id === 'salmon') {
            ctx.strokeStyle = '#ffd2bf';
            ctx.lineWidth = 2;
            for (const sx of [-9, -1, 7]) {
                ctx.beginPath();
                ctx.moveTo(sx, -8);
                ctx.quadraticCurveTo(sx + 4, 0, sx, 8);
                ctx.stroke();
            }
        } else if (item.id === 'koi') {
            ctx.fillStyle = '#f04b43';
            ctx.beginPath();
            ctx.ellipse(-6, -4, 6.5, 4.5, 0, 0, Math.PI * 2);
            ctx.ellipse(7, -3, 5.5, 4, 0, 0, Math.PI * 2);
            ctx.fill();
            ctx.fillStyle = '#f7b733';
            ctx.beginPath();
            ctx.arc(1, 4, 3.2, 0, Math.PI * 2);
            ctx.fill();
        } else if (item.id === 'golden_tuna') {
            ctx.fillStyle = '#fffce0';
            ctx.beginPath();
            ctx.moveTo(0, -6);
            ctx.lineTo(2, -1);
            ctx.lineTo(7, 1);
            ctx.lineTo(2, 3);
            ctx.lineTo(0, 8);
            ctx.lineTo(-2, 3);
            ctx.lineTo(-7, 1);
            ctx.lineTo(-2, -1);
            ctx.closePath();
            ctx.fill();
        }

        // Eye
        const eyeX = bodyRx * 0.56;
        ctx.fillStyle = '#fff';
        ctx.beginPath();
        ctx.arc(eyeX, -3, 3.8, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = '#1f2338';
        ctx.beginPath();
        ctx.arc(eyeX + 1, -3, 2, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = '#fff';
        ctx.beginPath();
        ctx.arc(eyeX + 1.7, -3.8, 0.8, 0, Math.PI * 2);
        ctx.fill();
    } else if (item.kind === 'crab') {
        const snap = Math.sin(now * 0.03) * 0.2;
        // Legs
        ctx.strokeStyle = '#99231d';
        ctx.lineWidth = 2.4;
        ctx.lineCap = 'round';
        for (const side of [-1, 1]) {
            ctx.beginPath();
            ctx.moveTo(side * 12, 4);
            ctx.lineTo(side * 22, 10);
            ctx.moveTo(side * 10, 8);
            ctx.lineTo(side * 19, 16);
            ctx.stroke();
        }
        // Claws
        for (const side of [-1, 1]) {
            ctx.save();
            ctx.translate(side * 15, -10);
            ctx.rotate(side * snap);
            ctx.fillStyle = '#eb483e';
            ctx.strokeStyle = '#7d1c17';
            ctx.lineWidth = 1.6;
            ctx.beginPath();
            ctx.arc(0, 0, 7.5, 0.25 * Math.PI, 1.75 * Math.PI);
            ctx.lineTo(0, 0);
            ctx.closePath();
            ctx.fill();
            ctx.stroke();
            ctx.restore();
        }
        // Shell
        ctx.fillStyle = '#e64339';
        ctx.strokeStyle = '#7d1c17';
        ctx.lineWidth = 1.8;
        ctx.beginPath();
        ctx.ellipse(0, 4, 17, 11, 0, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
        // Eyes
        for (const ex of [-6, 6]) {
            ctx.fillStyle = '#fff';
            ctx.strokeStyle = '#7d1c17';
            ctx.lineWidth = 1.3;
            ctx.beginPath();
            ctx.arc(ex, -7, 3.6, 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
            ctx.fillStyle = '#231214';
            ctx.beginPath();
            ctx.arc(ex, -7, 1.7, 0, Math.PI * 2);
            ctx.fill();
        }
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
