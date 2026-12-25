/** Derive a responsive srcset for locally uploaded image URLs and CDN URLs with the same /uploads/ path. */
export function srcsetFor(url: string | null | undefined): string | undefined {
  if (!url || !url.includes('/uploads/')) return undefined
  const match = url.match(/^(.*)(\.[a-zA-Z0-9]+)([?#].*)?$/)
  if (!match) return undefined
  const base = match[1]
  if (base.endsWith('-thumb') || base.endsWith('-medium')) return undefined
  const medium = `${base}-medium${match[2]}${match[3] || ''}`
  return `${medium} 960w, ${url} 2560w`
}
