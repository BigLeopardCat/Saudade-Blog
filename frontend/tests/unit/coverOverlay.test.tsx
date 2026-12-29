import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import CoverTextOverlay from '../../src/components/CoverTextOverlay'
import {
  DEFAULT_COVER_OVERLAY,
  coverOverlayFromRow,
  hasCoverOverlay,
  normalizeCoverOverlay,
} from '../../src/utils/coverOverlay'

describe('coverOverlay utility', () => {
  it('returns null when both title and subtitle are blank', () => {
    expect(normalizeCoverOverlay(null)).toBeNull()
    expect(normalizeCoverOverlay({ ...DEFAULT_COVER_OVERLAY, title: '   ', subtitle: '' })).toBeNull()
    expect(hasCoverOverlay({ title: '  ', subtitle: '\t' })).toBe(false)
  })

  it('normalizes invalid fields, trims text, and clamps scrim', () => {
    const out = coverOverlayFromRow({
      coverOverlay: {
        title: '  嵌入式 MMIO 笔记  ',
        subtitle: '  第 01 篇  ',
        position: 'invalid' as never,
        style: 'unknown' as never,
        tone: 'neon' as never,
        size: 'huge' as never,
        scrim: 3.5,
        showOnDetail: true,
      },
    })
    expect(out).toEqual({
      title: '嵌入式 MMIO 笔记',
      subtitle: '第 01 篇',
      position: 'bottom-left',
      style: 'gradient',
      tone: 'light',
      size: 'md',
      scrim: 0.85,
      showOnDetail: true,
    })
  })
})

describe('CoverTextOverlay component', () => {
  it('renders on card and hides on detail when showOnDetail is false', () => {
    const overlay = { ...DEFAULT_COVER_OVERLAY, title: '封面大字', subtitle: '副标题', showOnDetail: false }
    const card = render(<CoverTextOverlay overlay={overlay} variant="card" />)
    expect(card.container.querySelector('.CoverTextOverlayTitle')?.textContent).toBe('封面大字')
    expect(card.container.querySelector('.CoverTextOverlaySubtitle')?.textContent).toBe('副标题')

    const detail = render(<CoverTextOverlay overlay={overlay} variant="detail" />)
    expect(detail.container.firstChild).toBeNull()
  })

  it('renders on detail when showOnDetail is true', () => {
    const overlay = {
      ...DEFAULT_COVER_OVERLAY,
      title: '详情横幅叠字',
      subtitle: '系列角标',
      style: 'badge' as const,
      showOnDetail: true,
    }
    const detail = render(<CoverTextOverlay overlay={overlay} variant="detail" />)
    expect(detail.container.querySelector('.CoverTextOverlay.is-variant-detail.is-style-badge')).not.toBeNull()
    expect(detail.container.querySelector('.CoverTextOverlayKicker')?.textContent).toBe('系列角标')
  })
})
