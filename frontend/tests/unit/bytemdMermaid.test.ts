import { describe, expect, it } from 'vitest'
import {
  computeMermaidViewportPlan,
  detectMermaidKind,
  parseSvgIntrinsicSize,
} from '../../src/utils/bytemdMermaid'

describe('bytemdMermaid VSCode-style viewport planning', () => {
  it('keeps wide horizontal flowcharts at crisp 100% scale in a comfortable resizable window', () => {
    const plan = computeMermaidViewportPlan(1826, 100, 760, 900)
    expect(plan.wide).toBe(true)
    expect(plan.initialZoom).toBe(1)
    expect(plan.defaultHeight).toBeGreaterThanOrEqual(180)
    expect(plan.defaultHeight).toBeLessThanOrEqual(480)
  })

  it('bounds tall vertical diagrams to a readable initial zoom and bounded default window height', () => {
    const plan = computeMermaidViewportPlan(251, 1603, 760, 900)
    expect(plan.wide).toBe(false)
    expect(plan.initialZoom).toBeGreaterThanOrEqual(0.72)
    expect(plan.defaultHeight).toBeLessThanOrEqual(480)
  })

  it('detects common Mermaid diagram types from source headers', () => {
    expect(detectMermaidKind('%% comment\nflowchart LR\nA --> B')).toBe('Flowchart')
    expect(detectMermaidKind('sequenceDiagram\nA->>B: hi')).toBe('Sequence')
    expect(detectMermaidKind('stateDiagram-v2\n[*] --> A')).toBe('State')
    expect(detectMermaidKind('erDiagram\nUSER ||--o{ POST : writes')).toBe('ER Diagram')
    expect(detectMermaidKind('unknownDiagram')).toBe('Mermaid')
  })

  it('parses intrinsic dimensions from SVG viewBox with attribute fallback', () => {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    svg.setAttribute('viewBox', '0 0 1200 180')
    expect(parseSvgIntrinsicSize(svg)).toEqual([1200, 180])

    const svgNoVb = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    svgNoVb.setAttribute('width', '500')
    svgNoVb.setAttribute('height', '240')
    expect(parseSvgIntrinsicSize(svgNoVb)).toEqual([500, 240])
  })
})
