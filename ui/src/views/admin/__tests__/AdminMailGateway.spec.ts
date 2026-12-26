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

function mountGateway() {
  return shallowMount(AdminMailGateway, {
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
}

describe('AdminMailGateway pure Rust ESMTP settings', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.inboundConfig.mockReset()
    mocks.updateInboundConfig.mockReset()
    mocks.inboundConfig.mockRejectedValueOnce(new Error('load failed'))
    mocks.config.mockResolvedValue({ domain: 'example.test', auto_assign: true })
    mocks.updateInboundConfig.mockResolvedValue(inbound)
  })

  it('marks loadError, refuses to save defaults, and becomes saveable after a successful retry', async () => {
    const wrapper = mountGateway()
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
    const payload = mocks.updateInboundConfig.mock.calls[0][0]
    expect(payload).toMatchObject({
      enabled: true,
      hostname: 'mx.example.test',
      max_message_mb: 20,
      max_recipients: 30,
      timeout_secs: 70,
      tls_mode: 'mandatory',
    })
    // The cert/TLS controls are gone: saving never uploads a certificate or clears stored TLS data.
    expect(payload).not.toHaveProperty('tls_cert_pem')
    expect(payload).not.toHaveProperty('tls_key_pem')
    expect(payload).not.toHaveProperty('clear_tls')
    expect(state.loadError).toBe(false)
    expect(mocks.message.success).toHaveBeenCalledWith(expect.stringContaining('内置 ESMTP 收信服务'))
    wrapper.unmount()
  })

  it('explains the pure Rust ESMTP / Lettre architecture and replaces TLS upload controls with a plaintext notice', async () => {
    mocks.inboundConfig.mockReset()
    mocks.inboundConfig.mockResolvedValue(inbound)
    const wrapper = mountGateway()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    const heroText = wrapper.find('.gateway-hero').text()
    expect(heroText).toContain('外部 MTA')
    expect(heroText).toContain('内置 ESMTP:25（明文）')
    expect(heroText).toContain('动态查询邮箱目录')
    expect(heroText).toContain('Lettre')
    expect(heroText).toContain('收信已启用')
    expect(heroText).toContain('端口 25 明文 ESMTP')

    const guideText = wrapper.find('.guide-panel').text()
    expect(guideText).toContain('上线检查清单')
    expect(guideText).toContain('TCP 25 → 内置 ESMTP 收信服务')
    expect(guideText).toContain('Lettre')
    expect(guideText).toContain('动态查询邮箱目录')

    const notice = wrapper.find('.tls-notice')
    expect(notice.exists()).toBe(true)
    expect(notice.text()).toContain('当前版本端口25为明文ESMTP收信，TLS配置为后续能力')
    expect(notice.text()).toContain('尚未实现 STARTTLS')

    // No certificate / key / TLS-mode editing controls remain in the rendered page.
    const html = wrapper.html()
    expect(html).not.toContain('id="mta-cert"')
    expect(html).not.toContain('id="mta-key"')
    expect(html).not.toContain('id="mta-tls-mode"')
    expect(html).not.toContain('TLS 证书链')
    expect(html).not.toContain('TLS 私钥')

    // The editable form only holds enabled/hostname/limits fields.
    expect(Object.keys(state.form).sort()).toEqual(
      ['enabled', 'hostname', 'max_message_mb', 'max_recipients', 'timeout_secs'].sort(),
    )
    wrapper.unmount()
  })

  it('validates hostname and numeric limits before calling the API', async () => {
    mocks.inboundConfig.mockReset()
    mocks.inboundConfig.mockResolvedValue(inbound)
    const wrapper = mountGateway()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    state.form.hostname = '   '
    await state.saveSettings()
    expect(mocks.message.warning).toHaveBeenCalledWith('请填写对外收信主机名')

    state.form.hostname = 'mx.example.test'
    state.form.max_recipients = 101
    await state.saveSettings()
    expect(mocks.message.warning).toHaveBeenCalledWith('单封邮件最多收件人需在 1 到 100 之间')

    state.form.max_recipients = 30
    state.form.timeout_secs = 5
    await state.saveSettings()
    expect(mocks.message.warning).toHaveBeenCalledWith('SMTP 会话超时需在 10 到 300 秒之间')

    expect(mocks.updateInboundConfig).not.toHaveBeenCalled()
    wrapper.unmount()
  })
})
