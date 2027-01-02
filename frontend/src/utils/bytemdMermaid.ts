import type { BytemdPlugin } from 'bytemd'
import type { Mermaid, InitializeConfig } from 'mermaid'
import { getMermaidConfig } from './mermaidTheme'

let mermaidModulePromise: Promise<typeof import('mermaid')> | null = null
const instances: { light: Mermaid | null; dark: Mermaid | null } = { light: null, dark: null }
let renderSeq = 0

export const MIN_ZOOM = 0.25
export const MAX_ZOOM = 3.5
export const MIN_WINDOW_HEIGHT = 180
const TOP_MARGIN_PX = 54
const BOTTOM_MARGIN_PX = 36
const VERTICAL_PADDING_PX = TOP_MARGIN_PX + BOTTOM_MARGIN_PX

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v))
const roundZoom = (z: number): number => Math.round(clamp(z, MIN_ZOOM, MAX_ZOOM) * 100) / 100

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

/** Detect human-readable diagram kind from Mermaid source. */
export const detectMermaidKind = (source: string): string => {
  const first = source
    .split('\n')
    .map((line) => line.trim())
    .find((line) => line.length > 0 && !line.startsWith('%%') && !line.startsWith('---'))
  if (!first) return 'Mermaid'
  const head = first.toLowerCase()
  if (head.startsWith('flowchart') || head.startsWith('graph')) return 'Flowchart'
  if (head.startsWith('sequencediagram')) return 'Sequence'
  if (head.startsWith('statediagram')) return 'State'
  if (head.startsWith('classdiagram')) return 'Class'
  if (head.startsWith('erdiagram')) return 'ER Diagram'
  if (head.startsWith('gantt')) return 'Gantt'
  if (head.startsWith('pie')) return 'Pie'
  if (head.startsWith('mindmap')) return 'Mindmap'
  if (head.startsWith('timeline')) return 'Timeline'
  if (head.startsWith('gitgraph')) return 'GitGraph'
  if (head.startsWith('architecture')) return 'Architecture'
  if (head.startsWith('c4')) return 'C4'
  if (head.startsWith('xychart')) return 'XY Chart'
  if (head.startsWith('kanban')) return 'Kanban'
  if (head.startsWith('packet')) return 'Packet'
  return 'Mermaid'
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

export interface MermaidViewportPlan {
  initialZoom: number
  defaultHeight: number
  wide: boolean
}

/**
 * Compute adaptive inline zoom & natural container height with generous vertical margins:
 * - Top/bottom padding keeps the floating top-right control pill clear of diagram content.
 * - Diagrams narrower than the container keep crisp 1:1 scale; standard wide diagrams
 *   auto-fit edge-to-edge; ultra-wide ribbons clamp to a readable floor and pan smoothly.
 */
export const computeMermaidViewportPlan = (
  vbWidth: number,
  vbHeight: number,
  availableWidth: number,
  viewportHeight = 900,
): MermaidViewportPlan => {
  const safeAvail = availableWidth > 160 ? availableWidth : 740
  const safeVh = viewportHeight > 280 ? viewportHeight : 900
  const innerWidth = Math.max(140, safeAvail - 48)
  const maxDefaultHeight = Math.max(300, Math.min(760, Math.floor(safeVh * 0.8)))
  if (vbWidth <= 0 || vbHeight <= 0) {
    return { initialZoom: 1, defaultHeight: 280, wide: false }
  }
  const wide = vbWidth > innerWidth * 1.02
  let initialZoom = 1
  if (wide) {
    const widthFit = innerWidth / vbWidth
    initialZoom = roundZoom(Math.max(widthFit, 0.42))
  }
  const scaledHeight = vbHeight * initialZoom
  const innerHeightBudget = maxDefaultHeight - VERTICAL_PADDING_PX
  if (!wide && scaledHeight > innerHeightBudget) {
    const heightFit = innerHeightBudget / vbHeight
    initialZoom = roundZoom(clamp(heightFit, 0.55, initialZoom))
  }
  const renderedHeight = Math.ceil(vbHeight * initialZoom)
  const defaultHeight = clamp(renderedHeight + VERTICAL_PADDING_PX + 8, MIN_WINDOW_HEIGHT, maxDefaultHeight)
  return { initialZoom, defaultHeight, wide }
}

const parseSvgFragment = (svgMarkup: string): SVGSVGElement | null => {
  const parser = new DOMParser()
  const doc = parser.parseFromString(svgMarkup, 'image/svg+xml')
  if (doc.querySelector('parsererror')) return null
  const root = doc.documentElement
  if (!root || root.tagName.toLowerCase() !== 'svg') return null
  return document.importNode(root, true) as unknown as SVGSVGElement
}

const SVG_NS = 'http://www.w3.org/2000/svg'

const createIcon = (paths: string[]): SVGSVGElement => {
  const svg = document.createElementNS(SVG_NS, 'svg')
  svg.setAttribute('viewBox', '0 0 24 24')
  svg.setAttribute('width', '16')
  svg.setAttribute('height', '16')
  svg.setAttribute('fill', 'none')
  svg.setAttribute('stroke', 'currentColor')
  svg.setAttribute('stroke-width', '1.9')
  svg.setAttribute('stroke-linecap', 'round')
  svg.setAttribute('stroke-linejoin', 'round')
  svg.setAttribute('aria-hidden', 'true')
  for (const d of paths) {
    const path = document.createElementNS(SVG_NS, 'path')
    path.setAttribute('d', d)
    svg.appendChild(path)
  }
  return svg
}

const ICON_PATHS = {
  fit: [
    'M12 3v18',
    'M3 12h18',
    'M9 6l3-3 3 3',
    'M9 18l3 3 3-3',
    'M6 9l-3 3 3 3',
    'M18 9l3 3-3 3',
  ],
  zoomOut: ['M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16z', 'M21 21l-4.35-4.35', 'M8 11h6'],
  zoomIn: ['M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16z', 'M21 21l-4.35-4.35', 'M11 8v6', 'M8 11h6'],
  fullscreen: [
    'M4 9V5a1 1 0 0 1 1-1h4',
    'M20 9V5a1 1 0 0 0-1-1h-4',
    'M4 15v4a1 1 0 0 0 1 1h4',
    'M20 15v4a1 1 0 0 1-1 1h-4',
    'M9 9h6v6H9z',
  ],
  exitFullscreen: [
    'M9 4v4a1 1 0 0 1-1 1H4',
    'M15 4v4a1 1 0 0 0 1 1h4',
    'M9 20v-4a1 1 0 0 0-1-1H4',
    'M15 20v-4a1 1 0 0 1 1-1h4',
  ],
} as const

interface PanController {
  getPan: () => { x: number; y: number }
  setPan: (x: number, y: number) => void
  resetPan: () => void
}

/**
 * Free 2D canvas panning anywhere inside the Mermaid viewport (both over diagram nodes and
 * over the surrounding margin), using GPU-accelerated translate3d so dragging works even when
 * the diagram fits inside the frame.
 */
const attachCanvasPan = (
  wrapper: HTMLElement,
  viewport: HTMLElement,
  canvas: HTMLElement,
  onResetDoubleClick: () => void,
): PanController => {
  let panX = 0
  let panY = 0
  let pointerId: number | null = null
  let startX = 0
  let startY = 0
  let originX = 0
  let originY = 0
  let moved = false

  const clampPan = (x: number, y: number): [number, number] => {
    const vpW = viewport.clientWidth || 640
    const vpH = viewport.clientHeight || 360
    const contentW = canvas.scrollWidth || vpW
    const contentH = canvas.scrollHeight || vpH
    const maxX = Math.max(vpW * 0.65, contentW * 0.75)
    const maxY = Math.max(vpH * 0.65, contentH * 0.75)
    return [Math.round(clamp(x, -maxX, maxX)), Math.round(clamp(y, -maxY, maxY))]
  }

  const applyPan = (x: number, y: number) => {
    const [cx, cy] = clampPan(x, y)
    panX = cx
    panY = cy
    canvas.style.transform = `translate3d(${panX}px, ${panY}px, 0)`
    wrapper.dataset.mermaidPan = `${panX},${panY}`
  }

  viewport.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return
    const target = e.target as HTMLElement
    if (target.closest('a,button,.bytemd-mermaid-controls,.bytemd-mermaid-resizer')) return
    pointerId = e.pointerId
    startX = e.clientX
    startY = e.clientY
    originX = panX
    originY = panY
    moved = false
    e.preventDefault()
  })

  viewport.addEventListener('pointermove', (e) => {
    if (pointerId !== e.pointerId) return
    const dx = e.clientX - startX
    const dy = e.clientY - startY
    if (!moved && (Math.abs(dx) > 2 || Math.abs(dy) > 2)) {
      moved = true
      viewport.classList.add('is-panning')
      try {
        viewport.setPointerCapture(e.pointerId)
      } catch {
        /* ignore capture failure on synthetic pointers */
      }
    }
    if (moved) {
      applyPan(originX + dx, originY + dy)
    }
  })

  const finish = (e: PointerEvent) => {
    if (pointerId !== e.pointerId) return
    pointerId = null
    viewport.classList.remove('is-panning')
  }

  viewport.addEventListener('pointerup', finish)
  viewport.addEventListener('pointercancel', finish)
  viewport.addEventListener('dblclick', (e) => {
    const target = e.target as HTMLElement
    if (target.closest('a,button,.bytemd-mermaid-controls,.bytemd-mermaid-resizer')) return
    onResetDoubleClick()
  })

  applyPan(0, 0)

  return {
    getPan: () => ({ x: panX, y: panY }),
    setPan: (x, y) => applyPan(x, y),
    resetPan: () => applyPan(0, 0),
  }
}

