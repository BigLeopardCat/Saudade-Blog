import type { BytemdPlugin } from 'bytemd'
import type { Mermaid, InitializeConfig } from 'mermaid'
import { getMermaidConfig } from './mermaidTheme'

let mermaidModulePromise: Promise<typeof import('mermaid')> | null = null
const instances: { light: Mermaid | null; dark: Mermaid | null } = { light: null, dark: null }
let renderSeq = 0

const loadMermaidInstance = async (isDark: boolean): Promise<Mermaid> => {
  const key = isDark ? 'dark' : 'light'
  const cached = instances[key]
  if (cached) return cached
  if (!mermaidModulePromise) {
    mermaidModulePromise = import('mermaid')
  }
  const mod = await mermaidModulePromise
  const instance = mod.createMermaid()
  instance.initialize(getMermaidConfig(isDark) as unknown as InitializeConfig)
  instances[key] = instance
  return instance
}

/** Parse intrinsic SVG width/height from viewBox or explicit width/height attributes. */
export const parseSvgIntrinsicSize = (svg: SVGSVGElement): [number, number] => {
  const rawViewBox = svg.getAttribute('viewBox')
  if (rawViewBox) {
    const parts = rawViewBox
      .trim()
      .split(/[\s,]+/)
      .map(Number)
    if (parts.length === 4 && parts.every(Number.isFinite) && parts[2] > 0 && parts[3] > 0) {
      return [parts[2], parts[3]]
    }
  }
  const w = parseFloat(svg.getAttribute('width') || '')
  const h = parseFloat(svg.getAttribute('height') || '')
  if (Number.isFinite(w) && w > 0 && Number.isFinite(h) && h > 0) {
    return [w, h]
  }
  return [0, 0]
}

export interface MermaidLayoutMetrics {
  wide: boolean
  scrollWidth: number
  scrollHeight: number
}

/**
 * Decide whether a diagram is wide enough that shrinking to 100% would crush labels
 * into an unreadable thin strip. When wide, keep a readable inline pixel width (~94% of
 * intrinsic width, bounded by viewport height) inside a horizontally scrollable viewport.
 */
export const computeMermaidLayout = (
  vbWidth: number,
  vbHeight: number,
  availableWidth: number,
  viewportHeight = 900,
): MermaidLayoutMetrics => {
  const safeAvail = availableWidth > 120 ? availableWidth : 720
  const safeVh = viewportHeight > 240 ? viewportHeight : 900
  if (vbWidth <= 0 || vbHeight <= 0) {
    return { wide: false, scrollWidth: 0, scrollHeight: 0 }
  }
  const maxInlineHeight = Math.max(180, Math.floor(safeVh * 0.66))
  const scale = Math.min(0.94, maxInlineHeight / vbHeight)
  const targetWidth = Math.round(vbWidth * scale)
  const targetHeight = Math.max(48, Math.round(vbHeight * scale))
  // Engage horizontal scroll only when the readable size genuinely exceeds the reading column.
  const wide = targetWidth > Math.round(safeAvail * 1.1)
  if (!wide) {
    return { wide: false, scrollWidth: Math.round(vbWidth), scrollHeight: Math.round(vbHeight) }
  }
  return { wide: true, scrollWidth: targetWidth, scrollHeight: targetHeight }
}

const parseSvgFragment = (svgMarkup: string): SVGSVGElement | null => {
  const parser = new DOMParser()
  const doc = parser.parseFromString(svgMarkup, 'image/svg+xml')
  if (doc.querySelector('parsererror')) return null
  const root = doc.documentElement
  if (!root || root.tagName.toLowerCase() !== 'svg') return null
  return document.importNode(root, true) as unknown as SVGSVGElement
}

const applyMode = (
  wrapper: HTMLElement,
  svg: SVGSVGElement,
  viewport: HTMLElement,
  toggleBtn: HTMLButtonElement | null,
  hintEl: HTMLElement | null,
  mode: 'scroll' | 'fit',
  metrics: MermaidLayoutMetrics,
) => {
  wrapper.dataset.mermaidMode = mode
  if (metrics.wide && mode === 'scroll') {
    svg.style.width = `${metrics.scrollWidth}px`
    svg.style.height = `${metrics.scrollHeight}px`
    svg.style.maxWidth = 'none'
    svg.style.maxHeight = 'none'
    if (toggleBtn) toggleBtn.textContent = '适应宽度'
    if (hintEl) hintEl.hidden = false
  } else {
    svg.style.removeProperty('width')
    svg.style.removeProperty('height')
    svg.style.maxWidth = '100%'
    svg.style.maxHeight = '70vh'
    viewport.scrollLeft = 0
    if (toggleBtn) toggleBtn.textContent = '原尺寸滚动'
    if (hintEl) hintEl.hidden = true
  }
  updateScrollCues(wrapper, viewport)
}

const updateScrollCues = (wrapper: HTMLElement, viewport: HTMLElement) => {
  const maxScroll = viewport.scrollWidth - viewport.clientWidth
  if (wrapper.dataset.mermaidMode !== 'scroll' || maxScroll <= 4) {
    wrapper.classList.remove('can-scroll-left', 'can-scroll-right')
    return
  }
  wrapper.classList.toggle('can-scroll-left', viewport.scrollLeft > 4)
  wrapper.classList.toggle('can-scroll-right', viewport.scrollLeft < maxScroll - 4)
}

