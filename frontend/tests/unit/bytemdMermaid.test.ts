import { describe, expect, it } from 'vitest'
import {
  computeMermaidViewportPlan,
  detectMermaidKind,
  parseSvgIntrinsicSize,
} from '../../src/utils/bytemdMermaid'

describe('bytemdMermaid adaptive viewport planning', () => {
  it('auto-fits typical wide sequence diagrams cleanly with top/bottom margin clearance', () => {
    const plan = computeMermaidViewportPlan(1120, 620, 820, 900)
    expect(plan.wide).toBe(true)
    expect(plan.initialZoom).toBeCloseTo(772 / 1120, 1)
    expect(plan.defaultHeight).toBeGreaterThanOrEqual(480)
    expect(plan.defaultHeight).toBeLessThanOrEqual(760)
  })

  it('clamps ultra-wide chains to a legible floor while reserving generous vertical breathing room', () => {
    const plan = computeMermaidViewportPlan(2200, 110, 760, 900)
    expect(plan.wide).toBe(true)
    expect(plan.initialZoom).toBeGreaterThanOrEqual(0.42)
    expect(plan.defaultHeight).toBeGreaterThanOrEqual(180)
    expect(plan.defaultHeight).toBeLessThanOrEqual(260)
  })

  it('bounds tall vertical diagrams gently without exceeding viewport budget', () => {
    const plan = computeMermaidViewportPlan(251, 1603, 760, 900)
    expect(plan.wide).toBe(false)
    expect(plan.initialZoom).toBeGreaterThanOrEqual(0.55)
    expect(plan.defaultHeight).toBeLessThanOrEqual(760)
  })

  it('keeps small diagrams at crisp 1:1 scale with vertical padding for controls clearance', () => {
    const plan = computeMermaidViewportPlan(360, 180, 820, 900)
    expect(plan.wide).toBe(false)
    expect(plan.initialZoom).toBe(1)
    expect(plan.defaultHeight).toBe(278)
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
