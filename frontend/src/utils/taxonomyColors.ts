/** Shared hex color palette & helpers for category and tag ColorPickers. */
export const DEFAULT_CATEGORY_COLOR = '#d94f9a'
export const DEFAULT_TAG_COLOR = '#a36b94'

export const TAXONOMY_SWATCHES = [
  '#d94f9a',
  '#e06377',
  '#c98135',
  '#d4a024',
  '#4b8f81',
  '#2f9e8f',
  '#3975b8',
  '#5b6ee1',
  '#7b61a8',
  '#a36b94',
  '#64748b',
  '#c45858',
] as const

export const TAXONOMY_COLOR_PRESETS = [
  {
    label: '推荐配色',
    colors: [...TAXONOMY_SWATCHES],
  },
]

const HEX6_RE = /^#[0-9a-f]{6}$/i
const HEX3_RE = /^#[0-9a-f]{3}$/i

export type ColorPickerInput = string | { toHexString?: () => string } | null | undefined

export function resolveHexColor(value: ColorPickerInput, fallback: string): string {
  const raw = typeof value === 'string' ? value : value?.toHexString?.()
  const trimmed = (raw || '').trim()
  if (HEX6_RE.test(trimmed)) return trimmed.toLowerCase()
  if (HEX3_RE.test(trimmed)) {
    const [, r, g, b] = trimmed
    return `#${r}${r}${g}${g}${b}${b}`.toLowerCase()
  }
  return fallback
}
