import type { BytemdPlugin } from 'bytemd'
import type { Mermaid, InitializeConfig } from 'mermaid'
import { getMermaidConfig } from './mermaidTheme'

let mermaidModulePromise: Promise<typeof import('mermaid')> | null = null
const instances: { light: Mermaid | null; dark: Mermaid | null } = { light: null, dark: null }
let renderSeq = 0

export const MIN_ZOOM = 0.3
export const MAX_ZOOM = 3
export const MIN_WINDOW_HEIGHT = 140

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v))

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

/** Detect human-readable diagram kind from Mermaid source for the VSCode-style header badge. */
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
 * Compute VSCode-style initial zoom & viewport window height:
 * - Wide horizontal diagrams stay crisp at 100% readable scale inside a generous scrollable canvas
 *   instead of being crushed into an unreadable ribbon.
 * - Tall/complex diagrams get a comfortable bounded window height that users can freely resize.
 */
export const computeMermaidViewportPlan = (
  vbWidth: number,
  vbHeight: number,
  availableWidth: number,
  viewportHeight = 900,
): MermaidViewportPlan => {
  const safeAvail = availableWidth > 160 ? availableWidth : 740
  const safeVh = viewportHeight > 280 ? viewportHeight : 900
  const maxDefaultHeight = Math.max(220, Math.min(480, Math.floor(safeVh * 0.56)))
  if (vbWidth <= 0 || vbHeight <= 0) {
    return { initialZoom: 1, defaultHeight: 260, wide: false }
  }
  const wide = vbWidth > safeAvail * 1.05
  // Keep readable scale: horizontal diagrams stay at 1:1; tall diagrams stay >= 72% readable.
  let initialZoom = 1
  if (!wide && vbHeight > maxDefaultHeight - 36) {
    initialZoom = clamp(Math.round(((maxDefaultHeight - 36) / vbHeight) * 100) / 100, 0.72, 1)
  }
  const renderedHeight = Math.round(vbHeight * initialZoom)
  const defaultHeight = clamp(renderedHeight + 56, 180, maxDefaultHeight)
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

const copyPlainText = async (text: string): Promise<boolean> => {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch {
    /* fallback below */
  }
  try {
    const ta = document.createElement('textarea')
    ta.value = text
    ta.style.position = 'fixed'
    ta.style.opacity = '0'
    document.body.appendChild(ta)
    ta.select()
    const ok = document.execCommand('copy')
    ta.remove()
    return ok
  } catch {
    return false
  }
}

const updateScrollCues = (wrapper: HTMLElement, viewport: HTMLElement) => {
  const maxX = viewport.scrollWidth - viewport.clientWidth
  wrapper.classList.toggle('can-scroll-left', maxX > 4 && viewport.scrollLeft > 4)
  wrapper.classList.toggle('can-scroll-right', maxX > 4 && viewport.scrollLeft < maxX - 4)
}

const attachCanvasPan = (wrapper: HTMLElement, viewport: HTMLElement) => {
  let pointerId: number | null = null
  let startX = 0
  let startY = 0
  let startLeft = 0
  let startTop = 0
  let moved = false

  viewport.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return
    const target = e.target as HTMLElement
    // Preserve native SVG text selection when clicking directly on labels.
    if (target.closest('a,button,text,tspan,foreignObject,.nodeLabel,.edgeLabel')) return
    const canScrollX = viewport.scrollWidth > viewport.clientWidth + 4
    const canScrollY = viewport.scrollHeight > viewport.clientHeight + 4
    if (!canScrollX && !canScrollY) return
    pointerId = e.pointerId
    startX = e.clientX
    startY = e.clientY
    startLeft = viewport.scrollLeft
    startTop = viewport.scrollTop
    moved = false
  })

  viewport.addEventListener('pointermove', (e) => {
    if (pointerId !== e.pointerId) return
    const dx = e.clientX - startX
    const dy = e.clientY - startY
    if (!moved && (Math.abs(dx) > 4 || Math.abs(dy) > 4)) {
      moved = true
      viewport.classList.add('is-panning')
      try {
        viewport.setPointerCapture(e.pointerId)
      } catch {
        /* ignore capture failure on synthetic pointers */
      }
    }
    if (moved) {
      viewport.scrollLeft = startLeft - dx
      viewport.scrollTop = startTop - dy
      updateScrollCues(wrapper, viewport)
    }
  })

  const finish = (e: PointerEvent) => {
    if (pointerId !== e.pointerId) return
    pointerId = null
    viewport.classList.remove('is-panning')
  }

  viewport.addEventListener('pointerup', finish)
  viewport.addEventListener('pointercancel', finish)
  viewport.addEventListener('scroll', () => updateScrollCues(wrapper, viewport), { passive: true })
}

