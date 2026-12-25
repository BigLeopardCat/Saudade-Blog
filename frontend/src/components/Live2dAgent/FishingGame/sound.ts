/** Lightweight synthesized sound effects via Web Audio API (zero external audio files). */

type SfxKind = 'cast' | 'bite' | 'pounce' | 'catch' | 'legendary' | 'trash' | 'miss';

let audioCtx: AudioContext | null = null;

function getAudioContext(): AudioContext | null {
    if (typeof window === 'undefined') return null;
    const Ctor = window.AudioContext || (window as Window & {webkitAudioContext?: typeof AudioContext}).webkitAudioContext;
    if (!Ctor) return null;
    if (!audioCtx) {
        try {
            audioCtx = new Ctor();
        } catch {
            return null;
        }
    }
    if (audioCtx.state === 'suspended') {
        void audioCtx.resume().catch(() => {});
    }
    return audioCtx;
}

function tone(
    ctx: AudioContext,
    startTime: number,
    freqStart: number,
    freqEnd: number,
    duration: number,
    gainPeak: number,
    type: OscillatorType = 'sine',
): void {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(freqStart, startTime);
    if (freqEnd !== freqStart) {
        osc.frequency.exponentialRampToValueAtTime(Math.max(40, freqEnd), startTime + duration);
    }
    gain.gain.setValueAtTime(0.0001, startTime);
    gain.gain.linearRampToValueAtTime(gainPeak, startTime + Math.min(0.02, duration * 0.25));
    gain.gain.exponentialRampToValueAtTime(0.0001, startTime + duration);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(startTime);
    osc.stop(startTime + duration + 0.02);
}

export function playFishingSfx(kind: SfxKind, muted: boolean): void {
    if (muted) return;
    const ctx = getAudioContext();
    if (!ctx) return;
    const t = ctx.currentTime;
    try {
        switch (kind) {
            case 'cast':
                tone(ctx, t, 540, 220, 0.14, 0.08, 'sine');
                tone(ctx, t + 0.11, 240, 420, 0.09, 0.06, 'triangle');
                break;
            case 'bite':
                tone(ctx, t, 420, 680, 0.09, 0.09, 'sine');
                tone(ctx, t + 0.09, 540, 880, 0.11, 0.1, 'triangle');
                break;
            case 'pounce':
                tone(ctx, t, 300, 760, 0.16, 0.08, 'triangle');
                break;
            case 'catch':
                tone(ctx, t, 523.25, 523.25, 0.1, 0.08, 'triangle');
                tone(ctx, t + 0.08, 659.25, 659.25, 0.1, 0.08, 'triangle');
                tone(ctx, t + 0.16, 783.99, 1046.5, 0.22, 0.09, 'sine');
                break;
            case 'legendary':
                [523.25, 659.25, 783.99, 1046.5, 1318.5].forEach((f, idx) => {
                    tone(ctx, t + idx * 0.07, f, f * 1.02, 0.24, 0.08, 'triangle');
                });
                break;
            case 'trash':
                tone(ctx, t, 370, 260, 0.14, 0.08, 'sawtooth');
                tone(ctx, t + 0.13, 250, 145, 0.2, 0.07, 'sawtooth');
                break;
            case 'miss':
                tone(ctx, t, 340, 210, 0.16, 0.06, 'sine');
                break;
        }
    } catch {
        /* Ignore audio device errors */
    }
}
