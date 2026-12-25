function pad(value: number): string {
  return String(value).padStart(2, '0')
}

export function parseServerDate(value?: string | null): Date | null {
  if (!value) return null
  let normalized = value.trim()
  if (!/[zZ]$|[+-]\d{2}:?\d{2}$/.test(normalized)) {
    normalized = `${normalized.replace(' ', 'T')}Z`
  }
  const parsed = new Date(normalized)
  return Number.isNaN(parsed.getTime()) ? null : parsed
}

export function formatDate(value?: string | null): string {
  const date = parseServerDate(value)
  if (!date) return value || '—'
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

export function formatDateTime(value?: string | null): string {
  const date = parseServerDate(value)
  if (!date) return value || '—'
  return `${formatDate(value)} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}

export function toLocalDateTimeInput(value?: string | null): string {
  const date = parseServerDate(value)
  if (!date) return ''
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`
}

export function localInputToIso(value?: string | null): string | null {
  if (!value) return null
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? null : date.toISOString()
}

export function formatCount(value?: number | null): string {
  const count = value ?? 0
  if (count >= 10000) return `${(count / 10000).toFixed(1)}万`
  return String(count)
}

export function safeHttpUrl(value?: string | null): string | undefined {
  if (!value) return undefined
  const trimmed = value.trim()
  if (trimmed.startsWith('/uploads/') && !trimmed.includes('..') && !trimmed.includes('\\')) return trimmed
  try {
    const parsed = new URL(trimmed)
    if (parsed.protocol === 'http:' || parsed.protocol === 'https:') return parsed.toString()
  } catch {
    return undefined
  }
  return undefined
}

export function qqAvatarUrl(qq?: string | null): string | undefined {
  if (!qq || !/^\d{5,15}$/.test(qq)) return undefined
  return `https://q1.qlogo.cn/g?b=qq&nk=${qq}&s=100`
}

export function initialOf(name?: string | null): string {
  const trimmed = (name || '').trim()
  return trimmed ? trimmed.slice(0, 1).toUpperCase() : 'H'
}

export function stripMarkdown(markdown: string): string {
  return markdown
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#>*_`~\-![\]()]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
}

export function estimateReadingMinutes(markdown: string): number {
  return Math.max(1, Math.floor(stripMarkdown(markdown).length / 350))
}
