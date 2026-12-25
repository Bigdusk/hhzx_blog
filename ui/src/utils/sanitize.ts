import DOMPurify from 'dompurify'

/** Sanitize rendered Markdown HTML before it reaches the page. */
export function sanitizeRenderedHtml(html: string): string {
  return DOMPurify.sanitize(html, {
    USE_PROFILES: { html: true, svg: true, mathMl: true },
    ADD_ATTR: ['target', 'rel'],
    FORBID_TAGS: ['style', 'form', 'input', 'button', 'textarea', 'select'],
    FORBID_ATTR: ['style'],
  })
}

/**
 * Untrusted inbound email HTML: keep basic formatting and links, but strip active content,
 * embedded frames/forms and inline styles. The resulting fragment is safe for `v-html`.
 */
export function sanitizeEmailHtml(html: string): string {
  return DOMPurify.sanitize(html, {
    USE_PROFILES: { html: true },
    FORBID_TAGS: [
      'script',
      'style',
      'iframe',
      'frame',
      'frameset',
      'object',
      'embed',
      'form',
      'input',
      'button',
      'textarea',
      'select',
      'option',
      'meta',
      'link',
      'base',
      'svg',
      'math',
      'video',
      'audio',
      'source',
      'track',
      'canvas',
      'img',
    ],
    FORBID_ATTR: ['style', 'srcset', 'background', 'poster', 'formaction'],
    ALLOW_DATA_ATTR: false,
  })
}
