import { fireEvent, render } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import ImmersiveBar, {
  DEFAULT_IMMERSIVE_PREFS,
  loadImmersivePrefs,
  saveImmersivePrefs,
} from '../../src/frontHome/Content/ReadArticle/ImmersiveBar'

describe('ImmersiveBar', () => {
  it('returns null when inactive and renders progress + controls when active', () => {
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

    fireEvent.click(on.getByText('A+'))
    expect(onChangePrefs).toHaveBeenCalledWith({ fontSize: 'lg', width: 'narrow' })

    fireEvent.click(on.getByText('宽栏'))
    expect(onChangePrefs).toHaveBeenCalledWith({ fontSize: 'md', width: 'wide' })

    fireEvent.keyDown(window, { key: 'Escape' })
    expect(onExit).toHaveBeenCalledTimes(1)
  })

  it('persists and restores valid immersive reading preferences', () => {
    localStorage.clear()
    expect(loadImmersivePrefs()).toEqual(DEFAULT_IMMERSIVE_PREFS)
    saveImmersivePrefs({ fontSize: 'lg', width: 'wide' })
    expect(loadImmersivePrefs()).toEqual({ fontSize: 'lg', width: 'wide' })
  })
})
