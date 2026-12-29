import type { CSSProperties } from 'react'
import { normalizeCoverOverlay, type CoverOverlay } from '../../utils/coverOverlay'
import './index.sass'

export interface CoverTextOverlayProps {
    overlay?: Partial<CoverOverlay> | null
    variant?: 'card' | 'carousel' | 'detail'
}

export default function CoverTextOverlay({ overlay, variant = 'card' }: CoverTextOverlayProps) {
    const data = normalizeCoverOverlay(overlay)
    if (!data) return null
    if (variant === 'detail' && !data.showOnDetail) return null

    const styleVars = {
        '--cover-overlay-scrim': String(data.scrim),
    } as CSSProperties

    return (
        <div
            className={[
                'CoverTextOverlay',
                `is-pos-${data.position}`,
                `is-style-${data.style}`,
                `is-tone-${data.tone}`,
                `is-size-${data.size}`,
                `is-variant-${variant}`,
            ].join(' ')}
            style={styleVars}
            aria-hidden="true"
        >
            <div className="CoverTextOverlayScrim" />
            <div className="CoverTextOverlayBox">
                {data.subtitle && data.style === 'badge' && (
                    <span className="CoverTextOverlayKicker">{data.subtitle}</span>
                )}
                {data.title && <div className="CoverTextOverlayTitle">{data.title}</div>}
                {data.subtitle && data.style !== 'badge' && (
                    <div className="CoverTextOverlaySubtitle">{data.subtitle}</div>
                )}
            </div>
        </div>
    )
}
