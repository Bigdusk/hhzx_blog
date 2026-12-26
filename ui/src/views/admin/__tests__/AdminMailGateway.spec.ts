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
  public_ip: '191.124.153.54',
  dns_guide: [
    { record_type: 'MX', host: '@', value: 'mail.hhzx.top', note: '优先级 10' },
    { record_type: 'A', host: 'mail', value: '191.124.153.54', note: '将收信主机名解析到本服务公网 IP' },
    { record_type: 'TXT', host: '@', value: 'v=spf1 ip4:191.124.153.54 ~all', note: 'SPF：声明本站公网 IP 可代表该域发信' },
    {
      record_type: 'TXT',
      host: '_dmarc',
      value: 'v=DMARC1; p=none; rua=mailto:admin@hhzx.top',
      note: 'DMARC 策略与汇总报告邮箱',
    },
    { record_type: 'PTR', host: '191.124.153.54', value: 'mail.hhzx.top', note: '反向解析应与 MX 主机名一致' },
  ],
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
    expect(guideText).toContain('当前版本未实现 DKIM 签名，暂不添加 DKIM 公钥记录；改用 SMTP 中继时 SPF 按中继商要求调整')
    expect(guideText).toContain('191.124.153.54')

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

  it('renders the service-provided dns_guide as a three-column table with notes', async () => {
    mocks.inboundConfig.mockReset()
    mocks.inboundConfig.mockResolvedValue(inbound)
    const wrapper = mountGateway()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    expect(state.dnsGuide).toEqual(inbound.dns_guide)
    expect(wrapper.findAll('.dns-table thead th').map((th) => th.text())).toEqual(['记录类型', '主机记录', '记录值'])
    const rows = wrapper.findAll('.dns-row')
    expect(rows).toHaveLength(5)
    expect(rows.map((row) => row.find('.dns-type').text())).toEqual(['MX', 'A', 'TXT', 'TXT', 'PTR'])
    expect(rows.map((row) => row.find('.dns-host').text())).toEqual(['@', 'mail', '@', '_dmarc', '191.124.153.54'])
    expect(rows.map((row) => row.find('.dns-value').text())).toEqual([
      'mail.hhzx.top',
      '191.124.153.54',
      'v=spf1 ip4:191.124.153.54 ~all',
      'v=DMARC1; p=none; rua=mailto:admin@hhzx.top',
      'mail.hhzx.top',
    ])
    expect(rows.map((row) => row.find('.dns-note').text())).toEqual(inbound.dns_guide.map((record) => record.note))
    expect(rows.every((row) => row.findAll('.copy-button').length === 1)).toBe(true)
    expect(wrapper.find('.guide-panel').text()).toContain('DKIM 公钥记录')
    wrapper.unmount()
  })

  it('treats server dns_guide as the single data source and refreshes it after saving', async () => {
    mocks.inboundConfig.mockReset()
    mocks.inboundConfig.mockResolvedValue({ ...inbound, dns_guide: [] })
    const updated = {
      ...inbound,
      hostname: 'mx2.example.test',
      public_ip: '203.0.113.9',
      dns_guide: [
        { record_type: 'MX', host: '@', value: 'mx2.example.test', note: '服务端返回的新 MX' },
        { record_type: 'A', host: 'mx2', value: '203.0.113.9', note: '服务端返回的新 A 记录' },
      ],
    }
    mocks.updateInboundConfig.mockResolvedValueOnce(updated)
    const wrapper = mountGateway()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    // No client-side fallback rows are invented when the server returns an empty guide.
    expect(wrapper.findAll('.dns-row')).toHaveLength(0)
    expect(wrapper.find('.dns-empty').text()).toContain('服务端暂未生成 DNS 记录')

    state.form.hostname = 'mx2.example.test'
    await state.saveSettings()
    await flushPromises()
    expect(mocks.updateInboundConfig).toHaveBeenCalledWith(expect.objectContaining({ hostname: 'mx2.example.test' }))
    const rows = wrapper.findAll('.dns-row')
    expect(rows).toHaveLength(2)
    expect(rows[0].find('.dns-value').text()).toBe('mx2.example.test')
    expect(rows[1].find('.dns-value').text()).toBe('203.0.113.9')
    expect(wrapper.find('.guide-domain').text()).toContain('example.test')
    wrapper.unmount()
  })

  it('copies a record value and silently ignores clipboard failures', async () => {
    mocks.inboundConfig.mockReset()
    mocks.inboundConfig.mockResolvedValue(inbound)
    const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    try {
      const wrapper = mountGateway()
      await flushPromises()
      const buttons = wrapper.findAll('.copy-button')
      await buttons[2].trigger('click')
      await flushPromises()
      expect(writeText).toHaveBeenCalledTimes(1)
      expect(writeText).toHaveBeenCalledWith('v=spf1 ip4:191.124.153.54 ~all')
      expect(wrapper.findAll('.copy-button')[2].text()).toContain('已复制')
      wrapper.unmount()

      writeText.mockRejectedValueOnce(new Error('clipboard denied'))
      const second = mountGateway()
      await flushPromises()
      await second.findAll('.copy-button')[0].trigger('click')
      await flushPromises()
      expect(second.findAll('.copy-button')[0].text()).toContain('复制')
      expect(second.findAll('.copy-button')[0].text()).not.toContain('已复制')
      expect(mocks.message.error).not.toHaveBeenCalled()
      second.unmount()
    } finally {
      if (original) Object.defineProperty(navigator, 'clipboard', original)
      else delete (navigator as unknown as Record<string, unknown>).clipboard
    }
  })
})
