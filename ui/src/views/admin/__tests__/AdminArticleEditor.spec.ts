import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick, reactive } from 'vue'
import { mount } from '@vue/test-utils'
import type { ArticleDetail, RevisionDetail } from '@/types'

const mocks = vi.hoisted(() => ({
  adminGet: vi.fn(),
  create: vi.fn(),
  update: vi.fn(),
  revisions: vi.fn(),
  revision: vi.fn(),
  restoreRevision: vi.fn(),
  categoryList: vi.fn(),
  upload: vi.fn(),
  message: { success: vi.fn(), warning: vi.fn(), info: vi.fn(), error: vi.fn() },
  dialogWarning: vi.fn(),
  route: null as unknown as { params: { id?: string }; name: string },
  router: null as unknown as { push: ReturnType<typeof vi.fn>; replace: ReturnType<typeof vi.fn> },
}))

vi.mock('@/api', () => ({
  articleApi: {
    adminGet: mocks.adminGet,
    create: mocks.create,
    update: mocks.update,
    revisions: mocks.revisions,
    revision: mocks.revision,
    restoreRevision: mocks.restoreRevision,
  },
  categoryApi: { list: mocks.categoryList },
  fileApi: { upload: mocks.upload },
}))

vi.mock('@/stores/app', () => ({ useAppStore: () => ({ theme: 'light' }) }))
vi.mock('@/utils/feedback', () => ({
  message: mocks.message,
  dialog: { warning: mocks.dialogWarning, info: vi.fn(), error: vi.fn() },
}))
vi.mock('md-editor-v3', () => ({
  MdEditor: {
    props: ['modelValue'],
    emits: ['update:modelValue'],
    template: '<textarea class="md-editor-stub"></textarea>',
  },
}))
vi.mock('vue-router', async () => {
  const actual = await vi.importActual<typeof import('vue-router')>('vue-router')
  return {
    ...actual,
    useRoute: () => mocks.route,
    useRouter: () => mocks.router,
  }
})

import AdminArticleEditor from '../AdminArticleEditor.vue'

function serverArticle(overrides: Partial<ArticleDetail> = {}): ArticleDetail {
  return {
    id: 5,
    slug: 'server-article',
    title: 'Server title',
    summary: 'summary',
    cover: null,
    author_id: 1,
    author_name: 'Author',
    author_avatar: null,
    category_id: 1,
    category_name: 'Category',
    tags: [{ id: 1, name: 'tag', article_count: 1 }],
    publish_time: null,
    update_time: '2026-01-01T00:00:00Z',
    status: 0,
    views: 0,
    likes: 0,
    reading_minutes: 1,
    deleted_at: null,
    markdown: 'Server body',
    seo_title: null,
    seo_description: null,
    seo_keywords: null,
    og_image: null,
    canonical_url: null,
    preview_token: 'preview-token',
    liked: false,
    prev: null,
    next: null,
    ...overrides,
  }
}

const revision: RevisionDetail = {
  id: 11,
  article_id: 5,
  title: 'Historical title',
  markdown: 'Historical body',
  category_id: 1,
  tags: ['tag'],
  cover: null,
  status: 0,
  created_at: '2026-01-01T00:00:00Z',
}

const passthrough = { inheritAttrs: false, template: '<div><slot /></div>' }

async function flushMicrotasks() {
  await nextTick()
  for (let index = 0; index < 8; index += 1) await Promise.resolve()
  await nextTick()
}

function mountEditor() {
  return mount(AdminArticleEditor, {
    global: {
      stubs: {
        NButton: { inheritAttrs: false, template: '<button><slot /></button>' },
        NInput: { inheritAttrs: false, props: ['value'], template: '<input />' },
        NSelect: true,
        NDynamicTags: true,
        NRadioGroup: true,
        NRadio: true,
        NDatePicker: true,
        NSpin: passthrough,
        NIcon: true,
        NDrawer: true,
        NDrawerContent: true,
        NTag: true,
        MdEditor: true,
      },
    },
  })
}

function setupState(wrapper: ReturnType<typeof mountEditor>): Record<string, any> {
  return (wrapper.vm as any).$.setupState
}

