import { beforeEach, describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import type { ArticleCard, ArticleDetail } from '@/types'

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  getPreview: vi.fn(),
  related: vi.fn(),
  applySeo: vi.fn(),
  fetchSettings: vi.fn(),
  route: null as unknown as { name: string; params: Record<string, string>; fullPath: string },
  router: null as unknown as { replace: ReturnType<typeof vi.fn>; push: ReturnType<typeof vi.fn> },
}))

vi.mock('@/api', () => ({
  articleApi: {
    get: mocks.get,
    getPreview: mocks.getPreview,
    related: mocks.related,
  },
}))

vi.mock('@/stores/app', () => ({
  useAppStore: () => ({
    settings: { site_name: 'Test Blog', author_avatar: '', author_bio: '', hero_quote: '' },
    theme: 'light',
    fetchSettings: mocks.fetchSettings,
  }),
}))

vi.mock('@/utils/seo', () => ({ applySeo: mocks.applySeo }))
vi.mock('@/utils/feedback', () => ({ message: { success: vi.fn(), warning: vi.fn(), info: vi.fn() } }))
vi.mock('md-editor-v3', () => ({
  MdPreview: { inheritAttrs: false, template: '<div class="md-preview-stub"></div>' },
  MdCatalog: { inheritAttrs: false, template: '<div class="md-catalog-stub"></div>' },
}))
vi.mock('vue-router', async () => {
  const actual = await vi.importActual<typeof import('vue-router')>('vue-router')
  return {
    ...actual,
    useRoute: () => mocks.route,
    useRouter: () => mocks.router,
  }
})

import ArticleView from '../ArticleView.vue'

function article(id: number, slug: string, title: string): ArticleDetail {
  return {
    id,
    slug,
    title,
    summary: `${title} summary`,
    cover: null,
    author_id: 1,
    author_name: 'Author',
    author_avatar: null,
    category_id: 1,
    category_name: 'Cat',
    tags: [],
    publish_time: '2026-01-01T00:00:00Z',
    update_time: '2026-01-01T00:00:00Z',
    status: 1,
    views: 1,
    likes: 2,
    reading_minutes: 1,
    deleted_at: null,
    markdown: `# ${title}`,
    seo_title: null,
    seo_description: null,
    seo_keywords: null,
    og_image: null,
    canonical_url: null,
    liked: false,
    prev: null,
    next: null,
  }
}

function relatedCard(id: number, title: string): ArticleCard {
  return {
    id,
    slug: `related-${id}`,
    title,
    summary: '',
    cover: null,
    author_id: 1,
    author_name: 'Author',
    author_avatar: null,
    category_id: 1,
    category_name: 'Cat',
    tags: [],
    publish_time: null,
    update_time: null,
    status: 1,
    views: 0,
    likes: 0,
    reading_minutes: 1,
    deleted_at: null,
  }
}

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const passthrough = { template: '<div><slot /></div>' }

function mountView() {
  return mount(ArticleView, {
    global: {
      stubs: {
        RouterLink: { template: '<a><slot /></a>' },
        CommentSection: true,
        UserAvatar: true,
        NIcon: true,
        NSpin: passthrough,
        NButton: { template: '<button><slot /></button>' },
        ArticleCard: {
          props: ['article'],
          template: '<div class="related-stub">{{ article.id }}:{{ article.title }}</div>',
        },
      },
    },
  })
}

describe('ArticleView route normalization and request generations', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.route = reactive({ name: 'article', params: { id: '123' }, fullPath: '/article/123' })
    mocks.router = {
      push: vi.fn(),
      replace: vi.fn(async (location: { name?: string; params?: { id?: string } }) => {
        const id = location.params?.id || ''
        mocks.route.name = location.name || 'article'
        mocks.route.params = { id }
        mocks.route.fullPath = `/article/${id}`
      }),
    }
    mocks.fetchSettings.mockResolvedValue({})
    mocks.related.mockResolvedValue([])
    mocks.getPreview.mockResolvedValue(article(123, 'hello', 'Hello'))
  })

  it('renders the first numeric-id response and skips the duplicate GET after replacing to the slug', async () => {
    const current = article(123, 'hello', 'Hello')
    mocks.get.mockResolvedValue(current)
    const related = deferred<ArticleCard[]>()
    mocks.related.mockReturnValueOnce(related.promise)

    const wrapper = mountView()
    await flushPromises()

    expect(mocks.get).toHaveBeenCalledTimes(1)
    expect(mocks.get).toHaveBeenCalledWith('123')
    expect(mocks.router.replace).toHaveBeenCalledWith({ name: 'article', params: { id: 'hello' } })
    expect(wrapper.text()).toContain('Hello')
    expect(mocks.applySeo).toHaveBeenCalledTimes(1)

    await flushPromises()
    expect(mocks.get).toHaveBeenCalledTimes(1)
    expect(wrapper.text()).toContain('文章目录')

    related.resolve([relatedCard(9, 'Related A')])
    await flushPromises()
    expect(wrapper.find('.related-stub').text()).toBe('9:Related A')
    wrapper.unmount()
  })

  it('normalizes an old slug without fetching twice', async () => {
    mocks.route.params = { id: 'old-slug' }
    mocks.route.fullPath = '/article/old-slug'
    mocks.get.mockResolvedValue(article(123, 'new-slug', 'New Slug'))

    const wrapper = mountView()
    await flushPromises()
    await flushPromises()

    expect(mocks.get).toHaveBeenCalledTimes(1)
    expect(mocks.get).toHaveBeenCalledWith('old-slug')
    expect(mocks.router.replace).toHaveBeenCalledWith({ name: 'article', params: { id: 'new-slug' } })
    expect(wrapper.text()).toContain('New Slug')
    wrapper.unmount()
  })

  it('drops stale main responses and stale related responses after navigating to another article', async () => {
    const first = deferred<ArticleDetail>()
    const firstRelated = deferred<ArticleCard[]>()
    mocks.get.mockImplementation((key: string) => (key === 'one' ? first.promise : Promise.resolve(article(2, 'two', 'Second'))))
    mocks.related.mockImplementation((key: string | number) =>
      String(key) === 'two' ? Promise.resolve([relatedCard(2, 'Related B')]) : firstRelated.promise,
    )
    mocks.route.params = { id: 'one' }
    mocks.route.fullPath = '/article/one'

    const wrapper = mountView()
    await flushPromises()
    expect(mocks.get).toHaveBeenCalledTimes(1)

    mocks.route.params = { id: 'two' }
    mocks.route.fullPath = '/article/two'
    await flushPromises()
    await flushPromises()

    expect(mocks.get).toHaveBeenCalledTimes(2)
    expect(wrapper.text()).toContain('Second')
    expect(wrapper.find('.related-stub').text()).toBe('2:Related B')

    first.resolve(article(1, 'one', 'First Stale'))
    firstRelated.resolve([relatedCard(1, 'Related Stale')])
    await flushPromises()

    expect(wrapper.text()).toContain('Second')
    expect(wrapper.text()).not.toContain('First Stale')
    expect(wrapper.text()).not.toContain('Related Stale')
    expect(wrapper.find('.related-stub').text()).toBe('2:Related B')
    wrapper.unmount()
  })
})
