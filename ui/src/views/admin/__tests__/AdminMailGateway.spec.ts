import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, shallowMount } from '@vue/test-utils'

const mocks = vi.hoisted(() => ({
  inboundConfig: vi.fn(),
  config: vi.fn(),
  updateInboundConfig: vi.fn(),
  message: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
}))

vi.mock('@/api', () => ({
  mailboxApi: {
    inboundConfig: mocks.inboundConfig,
    config: mocks.config,
    updateInboundConfig: mocks.updateInboundConfig,
  },
}))
vi.mock('@/utils/feedback', () => ({ message: mocks.message, dialog: {} }))
vi.mock('vue-router', async () => {
  const actual = await vi.importActual<typeof import('vue-router')>('vue-router')
  return { ...actual, useRouter: () => ({ push: vi.fn() }) }
})

import AdminMailGateway from '../AdminMailGateway.vue'

const inbound = {
  enabled: true,
  hostname: 'mx.example.test',
  max_message_mb: 20,
  max_recipients: 30,
  timeout_secs: 70,
  tls_mode: 'mandatory',
  tls_cert_configured: false,
  tls_key_configured: false,
}

describe('AdminMailGateway load failure guard', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.inboundConfig.mockRejectedValueOnce(new Error('load failed'))
    mocks.config.mockResolvedValue({ domain: 'example.test', auto_assign: true })
    mocks.updateInboundConfig.mockResolvedValue(inbound)
  })

  it('marks loadError, refuses to save defaults, and becomes saveable after a successful retry', async () => {
    const wrapper = shallowMount(AdminMailGateway, {
      global: {
        stubs: {
          NIcon: true,
          NButton: true,
          NSwitch: true,
          NInput: true,
          NInputNumber: true,
          NTag: true,
          NSelect: true,
          NCheckbox: true,
        },
      },
    })
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    expect(state.loading).toBe(false)
    expect(state.loadError).toBe(true)
    expect(state.status).toBeNull()
    expect(state.formDisabled).toBe(true)

    await state.saveSettings()
    expect(mocks.updateInboundConfig).not.toHaveBeenCalled()
    expect(mocks.message.warning).toHaveBeenCalledWith(expect.stringContaining('重试'))

    mocks.inboundConfig.mockResolvedValueOnce(inbound)
    await state.loadSettings()
    await flushPromises()
    expect(state.loadError).toBe(false)
    expect(state.status).toMatchObject({ hostname: 'mx.example.test' })
    expect(state.form.hostname).toBe('mx.example.test')
    expect(state.formDisabled).toBe(false)

    await state.saveSettings()
    expect(mocks.updateInboundConfig).toHaveBeenCalledTimes(1)
    expect(mocks.updateInboundConfig.mock.calls[0][0]).toMatchObject({
      hostname: 'mx.example.test',
      max_message_mb: 20,
      max_recipients: 30,
      timeout_secs: 70,
      tls_mode: 'mandatory',
    })
    expect(state.loadError).toBe(false)
    wrapper.unmount()
  })
})
