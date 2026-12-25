import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, shallowMount } from '@vue/test-utils'

const mocks = vi.hoisted(() => ({
  setupInstall: vi.fn(),
  setNeedsSetup: vi.fn(),
  fetchSettings: vi.fn(),
  replace: vi.fn(),
  message: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
}))

vi.mock('@/stores/auth', () => ({
  useAuthStore: () => ({ setup: mocks.setupInstall }),
}))
vi.mock('@/stores/app', () => ({
  useAppStore: () => ({ setNeedsSetup: mocks.setNeedsSetup, fetchSettings: mocks.fetchSettings }),
}))
vi.mock('@/utils/feedback', () => ({ message: mocks.message }))
vi.mock('vue-router', async () => {
  const actual = await vi.importActual<typeof import('vue-router')>('vue-router')
  return { ...actual, useRouter: () => ({ replace: mocks.replace }) }
})

import SetupView from '../SetupView.vue'

function mountSetup() {
  return shallowMount(SetupView, {
    global: {
      stubs: {
        NInput: true,
        NButton: true,
        NIcon: true,
      },
    },
  })
}

function fillRequired(state: Record<string, any>) {
  state.form.admin_username = 'rootadmin'
  state.form.admin_email = 'admin@example.com'
  state.form.admin_password = 'Passw0rd!'
  state.form.confirm_password = 'Passw0rd!'
}

describe('SetupView setup token payload', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.setupInstall.mockResolvedValue({})
    mocks.fetchSettings.mockResolvedValue({})
  })

  it('sends the optional trimmed setup_token when provided', async () => {
    const wrapper = mountSetup()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState
    fillRequired(state)
    state.form.setup_token = '  install-secret  '

    await state.install()
    expect(mocks.setupInstall).toHaveBeenCalledTimes(1)
    expect(mocks.setupInstall.mock.calls[0][0]).toMatchObject({ setup_token: 'install-secret' })
    expect(mocks.replace).toHaveBeenCalledWith('/admin')
    wrapper.unmount()
  })

  it('omits setup_token when the input is left blank', async () => {
    const wrapper = mountSetup()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState
    fillRequired(state)
    state.form.setup_token = '   '

    await state.install()
    expect(mocks.setupInstall).toHaveBeenCalledTimes(1)
    expect(mocks.setupInstall.mock.calls[0][0].setup_token).toBeUndefined()
    wrapper.unmount()
  })
})
