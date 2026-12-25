export interface ThemeColorPreset {
  name: string
  value: string
}

export const DEFAULT_THEME_COLOR = '#d6a01c'

export const THEME_COLOR_PRESETS: ThemeColorPreset[] = [
  { name: '琥珀黄', value: '#d6a01c' },
  { name: '松石', value: '#267c75' },
  { name: '海蓝', value: '#3678b5' },
  { name: '樱粉', value: '#b95372' },
  { name: '鸢尾', value: '#7357c2' },
  { name: '珊瑚', value: '#b9512f' },
  { name: '苔绿', value: '#4f7f34' },
  { name: '石墨', value: '#5f6b78' },
]

export interface ThemePalette {
  accent: string
  accentStrong: string
  accentSoft: string
  accentBright: string
  accentContrast: string
  accentRgb: string
  shadow: string
  hover: string
  pressed: string
}

/** Normalize `#rgb`, `#rrggbb` (with or without `#`) to canonical lowercase `#rrggbb`. */
export function normalizeHex(input: string | null | undefined): string | null {
  if (!input) return null
  const trimmed = input.trim().replace(/^#/, '')
  if (!/^([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(trimmed)) return null
  const full = trimmed.length === 3 ? trimmed.split('').map((part) => part + part).join('') : trimmed
  return `#${full.toLowerCase()}`
}

export function hexToRgb(hex: string): [number, number, number] | null {
  const normalized = normalizeHex(hex)
  if (!normalized) return null
  return [0, 2, 4].map((offset) => parseInt(normalized.slice(1 + offset, 3 + offset), 16)) as [number, number, number]
}

function channel(value: number): string {
  return Math.round(Math.max(0, Math.min(255, value)))
    .toString(16)
    .padStart(2, '0')
}

/** Mix `weight` of `mixWith` into `base`; 0 keeps base, 1 returns mixWith. */
export function mixHex(base: string, mixWith: string, weight: number): string {
  const a = hexToRgb(base) || hexToRgb(DEFAULT_THEME_COLOR)!
  const b = hexToRgb(mixWith) || [0, 0, 0]
  const ratio = Math.max(0, Math.min(1, weight))
  const channels = a.map((part, index) => channel(part * (1 - ratio) + b[index] * ratio))
  return `#${channels.join('')}`
}

export function relativeLuminance(rgb: [number, number, number]): number {
  const linear = rgb.map((part) => {
    const normalized = part / 255
    return normalized <= 0.03928 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
}

/** Pick dark or light foreground for text/icons placed on top of the accent color. */
export function contrastText(hex: string): string {
  const rgb = hexToRgb(hex) || hexToRgb(DEFAULT_THEME_COLOR)!
  const darkInk = '#1c231e'
  const lightInk = '#fffdf8'
  const luminance = relativeLuminance(rgb)
  const againstLight = (relativeLuminance(hexToRgb(lightInk)!) + 0.05) / (luminance + 0.05)
  const againstDark = (luminance + 0.05) / (relativeLuminance(hexToRgb(darkInk)!) + 0.05)
  return againstDark >= againstLight ? darkInk : lightInk
}

export function buildThemePalette(hex: string | null | undefined, mode: 'light' | 'dark'): ThemePalette {
  const base = normalizeHex(hex) || DEFAULT_THEME_COLOR
  const dark = mode === 'dark'
  const accent = dark ? mixHex(base, '#ffffff', 0.14) : base
  const accentStrong = dark ? mixHex(base, '#ffffff', 0.38) : mixHex(base, '#000000', 0.24)
  const accentSoft = dark ? mixHex(base, '#1a1e18', 0.78) : mixHex(base, '#ffffff', 0.84)
  const accentBright = dark ? mixHex(base, '#ffffff', 0.32) : mixHex(base, '#ffffff', 0.45)
  const rgb = hexToRgb(accent)!
  return {
    accent,
    accentStrong,
    accentSoft,
    accentBright,
    accentContrast: contrastText(accent),
    accentRgb: rgb.join(', '),
    shadow: dark ? `0 16px 38px rgba(${rgb.join(', ')}, 0.16)` : `0 16px 36px rgba(${rgb.join(', ')}, 0.22)`,
    hover: dark ? mixHex(accent, '#ffffff', 0.14) : mixHex(accent, '#ffffff', 0.12),
    pressed: dark ? mixHex(accent, '#000000', 0.1) : mixHex(accent, '#000000', 0.14),
  }
}
