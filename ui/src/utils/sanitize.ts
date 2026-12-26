import DOMPurify from 'dompurify'
import { isSafeLinkHref } from '@/utils/mail'

/** Sanitize rendered Markdown HTML before it reaches the page. */
export function sanitizeRenderedHtml(html: string): string {
  return DOMPurify.sanitize(html, {
    USE_PROFILES: { html: true, svg: true, mathMl: true },
    ADD_ATTR: ['target', 'rel'],
    FORBID_TAGS: ['style', 'form', 'input', 'button', 'textarea', 'select'],
    FORBID_ATTR: ['style'],
  })
}

const EMAIL_FORBID_TAGS = [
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
  'template',
  'noscript',
  'portal',
  'dialog',
]

const EMAIL_FORBID_ATTR = [
  'src',
  'srcset',
  'background',
  'poster',
  'formaction',
  'action',
  'srcdoc',
  'ping',
  'xlink:href',
  'dynsrc',
  'lowsrc',
]

/** 危险片段：出现任意一个就丢弃整条声明（宁可少保留样式，也不放行可执行 CSS）。 */
const DANGEROUS_CSS_RE = /(url\s*\(|expression|@import|var\s*\(|javascript|vbscript|behavior|-moz-binding|\\|[\u0000-\u001f\u007f]|\/\*|\*\/|<\s*\/?\s*style)/i
const RAW_STYLE_FORBIDDEN_RE = /[\\\u0000-\u001f\u007f]|\/\*|\*\//

const SIMPLE_STYLE_PROPERTIES = new Set([
  'color',
  'background-color',
  'font-family',
  'font-size',
  'font-weight',
  'font-style',
  'text-decoration',
  'text-decoration-line',
  'text-align',
  'line-height',
  'letter-spacing',
  'white-space',
  'margin',
  'padding',
  'border-radius',
])

const COLOR_RE =
  /^(#[0-9a-f]{3,8}|rgba?\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*(?:,\s*(?:0|1|0?\.\d+)\s*)?\)|hsla?\(\s*\d{1,3}(?:\.\d+)?(?:deg)?\s*,\s*\d{1,3}%\s*,\s*\d{1,3}%\s*(?:,\s*(?:0|1|0?\.\d+)\s*)?\)|[a-z]{3,20})$/i
const LENGTH_TOKEN_RE =
  /^(?:0|auto|none|normal|inherit|initial|unset|[-+]?(?:\d+\.?\d*|\.\d+)(?:px|pt|pc|em|rem|ex|ch|%|cm|mm|in|vw|vh|vmin|vmax)?)$/i
const LENGTH_KEYWORDS = new Set([
  'auto',
  'none',
  'normal',
  'inherit',
  'initial',
  'unset',
  'thin',
  'medium',
  'thick',
  'solid',
  'dashed',
  'dotted',
  'double',
  'groove',
  'ridge',
  'inset',
  'outset',
  'hidden',
  'transparent',
  'currentcolor',
  'small',
  'smaller',
  'large',
  'larger',
  'x-small',
  'x-large',
  'xx-small',
  'xx-large',
])
const ALIGN_KEYWORDS = new Set(['left', 'right', 'center', 'justify', 'start', 'end'])
const WHITE_SPACE_KEYWORDS = new Set(['normal', 'nowrap', 'pre', 'pre-wrap', 'pre-line', 'break-spaces'])
const FONT_WEIGHT_RE = /^(?:normal|bold|bolder|lighter|[1-9]00)$/i
const FONT_STYLE_RE = /^(?:normal|italic|oblique)$/i
const FONT_FAMILY_RE = /^[\w\s,'"\-\u00a0-\uffff]+$/
const TEXT_DECORATION_KEYWORDS = new Set([
  'none',
  'underline',
  'overline',
  'line-through',
  'blink',
  'solid',
  'double',
  'dotted',
  'dashed',
  'wavy',
  'currentcolor',
  'transparent',
])

function isAllowedStyleProperty(prop: string): boolean {
  if (SIMPLE_STYLE_PROPERTIES.has(prop)) return true
  if (/^(margin|padding)(?:-(?:top|right|bottom|left))?$/.test(prop)) return true
  // border / border-top / border-color / border-top-width ...（不包含 border-image 等）
  return /^border(?:-(?:top|right|bottom|left))?(?:-(?:width|style|color))?$/.test(prop)
}

function isBalancedQuotes(value: string): boolean {
  const doubleQuotes = (value.match(/"/g) || []).length
  const singleQuotes = (value.match(/'/g) || []).length
  return doubleQuotes % 2 === 0 && singleQuotes % 2 === 0
}

function isSafeFontFamily(value: string): boolean {
  const trimmed = value.trim()
  return trimmed.length > 0 && trimmed.length <= 160 && FONT_FAMILY_RE.test(trimmed) && isBalancedQuotes(trimmed)
}

function isLengthOrColorToken(token: string): boolean {
  if (COLOR_RE.test(token)) return true
  if (LENGTH_TOKEN_RE.test(token)) return true
  return LENGTH_KEYWORDS.has(token.toLowerCase())
}

function isValidStyleValue(prop: string, value: string): boolean {
  if (!value || value.length > 200) return false
  if (prop === 'font-family') return isSafeFontFamily(value)
  if (prop === 'font-weight') return FONT_WEIGHT_RE.test(value)
  if (prop === 'font-style') return FONT_STYLE_RE.test(value)
  if (prop === 'text-align') return ALIGN_KEYWORDS.has(value.toLowerCase())
  if (prop === 'white-space') return WHITE_SPACE_KEYWORDS.has(value.toLowerCase())
  if (prop === 'text-decoration' || prop === 'text-decoration-line') {
    const tokens = value.split(/\s+/)
    return tokens.length <= 5 && tokens.every((token) => TEXT_DECORATION_KEYWORDS.has(token.toLowerCase()) || COLOR_RE.test(token))
  }
  if (/(?:^|-)color$/.test(prop)) return COLOR_RE.test(value)
  // 长度 / 边框简写：允许 1–4 个空白分隔的安全 token（例如 1px solid #ddd）。
  const normalized = value
    .replace(/\(\s+/g, '(')
    .replace(/\s+\)/g, ')')
    .replace(/,\s+/g, ',')
  const tokens = normalized.split(/\s+/)
  if (tokens.length === 0 || tokens.length > 4) return false
  if (prop === 'font-size' && tokens.length !== 1) return false
  return tokens.every((token) => isLengthOrColorToken(token))
}

/**
 * 过滤内联 style：只保留安全排版属性子集（颜色、字体、字号、对齐、间距、边框等），
 * 拒绝 url()/expression()/@import/var()/javascript/反斜杠/控制字符等危险值。
 */
export function filterInlineStyle(raw: string | null | undefined): string {
  if (!raw || RAW_STYLE_FORBIDDEN_RE.test(raw)) return ''
  const safe: string[] = []
  for (const part of raw.split(';')) {
    const declaration = part.trim()
    if (!declaration) continue
    const colon = declaration.indexOf(':')
    if (colon <= 0) continue
    const prop = declaration.slice(0, colon).trim().toLowerCase()
    const value = declaration.slice(colon + 1).replace(/\s+/g, ' ').trim()
    if (!isAllowedStyleProperty(prop) || !value) continue
    if (DANGEROUS_CSS_RE.test(value) || value.includes('!')) continue
    if (!isValidStyleValue(prop, value)) continue
    safe.push(`${prop}: ${value}`)
  }
  return safe.join('; ')
}

function sanitizeRenderedEmailTree(container: HTMLElement): void {
  for (const element of Array.from(container.querySelectorAll('*'))) {
    if (element.hasAttribute('style')) {
      const safeStyle = filterInlineStyle(element.getAttribute('style'))
      if (safeStyle) element.setAttribute('style', safeStyle)
      else element.removeAttribute('style')
    }

    const tag = element.tagName.toLowerCase()
    if (tag === 'font') {
      const color = (element.getAttribute('color') || '').trim()
      if (color && COLOR_RE.test(color) && !DANGEROUS_CSS_RE.test(color)) element.setAttribute('color', color)
      else element.removeAttribute('color')
      const face = (element.getAttribute('face') || '').trim()
      if (face && isSafeFontFamily(face)) element.setAttribute('face', face)
      else element.removeAttribute('face')
      const size = (element.getAttribute('size') || '').trim()
      if (size && !/^[1-7]$/.test(size)) element.removeAttribute('size')
    }

    if (tag === 'a') {
      const href = element.getAttribute('href')
      if (href && isSafeLinkHref(href)) {
        element.setAttribute('target', '_blank')
        element.setAttribute('rel', 'noopener noreferrer nofollow')
      } else {
        element.removeAttribute('href')
        element.removeAttribute('target')
        element.removeAttribute('rel')
      }
    }

    // 纵深防御：再移除一遍事件处理器与可加载外部资源的属性。
    for (const attribute of Array.from(element.attributes)) {
      const name = attribute.name.toLowerCase()
      if (name.startsWith('on') || EMAIL_FORBID_ATTR.includes(name)) element.removeAttribute(attribute.name)
    }
  }
}

/**
 * 不可信邮件 HTML（外部 SMTP 来信完全不可信，已发送/收件富文本也再过一遍）：
 * - 保留安全排版标签（p/h1-h3/b/i/u/ol/ul/blockquote/pre/code/font/span 等）与白名单内联样式；
 * - 禁止 img/script/style/iframe/form/object/embed/svg/math/video/audio 等主动或远程加载内容；
 * - 每次调用使用独立的临时 DOM 做逐元素过滤，不注册全局 DOMPurify hook，不会影响其它清洗调用。
 */
export function sanitizeEmailHtml(html: string): string {
  if (!html) return ''
  const fragment = DOMPurify.sanitize(html, {
    USE_PROFILES: { html: true },
    FORBID_TAGS: EMAIL_FORBID_TAGS,
    FORBID_ATTR: EMAIL_FORBID_ATTR,
    // style 先由 DOMPurify 放行到临时 DOM，再逐条按白名单过滤；其余属性用于兼容旧式 <font>。
    ADD_ATTR: ['style', 'color', 'face', 'size', 'target'],
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
    RETURN_DOM_FRAGMENT: true,
  })
  if (!fragment) return ''
  const container = document.createElement('div')
  container.appendChild(fragment)
  sanitizeRenderedEmailTree(container)
  return container.innerHTML
}
