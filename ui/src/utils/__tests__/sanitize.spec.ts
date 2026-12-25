import { describe, expect, it } from 'vitest'
import { sanitizeEmailHtml, sanitizeRenderedHtml } from '@/utils/sanitize'

describe('sanitizeRenderedHtml', () => {
  it('removes scripts, inline event handlers and javascript links', () => {
    const dirty = [
      '<h2>安全标题</h2>',
      '<script>alert(1)</script>',
      '<img src="x" onerror="alert(2)">',
      '<a href="javascript:alert(3)">bad link</a>',
      '<iframe src="https://evil.example"></iframe>',
    ].join('')
    const clean = sanitizeRenderedHtml(dirty)
    expect(clean).toContain('<h2>安全标题</h2>')
    expect(clean).not.toMatch(/<script/i)
    expect(clean).not.toMatch(/onerror/i)
    expect(clean).not.toMatch(/javascript:/i)
    expect(clean).not.toMatch(/<iframe/i)
  })

  it('keeps regular links, images and code blocks', () => {
    const html = '<p><a href="https://example.com">link</a></p><pre><code>const a = 1 &lt; 2</code></pre><img src="/uploads/a.png" alt="a">'
    const clean = sanitizeRenderedHtml(html)
    expect(clean).toContain('https://example.com')
    expect(clean).toContain('<code>')
    expect(clean).toContain('/uploads/a.png')
  })
})

describe('sanitizeEmailHtml', () => {
  it('keeps basic email markup but strips scripts, frames, forms, styles, images and event handlers', () => {
    const dirty = [
      '<p style="color:red">Hello <b>mail</b></p>',
      '<script>alert(1)</script>',
      '<iframe src="https://evil.example"></iframe>',
      '<form action="https://evil.example"><input name="x"><button>go</button></form>',
      '<img src="https://tracker.example/pixel.png" onerror="alert(2)">',
      '<a href="javascript:alert(3)">bad</a>',
      '<a href="https://example.com/page">good</a>',
      '<style>body{background:url(https://evil.example)}</style>',
      '<svg onload="alert(4)"></svg>',
    ].join('')
    const clean = sanitizeEmailHtml(dirty)
    expect(clean).toContain('<p>Hello <b>mail</b></p>')
    expect(clean).toContain('<a href="https://example.com/page">good</a>')
    expect(clean).not.toMatch(/<script|<iframe|<form|<style|<svg|<input|<button|<img/i)
    expect(clean).not.toMatch(/onerror|javascript:|style=/i)
    expect(clean).not.toContain('tracker.example')
  })
})
