import { describe, expect, it } from 'vitest'
import {
  DEFAULT_THEME_COLOR,
  THEME_COLOR_PRESETS,
  buildThemePalette,
  contrastText,
  hexToRgb,
  mixHex,
  normalizeHex,
} from '../themeColor'

function luminance(hex: string): number {
  const [r, g, b] = hexToRgb(hex)!.map((part) => {
    const normalized = part / 255
    return normalized <= 0.03928 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x)
  return (hi + 0.05) / (lo + 0.05)
}

describe('theme color utilities', () => {
  it('normalizes short/long hex colors and rejects invalid CSS values', () => {
    expect(normalizeHex('#ABC')).toBe('#aabbcc')
    expect(normalizeHex('  D6A01C ')).toBe('#d6a01c')
    expect(normalizeHex('#3D7FB8')).toBe('#3d7fb8')
    expect(normalizeHex('red')).toBeNull()
    expect(normalizeHex('#12345')).toBeNull()
    expect(normalizeHex('#12345g')).toBeNull()
    expect(normalizeHex('')).toBeNull()
    expect(normalizeHex(null)).toBeNull()
  })

  it('ships unique, valid presets including the default amber', () => {
    expect(THEME_COLOR_PRESETS.length).toBeGreaterThanOrEqual(6)
    const values = THEME_COLOR_PRESETS.map((preset) => preset.value)
    expect(new Set(values).size).toBe(values.length)
    expect(values).toContain(DEFAULT_THEME_COLOR)
    expect(DEFAULT_THEME_COLOR).toBe('#d6a01c')
    expect(THEME_COLOR_PRESETS[0]).toEqual({ name: '琥珀黄', value: '#d6a01c' })
    values.forEach((value) => expect(normalizeHex(value)).toBe(value))
  })

  it('mixes colors deterministically', () => {
    expect(mixHex('#000000', '#ffffff', 0)).toBe('#000000')
    expect(mixHex('#000000', '#ffffff', 1)).toBe('#ffffff')
    expect(mixHex('#000000', '#ffffff', 0.5)).toBe('#808080')
  })

  it('builds separate light and dark accent palettes with CSS-safe values', () => {
    const light = buildThemePalette('#d6a01c', 'light')
    expect(light.accent).toBe('#d6a01c')
    expect(light.accentContrast).toBe('#1c231e')
    expect(light.accentRgb).toBe('214, 160, 28')
    expect(light.shadow).toContain('214, 160, 28')
    const dark = buildThemePalette('#d6a01c', 'dark')
    expect(dark.accent).not.toBe(light.accent)
    expect(dark.accentSoft).not.toBe(light.accentSoft)
    for (const value of [dark.accent, dark.accentStrong, dark.accentSoft, dark.accentBright, dark.hover, dark.pressed]) {
      expect(normalizeHex(value)).toBe(value)
    }
  })

  it('falls back to amber for unknown values and keeps CTA text readable', () => {
    expect(buildThemePalette('not-a-color', 'light').accent).toBe(DEFAULT_THEME_COLOR)
    expect(contrastText('#d6a01c')).toBe('#1c231e')
    expect(contrastText('#3678b5')).toBe('#fffdf8')
    for (const preset of THEME_COLOR_PRESETS) {
      const palette = buildThemePalette(preset.value, 'light')
      expect(contrast(palette.accent, palette.accentContrast), preset.name).toBeGreaterThanOrEqual(4.5)
      expect(contrast(palette.accent, palette.accentContrast)).toBeGreaterThanOrEqual(
        contrast(palette.accent, palette.accentContrast === '#1c231e' ? '#fffdf8' : '#1c231e'),
      )
    }
  })
})