const attachWindowResizer = (
  resizer: HTMLElement,
  viewport: HTMLElement,
  wrapper: HTMLElement,
  getDefaultHeight: () => number,
  onManualResize: () => void,
  onResetResize: () => void,
) => {
  let pointerId: number | null = null
  let startY = 0
  let startHeight = 280

  resizer.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || wrapper.classList.contains('is-fullscreen')) return
    e.preventDefault()
    pointerId = e.pointerId
    startY = e.clientY
    startHeight = viewport.getBoundingClientRect().height || getDefaultHeight()
    wrapper.classList.add('is-resizing')
    onManualResize()
    try {
      resizer.setPointerCapture(e.pointerId)
    } catch {
      /* ignore synthetic pointer capture failure */
    }
  })

  resizer.addEventListener('pointermove', (e) => {
    if (pointerId !== e.pointerId) return
    const maxHeight = Math.max(360, Math.floor((window.innerHeight || 900) * 0.88))
    const nextHeight = Math.round(clamp(startHeight + (e.clientY - startY), MIN_WINDOW_HEIGHT, maxHeight))
    viewport.style.height = `${nextHeight}px`
  })

  const finish = (e: PointerEvent) => {
    if (pointerId !== e.pointerId) return
    pointerId = null
    wrapper.classList.remove('is-resizing')
  }

  resizer.addEventListener('pointerup', finish)
  resizer.addEventListener('pointercancel', finish)
  resizer.addEventListener('dblclick', () => {
    if (wrapper.classList.contains('is-fullscreen')) return
    onResetResize()
    viewport.style.height = `${getDefaultHeight()}px`
  })
}

