export type CoverOverlayPosition = 'bottom-left' | 'bottom-center' | 'center' | 'top-left'
export type CoverOverlayStyle = 'gradient' | 'glass' | 'editorial' | 'badge'
export type CoverOverlayTone = 'light' | 'warm' | 'dark'
export type CoverOverlaySize = 'sm' | 'md' | 'lg'

export interface CoverOverlay {
    title: string
    subtitle: string
    position: CoverOverlayPosition
    style: CoverOverlayStyle
    tone: CoverOverlayTone
    size: CoverOverlaySize
    scrim: number
    showOnDetail: boolean
}

export interface CoverOverlayRow {
    coverOverlay?: Partial<CoverOverlay> | null
}

export const DEFAULT_COVER_OVERLAY: CoverOverlay = {
    title: '',
    subtitle: '',
    position: 'bottom-left',
    style: 'gradient',
    tone: 'light',
    size: 'md',
    scrim: 0.42,
    showOnDetail: false,
}

const VALID_POSITIONS: readonly CoverOverlayPosition[] = ['bottom-left', 'bottom-center', 'center', 'top-left']
const VALID_STYLES: readonly CoverOverlayStyle[] = ['gradient', 'glass', 'editorial', 'badge']
const VALID_TONES: readonly CoverOverlayTone[] = ['light', 'warm', 'dark']
const VALID_SIZES: readonly CoverOverlaySize[] = ['sm', 'md', 'lg']

const clampScrim = (value: unknown): number => {
    if (typeof value !== 'number' || !Number.isFinite(value)) return DEFAULT_COVER_OVERLAY.scrim
    return Math.round(Math.min(0.85, Math.max(0, value)) * 100) / 100
}

export const sanitizeCoverOverlayDraft = (raw?: Partial<CoverOverlay> | null): CoverOverlay => ({
    title: typeof raw?.title === 'string' ? raw.title.slice(0, 60) : '',
    subtitle: typeof raw?.subtitle === 'string' ? raw.subtitle.slice(0, 80) : '',
    position: VALID_POSITIONS.includes(raw?.position as CoverOverlayPosition)
        ? (raw!.position as CoverOverlayPosition)
        : DEFAULT_COVER_OVERLAY.position,
    style: VALID_STYLES.includes(raw?.style as CoverOverlayStyle)
        ? (raw!.style as CoverOverlayStyle)
        : DEFAULT_COVER_OVERLAY.style,
    tone: VALID_TONES.includes(raw?.tone as CoverOverlayTone)
        ? (raw!.tone as CoverOverlayTone)
        : DEFAULT_COVER_OVERLAY.tone,
    size: VALID_SIZES.includes(raw?.size as CoverOverlaySize)
        ? (raw!.size as CoverOverlaySize)
        : DEFAULT_COVER_OVERLAY.size,
    scrim: clampScrim(raw?.scrim),
    showOnDetail: Boolean(raw?.showOnDetail),
})

export const normalizeCoverOverlay = (raw?: Partial<CoverOverlay> | null): CoverOverlay | null => {
    if (!raw) return null
    const draft = sanitizeCoverOverlayDraft(raw)
    const title = draft.title.trim()
    const subtitle = draft.subtitle.trim()
    if (!title && !subtitle) return null
    return { ...draft, title, subtitle }
}

export const hasCoverOverlay = (overlay?: Partial<CoverOverlay> | null): boolean =>
    normalizeCoverOverlay(overlay) !== null

export const coverOverlayFromRow = (row?: CoverOverlayRow | null): CoverOverlay | null =>
    normalizeCoverOverlay(row?.coverOverlay ?? null)
