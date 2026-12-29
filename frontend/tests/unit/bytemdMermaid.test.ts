import { describe, expect, it } from 'vitest'
import { computeMermaidLayout, parseSvgIntrinsicSize } from '../../src/utils/bytemdMermaid'

describe('bytemdMermaid layout sizing', () => {
  it('switches wide horizontal flowcharts to readable scroll mode instead of crushing them', () => {
    // Mirrors a 6-node horizontal flowchart LR (1826x100) inside a ~760px article column.
    const metrics = computeMermaidLayout(1826, 100, 760, 900)
    expect(metrics.wide).toBe(true)
    expect(metrics.scrollWidth).toBeGreaterThan(1500)
    expect(metrics.scrollHeight).toBeGreaterThanOrEqual(90)
  })

  it('caps tall diagrams to viewport height and keeps them in fit mode on mobile', () => {
    const metrics = computeMermaidLayout(600, 1400, 340, 812)
    expect(metrics.wide).toBe(false)
  })

  it('keeps compact diagrams centered in fit mode without unnecessary scrollbars', () => {
    const metrics = computeMermaidLayout(640, 320, 760, 900)
    expect(metrics.wide).toBe(false)
    expect(metrics.scrollWidth).toBe(640)
    expect(metrics.scrollHeight).toBe(320)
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
