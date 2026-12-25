/** Shared palette and native diagram sizing for article and chat rendering. */
const SHARED_MERMAID_BASE = {
  securityLevel: 'strict',
  theme: 'base',
  fontFamily:
    '-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", "PingFang SC", "Microsoft YaHei", sans-serif',
  // Keep intrinsic dimensions for detail zoom; the reading view fits the SVG with CSS.
  fontSize: 16,
  flowchart: { useMaxWidth: false, wrappingWidth: 220 },
  sequence: { useMaxWidth: false, wrap: true },
} as const

export const MERMAID_CONFIG = {
  ...SHARED_MERMAID_BASE,
  themeVariables: {
    background: '#fffdfa',
    primaryColor: '#fffdfa',
    primaryBorderColor: '#d8cfe0',
    primaryTextColor: '#4a3550',
    secondaryColor: '#fdf1f7',
    tertiaryColor: '#f4f1fa',
    mainBkg: '#fffdfa',
    nodeBorder: '#c9b8d2',
    nodeTextColor: '#4a3550',
    textColor: '#4a3550',
    titleColor: '#4a3550',
    lineColor: '#9b8fa6',
    clusterBkg: '#faf4f7',
    clusterBorder: '#e2cfe0',
    edgeLabelBackground: '#fffdfa',
    labelBackgroundColor: '#fffdfa',
    labelTextColor: '#4a3550',
    actorBkg: '#fffdfa',
    actorBorder: '#c9b8d2',
    actorTextColor: '#4a3550',
    actorLineColor: '#9b8fa6',
    signalColor: '#9b8fa6',
    signalTextColor: '#4a3550',
    noteBkgColor: '#fdf1f7',
    noteBorderColor: '#e2cfe0',
    noteTextColor: '#4a3550',
    pie1: '#d94f9a',
    pie2: '#9b8fa6',
    pie3: '#8fb6d9',
    pie4: '#e6dcf2',
  },
} as const

export const MERMAID_DARK_CONFIG = {
  ...SHARED_MERMAID_BASE,
  themeVariables: {
    darkMode: true,
    background: '#162033',
    primaryColor: '#1e2b42',
    primaryBorderColor: '#566b8d',
    primaryTextColor: '#e2e8f0',
    secondaryColor: '#25334d',
    tertiaryColor: '#1a253a',
    mainBkg: '#1e2b42',
    nodeBorder: '#566b8d',
    nodeTextColor: '#e2e8f0',
    textColor: '#e2e8f0',
    titleColor: '#f1f5f9',
    lineColor: '#8ea3c2',
    clusterBkg: '#1a263b',
    clusterBorder: '#425677',
    edgeLabelBackground: '#162033',
    labelBackgroundColor: '#162033',
    labelTextColor: '#e2e8f0',
    actorBkg: '#1e2b42',
    actorBorder: '#566b8d',
    actorTextColor: '#e2e8f0',
    actorLineColor: '#8ea3c2',
    signalColor: '#8ea3c2',
    signalTextColor: '#e2e8f0',
    noteBkgColor: '#26344e',
    noteBorderColor: '#52688a',
    noteTextColor: '#e2e8f0',
    pie1: '#ec72b1',
    pie2: '#8ea3c2',
    pie3: '#6fb3e0',
    pie4: '#a78bfa',
  },
} as const

export function getMermaidConfig(isDark: boolean) {
  return isDark ? MERMAID_DARK_CONFIG : MERMAID_CONFIG
}