describe('AdminArticleEditor autosave snapshots and history restore', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.clearAllMocks()
    localStorage.clear()
    mocks.route = reactive({ name: 'admin-article-edit', params: { id: '5' } })
    mocks.router = { push: vi.fn(), replace: vi.fn() }
    mocks.categoryList.mockResolvedValue([{ id: 1, name: 'Category', icon: null, article_count: 1 }])
    mocks.adminGet.mockResolvedValue(serverArticle())
    mocks.restoreRevision.mockResolvedValue(serverArticle({ title: 'Historical title', markdown: 'Historical body' }))
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    localStorage.clear()
  })

  it('does not write or prompt after a clean server load, even after the debounce window', async () => {
    const setItem = vi.spyOn(Storage.prototype, 'setItem')
    const wrapper = mountEditor()
    await flushMicrotasks()
    const state = setupState(wrapper)
    expect(state.loading).toBe(false)
    expect(state.form.title).toBe('Server title')
    expect(state.restoredFromLocal).toBe(false)
    expect(state.autosaveAt).toBe('')

    await vi.advanceTimersByTimeAsync(1200)
    expect(setItem).not.toHaveBeenCalled()
    expect(localStorage.getItem('hhzx_blog_autosave_5')).toBeNull()
    wrapper.unmount()
  })

  it('restores a real newer local draft, does not rewrite it untouched, and discarding it does not regenerate a draft', async () => {
    const key = 'hhzx_blog_autosave_5'
    const savedAt = '2030-01-01T00:00:00.000Z'
    localStorage.setItem(
      key,
      JSON.stringify({
        savedAt,
        form: { ...serverArticle(), tags: ['tag'], title: 'Local title', markdown: 'Local body', status: 0 },
      }),
    )
    const setItem = vi.spyOn(Storage.prototype, 'setItem')
    const wrapper = mountEditor()
    await flushMicrotasks()
    const state = setupState(wrapper)
    expect(state.restoredFromLocal).toBe(true)
    expect(state.form.title).toBe('Local title')
    expect(JSON.parse(localStorage.getItem(key) || '{}').savedAt).toBe(savedAt)

    await vi.advanceTimersByTimeAsync(1200)
    expect(setItem).not.toHaveBeenCalled()
    expect(JSON.parse(localStorage.getItem(key) || '{}').savedAt).toBe(savedAt)

    await state.discardLocalDraft()
    await flushMicrotasks()
    expect(state.restoredFromLocal).toBe(false)
    expect(state.form.title).toBe('Server title')
    expect(localStorage.getItem(key)).toBeNull()
    await vi.advanceTimersByTimeAsync(1200)
    expect(localStorage.getItem(key)).toBeNull()
    wrapper.unmount()
  })

  it('requires confirmation for dirty history restore, leaves the form untouched on cancel, and clears timers/key after success', async () => {
    const key = 'hhzx_blog_autosave_5'
    let options: Record<string, any> | undefined
    mocks.dialogWarning.mockImplementation((value: Record<string, any>) => {
      options = value
    })
    const wrapper = mountEditor()
    await flushMicrotasks()
    const state = setupState(wrapper)

    state.form.title = 'Unsaved local edit'
    await nextTick()
    await vi.advanceTimersByTimeAsync(800)
    expect(JSON.parse(localStorage.getItem(key) || '{}').form.title).toBe('Unsaved local edit')
    expect(state.isDirty).toBe(true)

    state.restoreRevision(revision)
    expect(mocks.dialogWarning).toHaveBeenCalledTimes(1)
    expect(options?.content).toContain('未保存')
    expect(options?.content).toContain('丢失')
    expect(mocks.restoreRevision).not.toHaveBeenCalled()
    expect(state.form.title).toBe('Unsaved local edit')

    // Simulate cancelling the dialog: nothing changes and no API request is sent.
    await flushMicrotasks()
    expect(mocks.restoreRevision).not.toHaveBeenCalled()
    expect(state.form.title).toBe('Unsaved local edit')

    await options?.onPositiveClick()
    expect(mocks.restoreRevision).toHaveBeenCalledTimes(1)
    expect(mocks.restoreRevision).toHaveBeenCalledWith(5, 11)
    expect(state.form.title).toBe('Historical title')
    expect(state.isDirty).toBe(false)
    expect(state.restoredFromLocal).toBe(false)
    expect(state.autosaveAt).toBe('')
    expect(localStorage.getItem(key)).toBeNull()

    await vi.advanceTimersByTimeAsync(1200)
    expect(localStorage.getItem(key)).toBeNull()
    wrapper.unmount()
  })

  it('clears the form and timer when the route id becomes empty', async () => {
    const wrapper = mountEditor()
    await flushMicrotasks()
    const state = setupState(wrapper)
    expect(state.form.title).toBe('Server title')

    state.form.title = 'Unsaved edit before leaving'
    await nextTick()
    mocks.route.name = 'admin-article-new'
    mocks.route.params = {}
    await flushMicrotasks()

    expect(state.isEdit).toBe(false)
    expect(state.form.title).toBe('')
    expect(state.form.markdown).toBe('')
    expect(state.loading).toBe(false)
    await vi.advanceTimersByTimeAsync(1200)
    expect(localStorage.getItem('hhzx_blog_autosave_5')).toBeNull()
    expect(localStorage.getItem('hhzx_blog_autosave_new')).toBeNull()
    wrapper.unmount()
  })
})
