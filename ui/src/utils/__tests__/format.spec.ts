import { describe, expect, it } from 'vitest'
import {
  estimateReadingMinutes,
  formatCount,
  initialOf,
  parseServerDate,
  qqAvatarUrl,
  safeHttpUrl,
  stripMarkdown,
} from '@/utils/format'

describe('format utilities', () => {
  it('parses backend UTC datetimes and formats large counts', () => {
    const date = parseServerDate('2026-12-23T10:00:00Z')
    expect(date?.toISOString()).toBe('2026-12-23T10:00:00.000Z')
    expect(formatCount(9999)).toBe('9999')
    expect(formatCount(12345)).toBe('1.2万')
    expect(formatCount(null)).toBe('0')
  })

  it('only accepts safe http(s) and upload URLs', () => {
    expect(safeHttpUrl('javascript:alert(1)')).toBeUndefined()
    expect(safeHttpUrl('data:text/html,<script>alert(1)</script>')).toBeUndefined()
    expect(safeHttpUrl('/uploads/a.png')).toBe('/uploads/a.png')
    expect(safeHttpUrl('/uploads/../secret.txt')).toBeUndefined()
    expect(safeHttpUrl('https://example.com/a?b=1')).toBe('https://example.com/a?b=1')
  })

  it('builds QQ avatar URLs only from numeric QQ numbers', () => {
    expect(qqAvatarUrl('123456')).toContain('nk=123456')
    expect(qqAvatarUrl('12345"><script>')).toBeUndefined()
    expect(qqAvatarUrl('')).toBeUndefined()
  })

  it('generates reading metadata from markdown', () => {
    const markdown = '# 标题\n\n```rust\nfn main() {}\n```\n\n这是正文。'
    expect(stripMarkdown(markdown)).toContain('标题')
    expect(stripMarkdown(markdown)).not.toContain('fn main')
    expect(estimateReadingMinutes('a'.repeat(800))).toBeGreaterThanOrEqual(2)
    expect(estimateReadingMinutes('')).toBe(1)
    expect(initialOf('hhzx')).toBe('H')
  })
})
