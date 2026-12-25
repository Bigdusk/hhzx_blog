import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'

const mocks = vi.hoisted(() => ({
  logs: vi.fn(),
  emails: vi.fn(),
  retryEmail: vi.fn(),
  auth: { permissions: [] as string[] },
  message: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
}))

vi.mock('@/api', () => ({
  auditApi: { logs: mocks.logs, emails: mocks.emails, retryEmail: mocks.retryEmail },
}))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => mocks.auth }))
vi.mock('@/utils/feedback', () => ({ message: mocks.message, dialog: {} }))

import AdminAudit from '../AdminAudit.vue'

const passthrough = { inheritAttrs: false, template: '<div><slot /></div>' }

function mountAudit() {
  return mount(AdminAudit, {
    global: {
      stubs: {
        NTabs: passthrough,
        NTab: { inheritAttrs: false, template: '<button class="audit-tab"><slot /></button>' },
        NInput: { inheritAttrs: false, props: ['value'], template: '<input />' },
        NButton: { inheritAttrs: false, template: '<button><slot /></button>' },
        NIcon: true,
        NDataTable: true,
      },
    },
  })
}

describe('AdminAudit outbox tab wildcard gating', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.logs.mockResolvedValue({ items: [], total: 0, page: 1, size: 20 })
    mocks.emails.mockResolvedValue({ items: [], total: 0, page: 1, size: 20 })
  })

  it('hides the outbox tab and never requests emails for a non-wildcard audit viewer', async () => {
    mocks.auth.permissions = ['audit:view']
    const wrapper = mountAudit()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    expect(mocks.logs).toHaveBeenCalledTimes(1)
    expect(mocks.emails).not.toHaveBeenCalled()
    expect(state.canViewEmails).toBe(false)
    expect(wrapper.findAll('.audit-tab')).toHaveLength(1)
    expect(wrapper.text()).not.toContain('邮件发件箱')

    state.tab = 'emails'
    await nextTick()
    await flushPromises()
    expect(state.tab).toBe('audit')
    expect(mocks.emails).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('shows the outbox tab for wildcard admins and only loads emails when that tab is selected', async () => {
    mocks.auth.permissions = ['*']
    const wrapper = mountAudit()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    expect(state.canViewEmails).toBe(true)
    expect(wrapper.findAll('.audit-tab')).toHaveLength(2)
    expect(wrapper.text()).toContain('邮件发件箱')
    expect(mocks.emails).not.toHaveBeenCalled()

    state.tab = 'emails'
    await nextTick()
    await flushPromises()
    expect(mocks.emails).toHaveBeenCalledTimes(1)
    wrapper.unmount()
  })
})
