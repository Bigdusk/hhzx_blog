import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import type { CommentItem } from '@/types'

const mocks = vi.hoisted(() => ({
  captcha: vi.fn(),
  list: vi.fn(),
  create: vi.fn(),
  edit: vi.fn(),
  withdraw: vi.fn(),
  message: { success: vi.fn(), warning: vi.fn(), info: vi.fn(), error: vi.fn() },
  dialogWarning: vi.fn(),
}))

vi.mock('@/api', () => ({
  commentApi: {
    captcha: mocks.captcha,
    list: mocks.list,
    create: mocks.create,
    edit: mocks.edit,
    withdraw: mocks.withdraw,
  },
}))
vi.mock('@/stores/auth', () => ({
  useAuthStore: () => ({ isAuthenticated: false, displayName: '' }),
}))
vi.mock('@/utils/feedback', () => ({
  message: mocks.message,
  dialog: { warning: mocks.dialogWarning },
}))

import CommentSection from '../CommentSection.vue'

function comment(id: number, parentId: number | null, replies: CommentItem[] = []): CommentItem {
  return {
    id,
    article_id: 3,
    parent_id: parentId,
    user_id: null,
    author_name: `User ${id}`,
    qq: '12345',
    web_url: null,
    content: `Comment ${id}`,
    status: 1,
    created_at: null,
    replies,
    can_manage: true,
  }
}

const passthrough = { inheritAttrs: false, template: '<div><slot /></div>' }

function mountSection() {
  return mount(CommentSection, {
    props: { articleId: 3 },
    global: {
      stubs: {
        UserAvatar: true,
        NIcon: true,
        NInput: {
          inheritAttrs: false,
          props: ['value'],
          methods: { focus() {} },
          template: '<input />',
        },
        NButton: { inheritAttrs: false, template: '<button><slot /></button>' },
        NSpin: passthrough,
        NPagination: true,
      },
    },
  })
}

describe('CommentSection replies, edit moderation and submit guards', () => {
  const reply = comment(2, 1)
  const top = comment(1, null, [reply])
  const refreshed = { items: [top], total: 2, page: 1, size: 10 }

  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    mocks.captcha.mockResolvedValue({ captcha_id: 'c', question: '1+1', required: false, expires_in_seconds: 600 })
    mocks.list.mockResolvedValue(refreshed)
  })

  it('uses the child reply as parent target when replying to a reply', async () => {
    mocks.create.mockResolvedValue({ ...reply, id: 8, parent_id: 2, status: 0 })
    const wrapper = mountSection()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    const replyButton = wrapper.find('.reply-item .reply-button')
    expect(replyButton.text()).toBe('回复')
    await replyButton.trigger('click')
    await nextTick()
    expect(state.replyTarget?.id).toBe(2)

    state.form.qq = '12345'
    state.form.content = 'Reply to the child'
    state.form.web_url = ''
    await state.submitComment()

    expect(mocks.create).toHaveBeenCalledTimes(1)
    expect(mocks.create.mock.calls[0][0]).toBe(3)
    expect(mocks.create.mock.calls[0][1]).toMatchObject({
      content: 'Reply to the child',
      parent_id: 2,
    })
    expect(state.pendingNotice).toContain('审核')
    expect(state.replyTarget).toBeNull()
    expect(state.sending).toBe(false)
    wrapper.unmount()
  })

  it('shows a pending-review notice and reloads comments when an edit returns status 0', async () => {
    mocks.edit.mockResolvedValue({ ...reply, content: 'Edited child', status: 0 })
    const wrapper = mountSection()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState
    expect(mocks.list).toHaveBeenCalledTimes(1)

    state.startEdit(state.comments.items[0].replies[0])
    state.editContent = 'Edited child'
    await state.saveEdit(state.comments.items[0].replies[0])

    expect(mocks.edit).toHaveBeenCalledTimes(1)
    expect(mocks.edit.mock.calls[0][0]).toBe(2)
    expect(mocks.edit.mock.calls[0][1]).toMatchObject({ content: 'Edited child' })
    expect(state.pendingNotice).toContain('审核')
    expect(state.editingId).toBeNull()
    expect(mocks.list).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })

  it('ignores re-entrant edit saves while one is already in flight', async () => {
    let resolveEdit!: (value: CommentItem) => void
    mocks.edit.mockImplementationOnce(() => new Promise((resolve) => { resolveEdit = resolve }))
    const wrapper = mountSection()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState
    state.startEdit(state.comments.items[0].replies[0])
    state.editContent = 'First edit'

    const first = state.saveEdit(state.comments.items[0].replies[0])
    const second = state.saveEdit(state.comments.items[0].replies[0])
    expect(mocks.edit).toHaveBeenCalledTimes(1)
    resolveEdit({ ...reply, content: 'First edit', status: 1 })
    await Promise.all([first, second])
    expect(mocks.edit).toHaveBeenCalledTimes(1)
    expect(state.pendingNotice).toBe('')
    wrapper.unmount()
  })
})
