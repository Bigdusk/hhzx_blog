import { beforeEach, describe, expect, it } from 'vitest'
import { applySeo, setNoIndex } from '../seo'

describe('SEO robots directives', () => {
  beforeEach(() => {
    document.head.innerHTML = ''
  })

  it('indexes regular pages with rich preview directives', () => {
    applySeo({ title: '正常文章', description: '描述' })
    const robots = document.head.querySelector<HTMLMetaElement>('meta[name="robots"]')
    expect(robots?.content).toContain('index,follow')
    expect(robots?.content).toContain('max-image-preview:large')
  })

  it('marks previews, search shells and soft-404 pages as noindex', () => {
    applySeo({ title: '草稿预览', noindex: true })
    expect(document.head.querySelector<HTMLMetaElement>('meta[name="robots"]')?.content).toBe('noindex, nofollow')
    applySeo({ title: '首页' })
    expect(document.head.querySelector<HTMLMetaElement>('meta[name="robots"]')?.content).toContain('index,follow')
    setNoIndex()
    expect(document.head.querySelector<HTMLMetaElement>('meta[name="robots"]')?.content).toBe('noindex, nofollow')
  })
})
