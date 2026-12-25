import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import type { AdminUser, PageData } from '@/types'

const mocks = vi.hoisted(() => ({
  listUsers: vi.fn(),
  updateUser: vi.fn(),
  roles: vi.fn(),
  auth: {
    permissions: [] as string[],
    user: { id: 1 } as { id: number } | null,
    hasPermission(permission?: string) {
      if (!permission) return true
      return mocks.auth.permissions.includes('*') || mocks.auth.permissions.includes(permission)
    },
  },
  message: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
  dialogWarning: vi.fn(),
}))

vi.mock('@/api', () => ({
  userApi: { list: mocks.listUsers, update: mocks.updateUser, remove: vi.fn() },
  rbacApi: { roles: mocks.roles },
}))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => mocks.auth }))
vi.mock('@/utils/feedback', () => ({
  message: mocks.message,
  dialog: { warning: mocks.dialogWarning },
}))

import AdminUsers from '../AdminUsers.vue'

const row: AdminUser = {
  id: 2,
  username: 'writer',
  email: 'old@example.com',
  nickname: 'Writer',
  avatar: null,
  email_verified: true,
  role_id: 2,
  role_name: '编辑',
  created_at: null,
}

function page(): PageData<AdminUser> {
  return { items: [row], total: 1, page: 1, size: 10 }
}

function mountUsers() {
  return mount(AdminUsers, {
    global: {
      stubs: {
        UserAvatar: true,
        NIcon: true,
        NInput: { inheritAttrs: false, props: ['value'], template: '<input />' },
        NSelect: true,
        NSwitch: true,
        NSpace: true,
        NTag: true,
        NButton: true,
        NDataTable: true,
        NModal: true,
      },
    },
  })
}

describe('AdminUsers role and email contract handling', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.auth.permissions = ['user:manage']
    mocks.auth.user = { id: 1 }
    mocks.listUsers.mockResolvedValue(page())
    mocks.updateUser.mockResolvedValue(row)
    mocks.roles.mockResolvedValue([
      { id: 2, name: '编辑', description: null, is_system: false, permission_ids: [], user_count: 1 },
    ])
  })

  it('does not request roles without role:manage and resets email_verified when the email differs on edit', async () => {
    const wrapper = mountUsers()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    expect(mocks.roles).not.toHaveBeenCalled()
    expect(state.canManageRoles).toBe(false)
    state.openEdit(state.data.items[0])
    expect(state.form.email_verified).toBe(true)

    state.form.email = 'new@example.com'
    await nextTick()
    expect(state.form.email_verified).toBe(false)

    await state.saveUser()
    expect(mocks.updateUser).toHaveBeenCalledTimes(1)
    expect(mocks.updateUser.mock.calls[0][0]).toBe(2)
    expect(mocks.updateUser.mock.calls[0][1]).toMatchObject({
      email: 'new@example.com',
      email_verified: false,
      role_id: undefined,
    })
    wrapper.unmount()
  })

  it('loads roles only when allowed and keeps an explicit post-edit verification override', async () => {
    mocks.auth.permissions = ['user:manage', 'role:manage']
    const wrapper = mountUsers()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    expect(mocks.roles).toHaveBeenCalledTimes(1)
    expect(state.roles).toHaveLength(1)
    state.openEdit(state.data.items[0])
    state.form.email = 'new@example.com'
    await nextTick()
    expect(state.form.email_verified).toBe(false)

    state.form.email_verified = true
    await nextTick()
    await state.saveUser()
    expect(mocks.updateUser.mock.calls[0][1]).toMatchObject({
      email: 'new@example.com',
      email_verified: true,
      role_id: 2,
    })
    wrapper.unmount()
  })
})