/** Render all `code.language-mermaid` blocks inside `root` as adaptive, freely pannable interactive SVG diagrams. */
export const renderMermaidBlocks = (root: HTMLElement, isDark: boolean): (() => void) => {
  let cancelled = false
  const cleanups: Array<() => void> = []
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
          if (cancelled) return
          if (!pre.isConnected) continue
          const svg = parseSvgFragment(result.svg)
          if (!svg) {
            delete pre.dataset.mermaidRendering
            continue
          }
          const prevHead = pre.previousElementSibling
          if (prevHead?.classList.contains('code-block-head')) {
            prevHead.remove()
          }

          const wrapper = document.createElement('div')
          wrapper.className = 'bytemd-mermaid'
          wrapper.dataset.mermaidRenderer = 'adaptive-svg'

          const controls = document.createElement('div')
          controls.className = 'bytemd-mermaid-controls'
          controls.dataset.mermaidUi = '1'

          const makeIconBtn = (icon: readonly string[], action: string, title: string) => {
            const btn = document.createElement('button')
            btn.type = 'button'
            btn.className = 'bytemd-mermaid-icon-btn'
            btn.dataset.mermaidAction = action
            btn.title = title
            btn.setAttribute('aria-label', title)
            btn.appendChild(createIcon([...icon]))
            return btn
          }

          const fitBtn = makeIconBtn(ICON_PATHS.fit, 'fit', '自适应复位')
          const zoomOutBtn = makeIconBtn(ICON_PATHS.zoomOut, 'zoom-out', '缩小')
          const zoomInBtn = makeIconBtn(ICON_PATHS.zoomIn, 'zoom-in', '放大')
          const fullscreenBtn = makeIconBtn(ICON_PATHS.fullscreen, 'fullscreen', '全屏查看')

          controls.append(fitBtn, zoomOutBtn, zoomInBtn, fullscreenBtn)

          const viewport = document.createElement('div')
          viewport.className = 'bytemd-mermaid-viewport'

          const canvas = document.createElement('div')
          canvas.className = 'bytemd-mermaid-canvas'
          canvas.appendChild(svg)
          viewport.appendChild(canvas)

          const resizer = document.createElement('div')
          resizer.className = 'bytemd-mermaid-resizer'
          resizer.setAttribute('role', 'separator')
          resizer.setAttribute('aria-orientation', 'horizontal')
          resizer.setAttribute('aria-label', '拖拽调节图表高度（双击自适应）')
          resizer.title = '拖拽底边调高（双击恢复自适应）'
          const grip = document.createElement('span')
          grip.className = 'bytemd-mermaid-grip'
          resizer.appendChild(grip)

          wrapper.append(controls, viewport, resizer)
          pre.replaceWith(wrapper)

          const [vbW, vbH] = parseSvgIntrinsicSize(svg)
          let manualZoom = false
          let manualHeight = false
          let isFullscreen = false
          let zoom = 1
          let currentPlan = computeMermaidViewportPlan(
            vbW,
            vbH,
            viewport.clientWidth || root.clientWidth || 740,
            window.innerHeight || 900,
          )
          let placeholder: Comment | null = null
          let fsBackdrop: HTMLDivElement | null = null
          let prevOverflow = ''
          let panCtrl: PanController | null = null

          const applyZoom = (nextZoom: number) => {
            zoom = roundZoom(nextZoom)
            wrapper.dataset.mermaidZoom = String(Math.round(zoom * 100))
            if (vbW > 0 && vbH > 0) {
              svg.style.width = `${Math.max(80, Math.round(vbW * zoom))}px`
              svg.style.height = `${Math.max(40, Math.round(vbH * zoom))}px`
              svg.style.maxWidth = 'none'
              svg.style.maxHeight = 'none'
            }
            if (panCtrl) {
              const cur = panCtrl.getPan()
              panCtrl.setPan(cur.x, cur.y)
            }
          }

          const fitToFullscreen = () => {
            if (vbW <= 0 || vbH <= 0) return
            const padW = Math.max(240, (viewport.clientWidth || window.innerWidth - 48) - 80)
            const padH = Math.max(180, (viewport.clientHeight || window.innerHeight - 48) - 110)
            const scale = Math.min(padW / vbW, padH / vbH, 2)
            applyZoom(scale)
            panCtrl?.resetPan()
          }

          const applyAdaptiveLayout = (force = false) => {
            if (isFullscreen) {
              if (force || !manualZoom) fitToFullscreen()
              return
            }
            const availW = wrapper.clientWidth || root.clientWidth || 740
            currentPlan = computeMermaidViewportPlan(vbW, vbH, availW, window.innerHeight || 900)
            wrapper.dataset.mermaidWide = currentPlan.wide ? '1' : '0'
            if (force || !manualHeight) {
              viewport.style.height = `${currentPlan.defaultHeight}px`
            }
            if (force || !manualZoom) {
              applyZoom(currentPlan.initialZoom)
              panCtrl?.resetPan()
            }
          }

          const resetView = () => {
            manualZoom = false
            manualHeight = false
            applyAdaptiveLayout(true)
            panCtrl?.resetPan()
          }

          const setFullscreenIcon = (active: boolean) => {
            fullscreenBtn.replaceChildren(
              createIcon([...(active ? ICON_PATHS.exitFullscreen : ICON_PATHS.fullscreen)]),
            )
            const label = active ? '退出全屏 (Esc)' : '全屏查看'
            fullscreenBtn.title = label
            fullscreenBtn.setAttribute('aria-label', label)
            fullscreenBtn.classList.toggle('is-active', active)
          }

          const exitFullscreen = () => {
            if (!isFullscreen) return
            isFullscreen = false
            wrapper.classList.remove('is-fullscreen', 'is-dark-overlay')
            if (placeholder && placeholder.parentNode) {
              placeholder.parentNode.replaceChild(wrapper, placeholder)
            }
            placeholder = null
            fsBackdrop?.remove()
            fsBackdrop = null
            document.body.style.overflow = prevOverflow
            viewport.style.height = ''
            setFullscreenIcon(false)
            manualZoom = false
            manualHeight = false
            window.requestAnimationFrame(() => applyAdaptiveLayout(true))
          }

          const enterFullscreen = () => {
            if (isFullscreen) return
            isFullscreen = true
            const darkNow = Boolean(
              wrapper.closest('.frontDark, .washiDark, .ucDark')
              || document.documentElement.dataset.sceneDark === 'true'
              || document.querySelector('.frontDark')
            )
            placeholder = document.createComment('mermaid-fullscreen-anchor')
            wrapper.parentNode?.insertBefore(placeholder, wrapper)

            fsBackdrop = document.createElement('div')
            fsBackdrop.className = `bytemd-mermaid-backdrop${darkNow ? ' is-dark' : ''}`
            fsBackdrop.addEventListener('click', (e) => {
              if (e.target === fsBackdrop) exitFullscreen()
            })

            prevOverflow = document.body.style.overflow
            document.body.style.overflow = 'hidden'
            wrapper.classList.add('is-fullscreen')
            if (darkNow) wrapper.classList.add('is-dark-overlay')
            viewport.style.height = '100%'
            fsBackdrop.appendChild(wrapper)
            document.body.appendChild(fsBackdrop)
            setFullscreenIcon(true)
            manualZoom = false
            window.requestAnimationFrame(() => fitToFullscreen())
          }

          const onKeyDown = (e: KeyboardEvent) => {
            if (!isFullscreen || e.key !== 'Escape') return
            e.preventDefault()
            e.stopPropagation()
            exitFullscreen()
          }
          window.addEventListener('keydown', onKeyDown, true)

          fitBtn.addEventListener('click', resetView)
          zoomOutBtn.addEventListener('click', () => {
            manualZoom = true
            applyZoom(zoom / 1.2)
          })
          zoomInBtn.addEventListener('click', () => {
            manualZoom = true
            applyZoom(zoom * 1.2)
          })
          fullscreenBtn.addEventListener('click', () => {
            if (isFullscreen) exitFullscreen()
            else enterFullscreen()
          })

          // Wheel zoom: Ctrl/Cmd+wheel inline, plain wheel inside fullscreen.
          viewport.addEventListener(
            'wheel',
            (e) => {
              if (!isFullscreen && !e.ctrlKey && !e.metaKey) return
              e.preventDefault()
              manualZoom = true
              const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12
              applyZoom(zoom * factor)
            },
            { passive: false },
          )

          panCtrl = attachCanvasPan(wrapper, viewport, canvas, resetView)
          applyAdaptiveLayout(true)
          attachWindowResizer(
            resizer,
            viewport,
            wrapper,
            () => currentPlan.defaultHeight,
            () => {
              manualHeight = true
            },
            () => {
              manualHeight = false
            },
          )

          let ro: ResizeObserver | null = null
          if (typeof ResizeObserver !== 'undefined') {
            let lastWidth = wrapper.clientWidth
            ro = new ResizeObserver(() => {
              if (isFullscreen) return
              const nextWidth = wrapper.clientWidth
              if (nextWidth > 0 && Math.abs(nextWidth - lastWidth) > 8) {
                lastWidth = nextWidth
                applyAdaptiveLayout(false)
              }
            })
            ro.observe(wrapper)
          }

          cleanups.push(() => {
            window.removeEventListener('keydown', onKeyDown, true)
            ro?.disconnect()
            if (isFullscreen) exitFullscreen()
          })
        } catch {
          delete pre.dataset.mermaidRendering
        }
      }
    })
    .catch(() => {
      /* Keep fallback markdown code block if Mermaid chunk fails to load. */
    })

  return () => {
    cancelled = true
    for (const fn of cleanups) fn()
  }
}

export const createMermaidPlugin = (isDark: boolean): BytemdPlugin => ({
  viewerEffect({ markdownBody }) {
    return renderMermaidBlocks(markdownBody, isDark)
  },
})
