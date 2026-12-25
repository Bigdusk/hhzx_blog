export interface SeoInput {
  title: string
  description?: string | null
  keywords?: string | null
  image?: string | null
  url?: string | null
  type?: 'website' | 'article'
  siteName?: string
  publishedTime?: string | null
  modifiedTime?: string | null
  authorName?: string | null
  jsonLd?: Record<string, unknown> | null
  noindex?: boolean
}

function absoluteUrl(value: string): string {
  try {
    return new URL(value, window.location.origin).toString()
  } catch {
    return value
  }
}

function upsertMeta(selector: string, attributes: Record<string, string>, content?: string | null) {
  let element = document.head.querySelector<HTMLMetaElement>(selector)
  if (!content) {
    element?.remove()
    return
  }
  if (!element) {
    element = document.createElement('meta')
    Object.entries(attributes).forEach(([key, value]) => element!.setAttribute(key, value))
    document.head.appendChild(element)
  }
  element.setAttribute('content', content)
}

function upsertLink(rel: string, href?: string | null) {
  let element = document.head.querySelector<HTMLLinkElement>(`link[rel="${rel}"]`)
  if (!href) {
    element?.remove()
    return
  }
  if (!element) {
    element = document.createElement('link')
    element.rel = rel
    document.head.appendChild(element)
  }
  element.href = href
}

/** Client-side meta tags for browsers + social previews (crawlers get SSR HTML via prerender routes). */
export function applySeo(input: SeoInput) {
  const fullTitle = input.siteName && !input.title.includes(input.siteName) ? `${input.title} - ${input.siteName}` : input.title
  document.title = fullTitle
  const description = input.description?.trim() || ''
  const url = input.url ? absoluteUrl(input.url) : window.location.href
  const image = input.image ? absoluteUrl(input.image) : ''

  upsertMeta('meta[name="description"]', { name: 'description' }, description)
  upsertMeta(
    'meta[name="robots"]',
    { name: 'robots' },
    input.noindex ? 'noindex, nofollow' : 'index,follow,max-image-preview:large,max-snippet:-1,max-video-preview:-1',
  )
  upsertMeta('meta[name="keywords"]', { name: 'keywords' }, input.keywords || '')
  upsertMeta('meta[property="og:title"]', { property: 'og:title' }, fullTitle)
  upsertMeta('meta[property="og:description"]', { property: 'og:description' }, description)
  upsertMeta('meta[property="og:type"]', { property: 'og:type' }, input.type || 'website')
  upsertMeta('meta[property="og:url"]', { property: 'og:url' }, url)
  upsertMeta('meta[property="og:image"]', { property: 'og:image' }, image)
  upsertMeta('meta[property="og:site_name"]', { property: 'og:site_name' }, input.siteName || '')
  upsertMeta('meta[name="twitter:card"]', { name: 'twitter:card' }, image ? 'summary_large_image' : 'summary')
  upsertMeta('meta[name="twitter:title"]', { name: 'twitter:title' }, fullTitle)
  upsertMeta('meta[name="twitter:description"]', { name: 'twitter:description' }, description)
  upsertMeta('meta[name="twitter:image"]', { name: 'twitter:image' }, image)
  upsertMeta('meta[property="article:published_time"]', { property: 'article:published_time' }, input.publishedTime || '')
  upsertMeta('meta[property="article:modified_time"]', { property: 'article:modified_time' }, input.modifiedTime || '')
  upsertLink('canonical', url)

  const existing = document.head.querySelector<HTMLScriptElement>('script#page-jsonld')
  if (input.jsonLd) {
    const script = existing || document.createElement('script')
    script.id = 'page-jsonld'
    script.type = 'application/ld+json'
    script.textContent = JSON.stringify(input.jsonLd)
    if (!existing) document.head.appendChild(script)
  } else {
    existing?.remove()
  }
}

/** Mark client-rendered error/private pages so crawlers never index a soft-404 shell. */
export function setNoIndex() {
  upsertMeta('meta[name="robots"]', { name: 'robots' }, 'noindex, nofollow')
}
