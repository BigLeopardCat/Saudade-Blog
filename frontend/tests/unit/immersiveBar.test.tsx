import { fireEvent, render } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import ImmersiveBar, {
  DEFAULT_IMMERSIVE_PREFS,
  FONT_PX,
  loadImmersivePrefs,
  saveImmersivePrefs,
} from '../../src/frontHome/Content/ReadArticle/ImmersiveBar'

describe('ImmersiveBar', () => {
  it('returns null when inactive and renders progress + 5-step font + 3-width controls when active', () => {
    const off = render(
      <ImmersiveBar
        active={false}
        isDark={false}
        prefs={DEFAULT_IMMERSIVE_PREFS}
        onChangePrefs={vi.fn()}
        onExit={vi.fn()}
      />,
    )
    expect(off.container.firstChild).toBeNull()

    const onChangePrefs = vi.fn()
    const onExit = vi.fn()
    const on = render(
      <ImmersiveBar
        active
        isDark={false}
        prefs={DEFAULT_IMMERSIVE_PREFS}
        onChangePrefs={onChangePrefs}
        onExit={onExit}
      />,
    )
    expect(on.container.querySelector('.immersiveProgress')).not.toBeNull()
    expect(on.container.querySelector('.immersiveToolbar')).not.toBeNull()
    expect(on.getByText(FONT_PX.md)).toBeTruthy()

    fireEvent.click(on.getByText('A+'))
    expect(onChangePrefs).toHaveBeenCalledWith({ fontSize: 'lg', width: 'comfortable' })

    fireEvent.click(on.getByText('宽幅'))
    expect(onChangePrefs).toHaveBeenCalledWith({ fontSize: 'md', width: 'wide' })

    fireEvent.keyDown(window, { key: 'Escape' })
    expect(onExit).toHaveBeenCalledTimes(1)
  })

  it('persists, restores, and migrates legacy narrow width preference', () => {
    localStorage.clear()
    expect(loadImmersivePrefs()).toEqual(DEFAULT_IMMERSIVE_PREFS)

    localStorage.setItem('saudadeImmersivePrefs', JSON.stringify({ fontSize: 'lg', width: 'narrow' }))
    expect(loadImmersivePrefs()).toEqual({ fontSize: 'lg', width: 'comfortable' })

    saveImmersivePrefs({ fontSize: 'xl', width: 'wide' })
    expect(loadImmersivePrefs()).toEqual({ fontSize: 'xl', width: 'wide' })
  })
})
