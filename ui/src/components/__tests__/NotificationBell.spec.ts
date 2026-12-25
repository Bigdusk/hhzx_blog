import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'

const mocks = vi.hoisted(() => ({
  list: vi.fn(),
  read: vi.fn(),
  readAll: vi.fn(),
  push: vi.fn(),
}))

vi.mock('@/api', () => ({
  notificationApi: { list: mocks.list, read: mocks.read, readAll: mocks.readAll },
}))
vi.mock('@/stores/auth', () => ({
  useAuthStore: () => ({ isAuthenticated: true }),
}))
vi.mock('vue-router', async () => {
  const actual = await vi.importActual<typeof import('vue-router')>('vue-router')
  return { ...actual, useRouter: () => ({ push: mocks.push }) }
})

import NotificationBell from '../NotificationBell.vue'

function mountBell() {
  return mount(NotificationBell, {
    global: {
      stubs: {
        NPopover: { template: '<div><slot name="trigger" /><slot /></div>' },
        NBadge: { template: '<span><slot /></span>' },
        NIcon: true,
        NSpin: { inheritAttrs: false, template: '<div><slot /></div>' },
      },
    },
  })
}

describe('NotificationBell read acknowledgement', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.list.mockResolvedValue({
      items: [
        {
          id: 7,
          kind: 'comment',
          title: 'New reply',
          content: 'Someone replied',
          link: '/admin/comments',
          read: false,
          created_at: null,
        },
      ],
      total: 1,
      unread: 1,
      page: 1,
      size: 8,
    })
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('does not mark an item or clear unread state when the read request fails', async () => {
    mocks.read.mockRejectedValueOnce(new Error('read failed'))
    const wrapper = mountBell()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState
    expect(state.unread).toBe(1)

    await state.openNotification(state.items[0])
    expect(mocks.read).toHaveBeenCalledWith(7)
    expect(state.items[0].read).toBe(false)
    expect(state.unread).toBe(1)
    expect(state.show).toBe(false)
    expect(mocks.push).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('does not locally mark all read unless readAll succeeds', async () => {
    mocks.readAll.mockRejectedValueOnce(new Error('read-all failed'))
    const wrapper = mountBell()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    await state.readAll()
    expect(mocks.readAll).toHaveBeenCalledTimes(1)
    expect(state.items[0].read).toBe(false)
    expect(state.unread).toBe(1)

    mocks.readAll.mockResolvedValueOnce(true)
    await state.readAll()
    expect(state.items[0].read).toBe(true)
    expect(state.unread).toBe(0)
    wrapper.unmount()
  })
})
