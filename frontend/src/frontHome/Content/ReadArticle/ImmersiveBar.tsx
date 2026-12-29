import { useEffect, useState } from 'react'
import { recordUserChoice } from '../../../theme'
import { t as tr } from '../../../i18n'

export type ImmersiveFontSize = 'sm' | 'md' | 'lg'
export type ImmersiveWidth = 'narrow' | 'wide'

export interface ImmersivePrefs {
  fontSize: ImmersiveFontSize
  width: ImmersiveWidth
}

const PREFS_KEY = 'saudadeImmersivePrefs'
const FONT_SIZES: readonly ImmersiveFontSize[] = ['sm', 'md', 'lg']

export const DEFAULT_IMMERSIVE_PREFS: ImmersivePrefs = {
  fontSize: 'md',
  width: 'narrow',
}

export const loadImmersivePrefs = (): ImmersivePrefs => {
  try {
    const raw = JSON.parse(localStorage.getItem(PREFS_KEY) || 'null')
    if (!raw || typeof raw !== 'object') return { ...DEFAULT_IMMERSIVE_PREFS }
    const fontSize = FONT_SIZES.includes(raw.fontSize) ? raw.fontSize : DEFAULT_IMMERSIVE_PREFS.fontSize
    const width = raw.width === 'wide' ? 'wide' : 'narrow'
    return { fontSize, width }
  } catch {
    return { ...DEFAULT_IMMERSIVE_PREFS }
  }
}

export const saveImmersivePrefs = (prefs: ImmersivePrefs): void => {
  try {
    localStorage.setItem(PREFS_KEY, JSON.stringify(prefs))
  } catch {
    /* ignore storage failures */
  }
}

export const FONT_PX: Record<ImmersiveFontSize, string> = {
  sm: '16px',
  md: '18px',
  lg: '20px',
}

export const WIDTH_PX: Record<ImmersiveWidth, string> = {
  narrow: '760px',
  wide: '980px',
}

interface ImmersiveBarProps {
  active: boolean
  isDark: boolean
  prefs: ImmersivePrefs
  onChangePrefs: (next: ImmersivePrefs) => void
  onExit: () => void
}

export default function ImmersiveBar({ active, isDark, prefs, onChangePrefs, onExit }: ImmersiveBarProps) {
  const [progress, setProgress] = useState(0)

  useEffect(() => {
    if (!active) return
    const updateProgress = () => {
      const doc = document.documentElement
      const scrollable = Math.max(1, doc.scrollHeight - window.innerHeight)
      const ratio = Math.min(1, Math.max(0, (window.scrollY || doc.scrollTop) / scrollable))
      setProgress(Math.round(ratio * 1000) / 10)
    }
    updateProgress()
    window.addEventListener('scroll', updateProgress, { passive: true })
    window.addEventListener('resize', updateProgress, { passive: true })
    return () => {
      window.removeEventListener('scroll', updateProgress)
      window.removeEventListener('resize', updateProgress)
    }
  }, [active])

  useEffect(() => {
    if (!active) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      if (document.querySelector('.md-zoom-overlay, .ant-modal-wrap:not([style*="display: none"])')) return
      const tag = (e.target as HTMLElement | null)?.tagName
      if (tag === 'INPUT' || tag === 'TEXTAREA') return
      e.preventDefault()
      onExit()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [active, onExit])

  if (!active) return null

  const sizeIdx = FONT_SIZES.indexOf(prefs.fontSize)
  const stepFont = (delta: -1 | 1) => {
    const nextIdx = Math.min(FONT_SIZES.length - 1, Math.max(0, sizeIdx + delta))
    onChangePrefs({ ...prefs, fontSize: FONT_SIZES[nextIdx] })
  }

  const toggleTheme = () => {
    const next = !isDark
    try {
      localStorage.setItem('isDarkMode', String(next))
    } catch {
      /* ignore */
    }
    recordUserChoice(next ? 'dark' : 'light')
    window.dispatchEvent(new CustomEvent('darkmode-change', { detail: next }))
  }

  return (
    <>
      <div className="immersiveProgress" aria-hidden="true">
        <div className="immersiveProgressFill" style={{ width: `${progress}%` }} />
      </div>
      <aside className="immersiveToolbar" aria-label={tr('沉浸阅读控制栏')}>
        <div className="immersiveGroup">
          <button
            type="button"
            className="immersiveBtn"
            disabled={sizeIdx <= 0}
            title={tr('缩小字号')}
            onClick={() => stepFont(-1)}
          >
            A-
          </button>
          <button
            type="button"
            className="immersiveBtn"
            disabled={sizeIdx >= FONT_SIZES.length - 1}
            title={tr('放大字号')}
            onClick={() => stepFont(1)}
          >
            A+
          </button>
        </div>
        <span className="immersiveSep" aria-hidden="true" />
        <button
          type="button"
          className={`immersiveBtn${prefs.width === 'wide' ? ' is-active' : ''}`}
          title={prefs.width === 'wide' ? tr('切换标准阅读栏宽') : tr('切换宽栏阅读')}
          onClick={() => onChangePrefs({ ...prefs, width: prefs.width === 'wide' ? 'narrow' : 'wide' })}
        >
          {prefs.width === 'wide' ? tr('标准栏') : tr('宽栏')}
        </button>
        <button
          type="button"
          className="immersiveBtn"
          title={isDark ? tr('切换日间阅读') : tr('切换夜间阅读')}
          onClick={toggleTheme}
        >
          {isDark ? tr('日间') : tr('夜间')}
        </button>
        <span className="immersiveSep" aria-hidden="true" />
        <button
          type="button"
          className="immersiveBtn is-exit"
          title={tr('退出沉浸阅读 (Esc)')}
          onClick={onExit}
        >
          {tr('退出沉浸')}
        </button>
      </aside>
    </>
  )
}