const attachDragPan = (wrapper: HTMLElement, viewport: HTMLElement) => {
  let pointerId: number | null = null
  let startX = 0
  let startScrollLeft = 0
  let moved = false

  viewport.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || wrapper.dataset.mermaidMode !== 'scroll') return
    if (viewport.scrollWidth <= viewport.clientWidth + 4) return
    if ((e.target as HTMLElement).closest('a,button,.bytemd-mermaid-toolbar')) return
    pointerId = e.pointerId
    startX = e.clientX
    startScrollLeft = viewport.scrollLeft
    moved = false
  })

  viewport.addEventListener('pointermove', (e) => {
    if (pointerId !== e.pointerId) return
    const dx = e.clientX - startX
    if (!moved && Math.abs(dx) > 5) {
      moved = true
      viewport.classList.add('is-dragging')
      try {
        viewport.setPointerCapture(e.pointerId)
      } catch {
        /* ignore capture failure on synthetic pointers */
      }
    }
    if (moved) {
      viewport.scrollLeft = startScrollLeft - dx
      updateScrollCues(wrapper, viewport)
    }
  })

  const finish = (e: PointerEvent) => {
    if (pointerId !== e.pointerId) return
    pointerId = null
    viewport.classList.remove('is-dragging')
    if (moved) {
      wrapper.dataset.mermaidDragged = '1'
      window.setTimeout(() => {
        delete wrapper.dataset.mermaidDragged
      }, 80)
    }
  }

  viewport.addEventListener('pointerup', finish)
  viewport.addEventListener('pointercancel', finish)
  viewport.addEventListener('scroll', () => updateScrollCues(wrapper, viewport), { passive: true })
}

/** Render all `code.language-mermaid` blocks inside `root` using Mermaid v13. */
export const renderMermaidBlocks = (root: HTMLElement, isDark: boolean): (() => void) => {
  let cancelled = false
  const codes = Array.from(root.querySelectorAll<HTMLElement>('pre > code.language-mermaid'))
  if (codes.length === 0) return () => {}

  void loadMermaidInstance(isDark)
    .then(async (mermaid) => {
      if (cancelled) return
      for (const code of codes) {
        if (cancelled) return
        const pre = code.parentElement
        if (!pre || !pre.isConnected) continue
        if (pre.dataset.mermaidRendering === '1') continue
        const source = code.textContent?.trim() || ''
        if (!source) continue
        pre.dataset.mermaidRendering = '1'
        const id = `saudade-mermaid-${++renderSeq}`
        try {
          const result = await mermaid.render(id, source)
          if (cancelled || !pre.isConnected) return
          const svg = parseSvgFragment(result.svg)
          if (!svg) {
            delete pre.dataset.mermaidRendering
            continue
          }
          // Drop any stale code-block-head inserted prior to async Mermaid render.
          const prevHead = pre.previousElementSibling
          if (prevHead?.classList.contains('code-block-head')) {
            prevHead.remove()
          }

          const wrapper = document.createElement('div')
          wrapper.className = 'bytemd-mermaid'

          const toolbar = document.createElement('div')
          toolbar.className = 'bytemd-mermaid-toolbar'
          toolbar.dataset.mermaidUi = '1'

          const hint = document.createElement('span')
          hint.className = 'bytemd-mermaid-hint'
          hint.textContent = '左右滑动或拖动查看'
          hint.hidden = true

          const actions = document.createElement('div')
          actions.className = 'bytemd-mermaid-actions'

          const zoomBtn = document.createElement('button')
          zoomBtn.type = 'button'
          zoomBtn.className = 'bytemd-mermaid-btn'
          zoomBtn.dataset.mermaidAction = 'zoom'
          zoomBtn.textContent = '放大查看'

          const viewport = document.createElement('div')
          viewport.className = 'bytemd-mermaid-viewport'

          const canvas = document.createElement('div')
          canvas.className = 'bytemd-mermaid-canvas'
          canvas.appendChild(svg)
          viewport.appendChild(canvas)

          toolbar.appendChild(hint)
          toolbar.appendChild(actions)
          wrapper.appendChild(toolbar)
          wrapper.appendChild(viewport)

          pre.replaceWith(wrapper)

          const [vbW, vbH] = parseSvgIntrinsicSize(svg)
          const availW = viewport.clientWidth || root.clientWidth || 720
          const metrics = computeMermaidLayout(vbW, vbH, availW, window.innerHeight || 900)
          wrapper.dataset.mermaidWide = metrics.wide ? '1' : '0'

          let toggleBtn: HTMLButtonElement | null = null
          if (metrics.wide) {
            toggleBtn = document.createElement('button')
            toggleBtn.type = 'button'
            toggleBtn.className = 'bytemd-mermaid-btn'
            toggleBtn.dataset.mermaidAction = 'toggle-fit'
            toggleBtn.addEventListener('click', (e) => {
              e.stopPropagation()
              const nextMode = wrapper.dataset.mermaidMode === 'scroll' ? 'fit' : 'scroll'
              applyMode(wrapper, svg, viewport, toggleBtn, hint, nextMode, metrics)
            })
            actions.appendChild(toggleBtn)
          }
          actions.appendChild(zoomBtn)

          applyMode(wrapper, svg, viewport, toggleBtn, hint, metrics.wide ? 'scroll' : 'fit', metrics)
          attachDragPan(wrapper, viewport)
        } catch {
          // Preserve raw source code block cleanly if a diagram fails to parse.
          delete pre.dataset.mermaidRendering
        }
      }
    })
    .catch(() => {
      /* Keep fallback markdown code block if Mermaid chunk fails to load. */
    })

  return () => {
    cancelled = true
  }
}

export const createMermaidPlugin = (isDark: boolean): BytemdPlugin => ({
  viewerEffect({ markdownBody }) {
    return renderMermaidBlocks(markdownBody, isDark)
  },
})