const attachWindowResizer = (
  resizer: HTMLElement,
  viewport: HTMLElement,
  wrapper: HTMLElement,
  defaultHeight: number,
) => {
  let pointerId: number | null = null
  let startY = 0
  let startHeight = defaultHeight

  resizer.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return
    e.preventDefault()
    pointerId = e.pointerId
    startY = e.clientY
    startHeight = viewport.getBoundingClientRect().height || defaultHeight
    wrapper.classList.add('is-resizing')
    try {
      resizer.setPointerCapture(e.pointerId)
    } catch {
      /* ignore synthetic pointer capture failure */
    }
  })

  resizer.addEventListener('pointermove', (e) => {
    if (pointerId !== e.pointerId) return
    const maxHeight = Math.max(320, Math.floor((window.innerHeight || 900) * 0.85))
    const nextHeight = Math.round(clamp(startHeight + (e.clientY - startY), MIN_WINDOW_HEIGHT, maxHeight))
    viewport.style.height = `${nextHeight}px`
    updateScrollCues(wrapper, viewport)
  })

  const finish = (e: PointerEvent) => {
    if (pointerId !== e.pointerId) return
    pointerId = null
    wrapper.classList.remove('is-resizing')
  }

  resizer.addEventListener('pointerup', finish)
  resizer.addEventListener('pointercancel', finish)
  resizer.addEventListener('dblclick', () => {
    viewport.style.height = `${defaultHeight}px`
    updateScrollCues(wrapper, viewport)
  })
}

