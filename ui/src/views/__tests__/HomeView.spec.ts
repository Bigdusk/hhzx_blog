import { beforeEach, describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import type { ArticleCard, PageData } from '@/types'

const mocks = vi.hoisted(() => ({
  listArticles: vi.fn(),
  listCategories: vi.fn(),
  listTags: vi.fn(),
  listTimeline: vi.fn(),
  fetchSettings: vi.fn(),
  applySeo: vi.fn(),
  route: null as unknown as { name: string; query: Record<string, string> },
  router: null as unknown as { push: ReturnType<typeof vi.fn>; replace: ReturnType<typeof vi.fn> },
}))

const settings = {
  site_name: 'Test Blog',
  site_description: '',
  hero_badge: '',
  hero_title: 'Hello world',
  hero_quote: '',
  hero_description: '',
  hero_button_text: '',
  hero_background_image: '',
  hero_left_image: '',
  hero_right_image: '',
  author_name: 'Author',
  author_avatar: '',
  author_bio: '',
  footer_text: '',
  footer_html: '',
  icp: '',
  comment_require_approval: false,
  theme_color: '#d6a01c',
}

vi.mock('@/api', () => ({
  articleApi: { list: mocks.listArticles },
  categoryApi: { list: mocks.listCategories },
  tagApi: { list: mocks.listTags },
  timelineApi: { list: mocks.listTimeline },
}))
vi.mock('@/stores/app', () => ({
  useAppStore: () => ({ settings, fetchSettings: mocks.fetchSettings }),
}))
vi.mock('@/utils/seo', () => ({ applySeo: mocks.applySeo }))
vi.mock('vue-router', async () => {
  const actual = await vi.importActual<typeof import('vue-router')>('vue-router')
  return {
    ...actual,
    useRoute: () => mocks.route,
    useRouter: () => mocks.router,
  }
})

import HomeView from '../HomeView.vue'

function card(id: number, title: string): ArticleCard {
  return {
    id,
    slug: `article-${id}`,
    title,
    summary: '',
    cover: null,
    author_id: 1,
    author_name: 'Author',
    author_avatar: null,
    category_id: 1,
    category_name: 'Category',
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

function page(items: ArticleCard[], total = items.length, current = 1): PageData<ArticleCard> {
  return { items, total, page: current, size: 5 }
}

const passthrough = { inheritAttrs: false, template: '<div><slot /></div>' }

function mountView() {
  return mount(HomeView, {
    global: {
      stubs: {
        RouterLink: { template: '<a><slot /></a>' },
        UserAvatar: true,
        NButton: { inheritAttrs: false, template: '<button><slot /></button>' },
        NSelect: { inheritAttrs: false, template: '<div class="sort-select-stub"></div>' },
        NIcon: true,
        NSpin: passthrough,
        NPagination: true,
        ArticleCard: {
          props: ['article'],
          template: '<div class="article-stub">{{ article.title }}</div>',
        },
      },
    },
  })
}

describe('HomeView search state and pagination recovery', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.route = reactive({ name: 'home', query: {} })
    mocks.router = { push: vi.fn(), replace: vi.fn().mockResolvedValue(undefined) }
    mocks.fetchSettings.mockResolvedValue(settings)
    mocks.listCategories.mockResolvedValue([])
    mocks.listTags.mockResolvedValue([])
    mocks.listTimeline.mockResolvedValue([])
    mocks.listArticles.mockResolvedValue(page([]))
  })

  it('hides the sort selector during keyword search and does not send/retain a sort hint', async () => {
    mocks.route.query = { q: 'vue', sort: 'hot' }
    mocks.listArticles.mockResolvedValueOnce(page([card(1, 'Vue Guide')]))
    const wrapper = mountView()
    await flushPromises()
    await flushPromises()

    expect(wrapper.find('.sort-select-stub').exists()).toBe(false)
    expect(wrapper.find('.article-stub').text()).toBe('Vue Guide')
    expect(mocks.listArticles).toHaveBeenCalledWith({
      page: 1,
      size: 5,
      keyword: 'vue',
      sort: undefined,
    })
    wrapper.unmount()
  })

  it('shows the sort selector for normal browsing and sends the selected sort', async () => {
    mocks.route.query = { sort: 'hot' }
    const wrapper = mountView()
    await flushPromises()
    expect(wrapper.find('.sort-select-stub').exists()).toBe(true)
    expect(mocks.listArticles).toHaveBeenCalledWith({ page: 1, size: 5, keyword: undefined, sort: 'hot' })
    wrapper.unmount()
  })

  it('clears previous results and shows an error state when a search fails, then recovers on retry', async () => {
    mocks.route.query = {}
    mocks.listArticles.mockResolvedValueOnce(page([card(1, 'Old article')]))
    const wrapper = mountView()
    await flushPromises()
    expect(wrapper.find('.article-stub').text()).toBe('Old article')

    mocks.listArticles.mockRejectedValueOnce(new Error('network down'))
    mocks.route.query = { q: 'broken' }
    await flushPromises()

    const state = (wrapper.vm as any).$.setupState
    expect(state.loadError).toBe(true)
    expect(state.pageData.items).toEqual([])
    expect(wrapper.text()).toContain('搜索失败')
    expect(wrapper.text()).not.toContain('Old article')

    mocks.listArticles.mockResolvedValueOnce(page([card(2, 'Recovered')]))
    await state.loadArticles()
    await flushPromises()
    expect(state.loadError).toBe(false)
    expect(wrapper.find('.article-stub').text()).toBe('Recovered')
    wrapper.unmount()
  })

  it('rolls back to the last valid page when the requested page is out of range', async () => {
    mocks.route.query = { q: 'paged', page: '9' }
    mocks.listArticles.mockResolvedValueOnce(page([], 12, 9))
    const wrapper = mountView()
    await flushPromises()

    expect(mocks.router.replace).toHaveBeenCalledWith({ name: 'home', query: { q: 'paged', page: '3' } })
    wrapper.unmount()
  })
})
