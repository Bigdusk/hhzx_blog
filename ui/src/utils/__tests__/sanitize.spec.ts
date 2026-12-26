import { describe, expect, it } from 'vitest'
import { filterInlineStyle, sanitizeEmailHtml, sanitizeRenderedHtml } from '@/utils/sanitize'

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
  it('keeps rich-text markup and safe inline formatting styles', () => {
    const html = [
      '<h1 style="font-size: 24px; color: #5a4694; text-align: center">标题</h1>',
      '<p style="color: red; text-align: center; font-weight: 700; background-color: #fff1ca">Hello <b>bold</b> <i>italic</i> <u>underline</u> <s>strike</s></p>',
      '<p><span style="font-family: &quot;Microsoft YaHei&quot;, sans-serif; font-size: 18px; line-height: 1.6; letter-spacing: 1px; text-decoration: underline">styled span</span></p>',
      '<blockquote>引用内容</blockquote>',
      '<pre><code>const a = 1 &lt; 2</code></pre>',
      '<ol><li>第一项</li><li>第二项</li></ol>',
      '<ul><li>无序项</li></ul>',
      '<hr>',
      '<p><font color="#b84d3d" face="Arial" size="5">legacy font</font></p>',
      '<p style="margin: 4px 0 8px; padding: 10px 12px; border: 1px solid #ddd6c6; border-left: 3px solid #d6a01c; border-radius: 8px; white-space: pre-wrap">box</p>',
    ].join('')
    const clean = sanitizeEmailHtml(html)
    expect(clean).toContain('<h1 style="font-size: 24px; color: #5a4694; text-align: center">标题</h1>')
    expect(clean).toContain('color: red')
    expect(clean).toContain('text-align: center')
    expect(clean).toContain('font-weight: 700')
    expect(clean).toContain('background-color: #fff1ca')
    expect(clean).toContain('<b>bold</b>')
    expect(clean).toContain('<i>italic</i>')
    expect(clean).toContain('<u>underline</u>')
    expect(clean).toContain('<s>strike</s>')
    expect(clean).toContain('font-family: &quot;Microsoft YaHei&quot;, sans-serif')
    expect(clean).toContain('font-size: 18px')
    expect(clean).toContain('line-height: 1.6')
    expect(clean).toContain('letter-spacing: 1px')
    expect(clean).toContain('text-decoration: underline')
    expect(clean).toContain('<blockquote>引用内容</blockquote>')
    expect(clean).toContain('<pre><code>const a = 1 &lt; 2</code></pre>')
    expect(clean).toContain('<ol><li>第一项</li><li>第二项</li></ol>')
    expect(clean).toContain('<ul><li>无序项</li></ul>')
    expect(clean).toContain('<hr>')
    expect(clean).toContain('face="Arial"')
    expect(clean).toContain('color="#b84d3d"')
    expect(clean).toContain('size="5"')
    expect(clean).toContain('border-left: 3px solid #d6a01c')
    expect(clean).toContain('border-radius: 8px')
    expect(clean).toContain('white-space: pre-wrap')
  })

  it('strips scripts, frames, forms, active embeds, images, event handlers and unsafe URLs', () => {
    const dirty = [
      '<p style="color: red" onclick="window.__xss=1">Hello <b>mail</b></p>',
      '<script>alert(1)</script>',
      '<iframe src="https://evil.example"></iframe>',
      '<form action="https://evil.example"><input name="x"><button>go</button></form>',
      '<img src="https://tracker.example/pixel.png" onerror="alert(2)">',
      '<a href="javascript:alert(3)">bad</a>',
      '<a href="https://example.com/page">good</a>',
      '<style>body{background:url(https://evil.example)}</style>',
      '<svg onload="alert(4)"></svg>',
      '<object data="https://evil.example/x.swf"></object>',
      '<embed src="https://evil.example/x.swf">',
      '<math><mtext>math</mtext></math>',
      '<video src="https://evil.example/v.mp4"></video>',
      '<audio src="https://evil.example/a.mp3"></audio>',
      '<p onmouseover="alert(5)" style="color: blue">safe styled</p>',
    ].join('')
    const clean = sanitizeEmailHtml(dirty)
    expect(clean).toContain('<p style="color: red">Hello <b>mail</b></p>')
    expect(clean).toContain('<p style="color: blue">safe styled</p>')
    expect(clean).toContain('<a href="https://example.com/page" target="_blank" rel="noopener noreferrer nofollow">good</a>')
    expect(clean).not.toMatch(/<script|<iframe|<form|<style|<svg|<input|<button|<img/i)
    expect(clean).not.toMatch(/<object|<embed|<math|<video|<audio/i)
    expect(clean).not.toMatch(/onerror|onclick|onload|onmouseover|javascript:/i)
    expect(clean).toContain('<a>bad</a>')
    expect(clean).not.toContain('tracker.example')
  })

  it('keeps only safe inline CSS properties and rejects dangerous values', () => {
    expect(
      filterInlineStyle(
        [
          'color: red',
          'background-image: url(https://evil.example/pixel.png)',
          'background-color: #fff1ca',
          'background: url(javascript:alert(1))',
          'position: fixed',
          'width: expression(alert(1))',
          'font-family: url(https://evil.example/font.woff)',
          'color: var(--danger)',
        ].join('; '),
      ),
    ).toBe('color: red; background-color: #fff1ca')

    expect(filterInlineStyle('color: expression(alert(1)); font-weight: 700')).toBe('font-weight: 700')
    expect(filterInlineStyle('color: var(--danger); text-align: center')).toBe('text-align: center')
    expect(filterInlineStyle('color: red; @import url(https://evil.example/a.css); padding: 4px 8px')).toBe(
      'color: red; padding: 4px 8px',
    )
    // 反斜杠转义、控制字符、CSS 注释与 !important 一律丢弃。
    expect(filterInlineStyle('color: red\\3b ; font-style: italic')).toBe('')
    expect(filterInlineStyle('color: red; font-style: italic\u0000')).toBe('')
    expect(filterInlineStyle('color: /*x*/ red')).toBe('')
    expect(filterInlineStyle('color: red !important')).toBe('')
    expect(filterInlineStyle('background-image: linear-gradient(red, blue)')).toBe('')
    expect(filterInlineStyle('border-image: url(https://evil.example/x.png) 30')).toBe('')
  })

  it('preserves every documented safe inline CSS subset', () => {
    const safe = [
      'color: rgb(214, 160, 28)',
      'background-color: rgba(240, 235, 250, 0.8)',
      'font-family: "Times New Roman", serif',
      'font-size: 18px',
      'font-weight: 700',
      'font-style: italic',
      'text-decoration: underline',
      'text-align: center',
      'line-height: 1.6',
      'letter-spacing: 1px',
      'white-space: pre-wrap',
      'margin: 4px 0 8px',
      'padding: 10px 12px',
      'border: 1px solid #ddd6c6',
      'border-left: 3px solid #d6a01c',
      'border-radius: 8px',
    ]
    expect(filterInlineStyle(safe.join('; '))).toBe(safe.join('; '))
  })

  it('removes dangerous declarations from email style attributes but keeps benign ones', () => {
    const dirty = [
      '<p style="color: green; background-image: url(https://tracker.example/pixel); font-weight: 700">ok</p>',
      '<p style="background-color: expression(alert(1)); text-align: right">two</p>',
      '<span style="font-family: url(https://evil.example/font.woff); color: var(--stolen)">three</span>',
      '<span style="color: #123456; padding: 4px 8px">four</span>',
    ].join('')
    const clean = sanitizeEmailHtml(dirty)
    expect(clean).toContain('color: green')
    expect(clean).toContain('font-weight: 700')
    expect(clean).toContain('text-align: right')
    expect(clean).toContain('color: #123456')
    expect(clean).toContain('padding: 4px 8px')
    expect(clean).not.toMatch(/url\(|url:|tracker\.example|evil\.example|expression|var\(|background-image/i)
  })

  it('only allows http(s), mailto and tel links', () => {
    const dirty = [
      '<a href="https://example.com/">web</a>',
      '<a href="http://example.org/x">http</a>',
      '<a href="mailto:alice@example.com">mail</a>',
      '<a href="tel:+8613800138000">phone</a>',
      '<a href="javascript:alert(1)">js</a>',
      '<a href="data:text/html;base64,PHNjcmlwdD4=">data</a>',
      '<a href="vbscript:msgbox(1)">vb</a>',
      '<a href="/relative/path">relative</a>',
      '<a href="file:///etc/passwd">file</a>',
    ].join('')
    const clean = sanitizeEmailHtml(dirty)
    expect(clean).toContain('href="https://example.com/"')
    expect(clean).toContain('href="http://example.org/x"')
    expect(clean).toContain('href="mailto:alice@example.com"')
    expect(clean).toContain('href="tel:+8613800138000"')
    expect(clean).toContain('target="_blank"')
    expect(clean).toContain('rel="noopener noreferrer nofollow"')
    expect(clean).not.toMatch(/javascript:|data:text|vbscript:|file:\/\/|\/relative\/path/)
    expect(clean).toContain('<a>js</a>')
    expect(clean).toContain('<a>data</a>')
    expect(clean).toContain('<a>relative</a>')
    expect(clean).toContain('<a>file</a>')
  })

  it('does not leak style allowance into sanitizeRenderedHtml or later calls', () => {
    const email = sanitizeEmailHtml('<p style="color: red">styled</p><svg onload="alert(1)"></svg>')
    expect(email).toContain('style="color: red"')
    expect(email).not.toContain('<svg')
    const rendered = sanitizeRenderedHtml('<p style="color: red">markdown</p><img src="/uploads/a.png" alt="a">')
    expect(rendered).not.toContain('style=')
    expect(rendered).toContain('<img src="/uploads/a.png" alt="a">')
    const second = sanitizeEmailHtml('<p style="background-image:url(https://evil.example/x)">again</p><script>x</script>')
    expect(second).not.toContain('background-image')
    expect(second).not.toContain('<script')
  })
})