/** Render all `code.language-mermaid` blocks inside `root` as VSCode-style interactive resizable SVG canvases. */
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
          wrapper.dataset.mermaidRenderer = 'vscode-svg'

          const toolbar = document.createElement('div')
          toolbar.className = 'bytemd-mermaid-toolbar'
          toolbar.dataset.mermaidUi = '1'

          const meta = document.createElement('div')
          meta.className = 'bytemd-mermaid-meta'

          const kindBadge = document.createElement('span')
          kindBadge.className = 'bytemd-mermaid-badge'
          kindBadge.textContent = detectMermaidKind(source)

          const zoomReadout = document.createElement('span')
          zoomReadout.className = 'bytemd-mermaid-zoom-readout'
          zoomReadout.textContent = '100%'

          const hint = document.createElement('span')
          hint.className = 'bytemd-mermaid-hint'
          hint.textContent = 'Ctrl+滚轮缩放 · 拖动底部调高'

          meta.appendChild(kindBadge)
          meta.appendChild(zoomReadout)
          meta.appendChild(hint)

          const actions = document.createElement('div')
          actions.className = 'bytemd-mermaid-actions'

          const makeBtn = (label: string, action: string, title: string) => {
            const btn = document.createElement('button')
            btn.type = 'button'
            btn.className = 'bytemd-mermaid-btn'
            btn.dataset.mermaidAction = action
            btn.textContent = label
            btn.title = title
            btn.setAttribute('aria-label', title)
            return btn
          }

          const zoomOutBtn = makeBtn('−', 'zoom-out', '缩小图表')
          const zoomInBtn = makeBtn('+', 'zoom-in', '放大图表')
          const fitBtn = makeBtn('适应', 'fit', '适应窗口宽度')
          const resetBtn = makeBtn('1:1', 'reset', '恢复 100% 原比例')
          const expandBtn = makeBtn('加宽', 'expand', '切换宽屏画布')
          const sourceBtn = makeBtn('源码', 'source', '查看 Mermaid 源码')

          actions.append(zoomOutBtn, zoomInBtn, fitBtn, resetBtn, expandBtn, sourceBtn)
          toolbar.append(meta, actions)

          const viewport = document.createElement('div')
          viewport.className = 'bytemd-mermaid-viewport'

          const canvas = document.createElement('div')
          canvas.className = 'bytemd-mermaid-canvas'
          canvas.appendChild(svg)
          viewport.appendChild(canvas)

          const sourcePanel = document.createElement('div')
          sourcePanel.className = 'bytemd-mermaid-source'
          sourcePanel.hidden = true
          const sourcePre = document.createElement('pre')
          const sourceCode = document.createElement('code')
          sourceCode.textContent = source
          sourcePre.appendChild(sourceCode)
          const copyBtn = makeBtn('复制源码', 'copy-source', '复制 Mermaid 源码')
          copyBtn.classList.add('bytemd-mermaid-copy')
          copyBtn.addEventListener('click', () => {
            void copyPlainText(source).then((ok) => {
              copyBtn.textContent = ok ? '已复制' : '复制失败'
              window.setTimeout(() => {
                copyBtn.textContent = '复制源码'
              }, 1400)
            })
          })
          sourcePanel.append(copyBtn, sourcePre)

          const resizer = document.createElement('div')
          resizer.className = 'bytemd-mermaid-resizer'
          resizer.setAttribute('role', 'separator')
          resizer.setAttribute('aria-orientation', 'horizontal')
          resizer.setAttribute('aria-label', '拖拽调节图表窗口高度（双击恢复默认）')
          resizer.title = '上下拖拽调节窗口高度（双击恢复默认）'
          const grip = document.createElement('span')
          grip.className = 'bytemd-mermaid-grip'
          resizer.appendChild(grip)

          wrapper.append(toolbar, viewport, sourcePanel, resizer)
          pre.replaceWith(wrapper)

          const [vbW, vbH] = parseSvgIntrinsicSize(svg)
          const availW = viewport.clientWidth || root.clientWidth || 740
          const plan = computeMermaidViewportPlan(vbW, vbH, availW, window.innerHeight || 900)
          wrapper.dataset.mermaidWide = plan.wide ? '1' : '0'
          viewport.style.height = `${plan.defaultHeight}px`

          let zoom = plan.initialZoom

          const applyZoom = (nextZoom: number) => {
            zoom = Math.round(clamp(nextZoom, MIN_ZOOM, MAX_ZOOM) * 100) / 100
            wrapper.dataset.mermaidZoom = String(Math.round(zoom * 100))
            zoomReadout.textContent = `${Math.round(zoom * 100)}%`
            if (vbW > 0 && vbH > 0) {
              svg.style.width = `${Math.max(80, Math.round(vbW * zoom))}px`
              svg.style.height = `${Math.max(40, Math.round(vbH * zoom))}px`
              svg.style.maxWidth = 'none'
              svg.style.maxHeight = 'none'
            }
            updateScrollCues(wrapper, viewport)
          }

          zoomOutBtn.addEventListener('click', () => applyZoom(zoom / 1.2))
          zoomInBtn.addEventListener('click', () => applyZoom(zoom * 1.2))
          resetBtn.addEventListener('click', () => {
            applyZoom(1)
            viewport.style.height = `${plan.defaultHeight}px`
            updateScrollCues(wrapper, viewport)
          })
          fitBtn.addEventListener('click', () => {
            if (vbW <= 0 || vbH <= 0) return
            const padW = Math.max(120, viewport.clientWidth - 28)
            const padH = Math.max(100, viewport.clientHeight - 24)
            const scale = Math.min(padW / vbW, padH / vbH, 1.5)
            applyZoom(scale)
            viewport.scrollTo({ left: 0, top: 0 })
          })
          expandBtn.addEventListener('click', () => {
            const expanded = wrapper.classList.toggle('is-expanded')
            expandBtn.textContent = expanded ? '还原宽' : '加宽'
            expandBtn.classList.toggle('is-active', expanded)
            window.requestAnimationFrame(() => updateScrollCues(wrapper, viewport))
          })
          sourceBtn.addEventListener('click', () => {
            const showing = sourcePanel.hidden
            sourcePanel.hidden = !showing
            viewport.hidden = showing
            resizer.hidden = showing
            sourceBtn.classList.toggle('is-active', showing)
            sourceBtn.textContent = showing ? '图表' : '源码'
          })

          // Ctrl/Cmd + wheel zooms SVG crisply like VSCode without hijacking normal page scrolling.
          viewport.addEventListener(
            'wheel',
            (e) => {
              if (!e.ctrlKey && !e.metaKey) return
              e.preventDefault()
              const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12
              applyZoom(zoom * factor)
            },
            { passive: false },
          )

          applyZoom(plan.initialZoom)
          attachCanvasPan(wrapper, viewport)
          attachWindowResizer(resizer, viewport, wrapper, plan.defaultHeight)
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
