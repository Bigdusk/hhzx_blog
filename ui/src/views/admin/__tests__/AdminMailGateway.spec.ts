import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { flushPromises, shallowMount } from '@vue/test-utils'
import type { MailRuntimeView, UpdateMailRuntimePayload } from '@/types'

const mocks = vi.hoisted(() => ({
  inboundConfig: vi.fn(),
  config: vi.fn(),
  updateInboundConfig: vi.fn(),
  deliveryConfig: vi.fn(),
  updateDeliveryConfig: vi.fn(),
  message: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
}))

vi.mock('@/api', () => ({
  mailboxApi: {
    inboundConfig: mocks.inboundConfig,
    config: mocks.config,
    updateInboundConfig: mocks.updateInboundConfig,
    deliveryConfig: mocks.deliveryConfig,
    updateDeliveryConfig: mocks.updateDeliveryConfig,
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

const runtime: MailRuntimeView = {
  mode: 'relay',
  hostname: 'mail.hhzx.top',
  default_from: 'Hhzx Mail <no-reply@hhzx.top>',
  direct_port: 25,
  direct_mx_override: null,
  relay_host: 'smtp.example.com',
  relay_port: 587,
  relay_username: 'mailer',
  relay_password_configured: true,
  relay_starttls: true,
  public_ip: '191.124.153.54',
  diagnostic_probe_domain: 'qq.com',
  limits: {
    outbound_max_attachments: 10,
    outbound_max_total_mb: 8,
    inbound_max_attachments: 20,
    inbound_max_single_mb: 10,
    inbound_max_total_mb: 16,
  },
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

async function mountLoadedGateway() {
  mocks.inboundConfig.mockReset()
  mocks.inboundConfig.mockResolvedValue(inbound)
  const wrapper = mountGateway()
  await flushPromises()
  const state = (wrapper.vm as any).$.setupState
  return { wrapper, state }
}

describe('AdminMailGateway pure Rust ESMTP settings', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.inboundConfig.mockReset()
    mocks.updateInboundConfig.mockReset()
    mocks.inboundConfig.mockRejectedValueOnce(new Error('load failed'))
    mocks.config.mockResolvedValue({ domain: 'example.test', auto_assign: true })
    mocks.updateInboundConfig.mockResolvedValue(inbound)
    mocks.deliveryConfig.mockReset()
    mocks.updateDeliveryConfig.mockReset()
    mocks.deliveryConfig.mockResolvedValue(runtime)
    mocks.updateDeliveryConfig.mockResolvedValue(runtime)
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

  it('loads inbound, policy and delivery config together and refuses to save delivery defaults after a load failure', async () => {
    mocks.inboundConfig.mockReset()
    mocks.inboundConfig.mockResolvedValue(inbound)
    mocks.deliveryConfig.mockReset()
    mocks.deliveryConfig.mockRejectedValueOnce(new Error('delivery config unavailable'))

    const wrapper = mountGateway()
    await flushPromises()
    const state = (wrapper.vm as any).$.setupState

    expect(mocks.inboundConfig).toHaveBeenCalledTimes(1)
    expect(mocks.config).toHaveBeenCalledTimes(1)
    expect(mocks.deliveryConfig).toHaveBeenCalledTimes(1)
    expect(state.loadError).toBe(true)
    expect(state.loading).toBe(false)
    expect(state.status).toBeNull()
    expect(state.runtime).toBeNull()
    expect(state.deliveryFormDisabled).toBe(true)
    expect(wrapper.find('.delivery-unavailable').exists()).toBe(true)

    await state.saveDelivery()
    expect(mocks.updateDeliveryConfig).not.toHaveBeenCalled()
    expect(mocks.message.warning).toHaveBeenCalledWith(expect.stringContaining('重试'))

    mocks.deliveryConfig.mockResolvedValueOnce(runtime)
    await state.loadSettings()
    await flushPromises()
    expect(state.loadError).toBe(false)
    expect(state.status).toMatchObject({ hostname: 'mx.example.test' })
    expect(state.runtime).toEqual(runtime)
    expect(state.deliveryFormDisabled).toBe(false)
    expect(state.deliveryForm).toMatchObject({
      mode: 'relay',
      hostname: 'mail.hhzx.top',
      default_from: 'Hhzx Mail <no-reply@hhzx.top>',
      direct_port: 25,
      direct_mx_override: '',
      relay_host: 'smtp.example.com',
      relay_port: 587,
      relay_username: 'mailer',
      relay_starttls: true,
      public_ip: '191.124.153.54',
      diagnostic_probe_domain: 'qq.com',
      outbound_max_attachments: 10,
      outbound_max_total_mb: 8,
      inbound_max_attachments: 20,
      inbound_max_single_mb: 10,
      inbound_max_total_mb: 16,
    })
    expect(state.relayPassword).toBe('')
    expect(state.clearRelayPassword).toBe(false)
    expect(state.relayPasswordConfigured).toBe(true)
    expect(state.relayPasswordPlaceholder).toBe('已保存，留空保持不变')

    const panelText = wrapper.find('.delivery-panel').text()
    expect(panelText).toContain('发信通道与诊断配置')
    expect(panelText).toContain('数据库')
    expect(panelText).toContain('无需编辑')
    expect(panelText).toContain('立即生效')
    expect(wrapper.find('.delivery-intro').text()).toContain('.env')
    expect(wrapper.find('.delivery-relay-fields').exists()).toBe(true)
    expect(wrapper.find('.delivery-direct-fields').exists()).toBe(false)
    expect(wrapper.find('.delivery-outbox-fields').exists()).toBe(false)
    expect(wrapper.find('.delivery-panel').text()).not.toContain('后端可配置')
    expect(wrapper.find('.guide-panel').text()).not.toContain('本页不配置外发通道')
    wrapper.unmount()
  })

  it('saves direct mode with normalized payload, all limits and no password fields', async () => {
    const { wrapper, state } = await mountLoadedGateway()
    state.deliveryForm.mode = 'direct'
    await nextTick()

    expect(wrapper.findAll('.delivery-mode-option')).toHaveLength(3)
    expect(wrapper.findAll('.delivery-mode-option').map((button) => button.text())).toEqual([
      expect.stringContaining('Lettre MX 直投'),
      expect.stringContaining('认证 SMTP 中继'),
      expect.stringContaining('仅记录'),
    ])
    expect(wrapper.findAll('.delivery-mode-option')[0].attributes('aria-checked')).toBe('true')
    expect(wrapper.find('.delivery-direct-fields').exists()).toBe(true)
    expect(wrapper.find('.delivery-relay-fields').exists()).toBe(false)
    expect(wrapper.find('.delivery-outbox-fields').exists()).toBe(false)
    expect(wrapper.find('.advanced-toggle').attributes('aria-expanded')).toBe('false')
    expect(wrapper.find('.delivery-limit-grid.inbound-grid').findAll('.delivery-limit-field')).toHaveLength(3)
    expect(wrapper.findAll('.delivery-limit-field')).toHaveLength(5)

    const limits = {
      outbound_max_attachments: 3,
      outbound_max_total_mb: 2,
      inbound_max_attachments: 5,
      inbound_max_single_mb: 4,
      inbound_max_total_mb: 9,
    }
    Object.assign(state.deliveryForm, {
      mode: 'direct',
      hostname: '  MAIL2.Hhzx.Top  ',
      default_from: '  Hhzx Blog <no-reply@hhzx.top>  ',
      direct_port: 2525,
      direct_mx_override: '  192.0.2.25  ',
      relay_host: '',
      relay_port: 587,
      relay_username: '',
      relay_starttls: true,
      public_ip: ' 2001:db8::10 ',
      diagnostic_probe_domain: '   ',
      ...limits,
    })
    const updatedRuntime: MailRuntimeView = {
      ...runtime,
      mode: 'direct',
      hostname: 'mail2.hhzx.top',
      default_from: 'Hhzx Blog <no-reply@hhzx.top>',
      direct_port: 2525,
      direct_mx_override: '192.0.2.25',
      relay_host: '',
      relay_port: 587,
      relay_username: null,
      relay_password_configured: false,
      relay_starttls: true,
      public_ip: '2001:db8::10',
      diagnostic_probe_domain: null,
      limits,
    }
    mocks.updateDeliveryConfig.mockResolvedValueOnce(updatedRuntime)

    await state.saveDelivery()
    await flushPromises()
    expect(mocks.updateDeliveryConfig).toHaveBeenCalledTimes(1)
    const payload = mocks.updateDeliveryConfig.mock.calls[0][0] as UpdateMailRuntimePayload
    expect(payload).toEqual({
      mode: 'direct',
      hostname: 'mail2.hhzx.top',
      default_from: 'Hhzx Blog <no-reply@hhzx.top>',
      direct_port: 2525,
      direct_mx_override: '192.0.2.25',
      relay_host: '',
      relay_port: 587,
      relay_username: null,
      relay_starttls: true,
      public_ip: '2001:db8::10',
      diagnostic_probe_domain: null,
      limits,
    })
    expect(payload).not.toHaveProperty('relay_password_configured')
    expect(payload).not.toHaveProperty('relay_password')
    expect(payload).not.toHaveProperty('clear_relay_password')
    expect(state.runtime).toEqual(updatedRuntime)
    expect(state.runtime?.relay_password_configured).toBe(false)
    expect(state.deliveryForm).toMatchObject({
      mode: 'direct',
      hostname: 'mail2.hhzx.top',
      direct_port: 2525,
      direct_mx_override: '192.0.2.25',
      public_ip: '2001:db8::10',
      diagnostic_probe_domain: '',
      ...limits,
    })
    expect(state.savingDelivery).toBe(false)
    expect(mocks.message.success).toHaveBeenCalledWith('发信与诊断配置已保存并立即生效')
    // 独立保存成功后重新拉取 inbound config（用于刷新 DNS 检查清单）。
    expect(mocks.inboundConfig).toHaveBeenCalledTimes(2)
    expect(mocks.updateInboundConfig).not.toHaveBeenCalled()

    state.deliveryForm.mode = 'outbox'
    await nextTick()
    expect(wrapper.find('.delivery-outbox-fields').exists()).toBe(true)
    expect(wrapper.find('.delivery-direct-fields').exists()).toBe(false)
    expect(wrapper.find('.delivery-relay-fields').exists()).toBe(false)
    expect(wrapper.find('.delivery-outbox-fields').text()).toContain('不外发到外部域')
    wrapper.unmount()
  })

  it('keeps a saved relay password when blank, writes a new one without echoing, and clears it only when requested', async () => {
    const { wrapper, state } = await mountLoadedGateway()
    expect(state.relayPasswordPlaceholder).toBe('已保存，留空保持不变')
    state.deliveryForm.relay_host = '  SMTP.Relay.Test  '
    state.deliveryForm.relay_port = 465
    state.deliveryForm.relay_username = ' relay-user '
    state.deliveryForm.relay_starttls = false
    state.deliveryForm.public_ip = ''
    state.deliveryForm.diagnostic_probe_domain = ' example.org '
    const updatedRelay: MailRuntimeView = {
      ...runtime,
      relay_host: 'smtp.relay.test',
      relay_port: 465,
      relay_username: 'relay-user',
      relay_starttls: false,
      public_ip: null,
      diagnostic_probe_domain: 'example.org',
      relay_password_configured: true,
    }
    mocks.updateDeliveryConfig.mockResolvedValueOnce(updatedRelay)
    await state.saveDelivery()
    await flushPromises()

    expect(mocks.updateDeliveryConfig).toHaveBeenCalledTimes(1)
    let payload = mocks.updateDeliveryConfig.mock.calls[0][0] as UpdateMailRuntimePayload
    expect(payload).toMatchObject({
      mode: 'relay',
      relay_host: 'smtp.relay.test',
      relay_port: 465,
      relay_username: 'relay-user',
      relay_starttls: false,
      public_ip: null,
      diagnostic_probe_domain: 'example.org',
    })
    expect(payload).not.toHaveProperty('relay_password')
    expect(payload).not.toHaveProperty('clear_relay_password')
    expect(payload).not.toHaveProperty('relay_password_configured')
    expect(state.relayPassword).toBe('')
    expect(state.clearRelayPassword).toBe(false)
    expect(state.relayPasswordConfigured).toBe(true)
    expect(state.relayPasswordPlaceholder).toBe('已保存，留空保持不变')

    // 输入新密码：仅写字段提交，成功后清空输入框。
    state.relayPassword = 'smtp-password-secret'
    mocks.updateDeliveryConfig.mockResolvedValueOnce({ ...updatedRelay, relay_password_configured: true })
    await state.saveDelivery()
    await flushPromises()
    payload = mocks.updateDeliveryConfig.mock.calls[1][0] as UpdateMailRuntimePayload
    expect(payload.relay_password).toBe('smtp-password-secret')
    expect(payload).not.toHaveProperty('clear_relay_password')
    expect(state.relayPassword).toBe('')
    expect(state.clearRelayPassword).toBe(false)

    // 清除已保存密码：发送 clear_relay_password=true 一次，不发送密码字段；成功后开关复位、configured 变 false。
    state.clearRelayPassword = true
    state.relayPassword = 'ignored-when-clearing'
    await nextTick()
    mocks.updateDeliveryConfig.mockResolvedValueOnce({ ...updatedRelay, relay_password_configured: false })
    await state.saveDelivery()
    await flushPromises()
    payload = mocks.updateDeliveryConfig.mock.calls[2][0] as UpdateMailRuntimePayload
    expect(payload.clear_relay_password).toBe(true)
    expect(payload).not.toHaveProperty('relay_password')
    expect(JSON.stringify(payload)).not.toContain('ignored-when-clearing')
    expect(state.relayPassword).toBe('')
    expect(state.clearRelayPassword).toBe(false)
    expect(state.relayPasswordConfigured).toBe(false)
    expect(state.relayPasswordPlaceholder).toBe('未设置')
    expect(wrapper.find('.relay-clear-card').classes()).not.toContain('configured')

    // 后续保存不再携带清除标志（只清一次）；失败的保存不清空正在输入的密码。
    mocks.updateDeliveryConfig.mockResolvedValueOnce({ ...updatedRelay, relay_password_configured: false })
    await state.saveDelivery()
    await flushPromises()
    payload = mocks.updateDeliveryConfig.mock.calls[3][0] as UpdateMailRuntimePayload
    expect(payload).not.toHaveProperty('clear_relay_password')
    expect(payload).not.toHaveProperty('relay_password')

    state.relayPassword = 'keep-on-failure'
    mocks.updateDeliveryConfig.mockRejectedValueOnce(new Error('relay rejected'))
    const successCallsBefore = mocks.message.success.mock.calls.length
    await state.saveDelivery()
    await flushPromises()
    expect(state.relayPassword).toBe('keep-on-failure')
    expect(state.savingDelivery).toBe(false)
    expect(mocks.message.success.mock.calls.length).toBe(successCallsBefore)
    wrapper.unmount()
  })

  it('refreshes inboundConfig and the DNS table after saving public_ip, and shows placeholder guidance when cleared', async () => {
    const { wrapper, state } = await mountLoadedGateway()
    expect(mocks.inboundConfig).toHaveBeenCalledTimes(1)
    expect(wrapper.find('.dns-missing-ip').exists()).toBe(false)

    state.deliveryForm.public_ip = ' 203.0.113.9 '
    const updatedRuntime: MailRuntimeView = { ...runtime, public_ip: '203.0.113.9' }
    const refreshedInbound = {
      ...inbound,
      public_ip: '203.0.113.9',
      dns_guide: [
        { record_type: 'MX', host: '@', value: 'mail.hhzx.top', note: '优先级 10' },
        { record_type: 'A', host: 'mail', value: '203.0.113.9', note: '新的 A 记录' },
        { record_type: 'PTR', host: '203.0.113.9', value: 'mail.hhzx.top', note: '新的 PTR 记录' },
      ],
    }
    mocks.updateDeliveryConfig.mockResolvedValueOnce(updatedRuntime)
    mocks.inboundConfig.mockResolvedValueOnce(refreshedInbound)
    await state.saveDelivery()
    await flushPromises()

    expect((mocks.updateDeliveryConfig.mock.calls[0][0] as UpdateMailRuntimePayload).public_ip).toBe('203.0.113.9')
    expect(mocks.inboundConfig).toHaveBeenCalledTimes(2)
    expect(state.runtime?.public_ip).toBe('203.0.113.9')
    expect(state.status?.public_ip).toBe('203.0.113.9')
    expect(wrapper.findAll('.dns-row').map((row) => row.find('.dns-value').text())).toEqual([
      'mail.hhzx.top',
      '203.0.113.9',
      'mail.hhzx.top',
    ])
    expect(wrapper.find('.guide-panel').text()).toContain('203.0.113.9')
    expect(wrapper.find('.dns-missing-ip').exists()).toBe(false)

    // 清空公网 IP：payload 发送 null，重新拉取 inbound config 后展示服务端占位记录和 UI 占位说明。
    state.deliveryForm.public_ip = ''
    const clearedRuntime: MailRuntimeView = { ...runtime, public_ip: null }
    const clearedInbound = {
      ...inbound,
      public_ip: null,
      dns_guide: [
        { record_type: 'MX', host: '@', value: 'mail.hhzx.top', note: '优先级 10' },
        { record_type: 'A', host: 'mail', value: '<服务器公网IP>', note: '尚未设置公网 IP，当前为服务端占位说明' },
        { record_type: 'TXT', host: '@', value: 'v=spf1 ip4:<服务器公网IP> ~all', note: 'SPF 占位说明' },
        { record_type: 'PTR', host: '<服务器公网IP>', value: 'mail.hhzx.top', note: 'PTR 占位说明' },
      ],
    }
    mocks.updateDeliveryConfig.mockResolvedValueOnce(clearedRuntime)
    mocks.inboundConfig.mockResolvedValueOnce(clearedInbound)
    await state.saveDelivery()
    await flushPromises()

    expect((mocks.updateDeliveryConfig.mock.calls[1][0] as UpdateMailRuntimePayload).public_ip).toBeNull()
    expect(mocks.inboundConfig).toHaveBeenCalledTimes(3)
    expect(state.runtime?.public_ip).toBeNull()
    expect(state.deliveryForm.public_ip).toBe('')
    expect(state.status?.public_ip).toBeNull()
    expect(wrapper.findAll('.dns-row').map((row) => row.find('.dns-value').text())).toContain('<服务器公网IP>')
    const placeholderNote = wrapper.find('.dns-missing-ip')
    expect(placeholderNote.exists()).toBe(true)
    expect(placeholderNote.text()).toContain('尚未设置服务器公网 IP')
    expect(placeholderNote.text()).toContain('发信通道与诊断配置')
    expect(placeholderNote.text()).toContain('自动刷新')
    expect(wrapper.find('.guide-panel').text()).toContain('尚未设置公网 IP')
    wrapper.unmount()
  })

  it('blocks invalid delivery fields and limits before any API request', async () => {
    const { wrapper, state } = await mountLoadedGateway()
    const invalidCases: Array<{ label: string; mutate: () => void; restore: () => void; warning: string }> = [
      {
        label: 'outbound count 0',
        mutate: () => (state.deliveryForm.outbound_max_attachments = 0),
        restore: () => (state.deliveryForm.outbound_max_attachments = 10),
        warning: '外发附件数量上限',
      },
      {
        label: 'outbound count null',
        mutate: () => (state.deliveryForm.outbound_max_attachments = null),
        restore: () => (state.deliveryForm.outbound_max_attachments = 10),
        warning: '外发附件数量上限',
      },
      {
        label: 'outbound count 51',
        mutate: () => (state.deliveryForm.outbound_max_attachments = 51),
        restore: () => (state.deliveryForm.outbound_max_attachments = 10),
        warning: '外发附件数量上限',
      },
      {
        label: 'outbound total 13 MB',
        mutate: () => (state.deliveryForm.outbound_max_total_mb = 13),
        restore: () => (state.deliveryForm.outbound_max_total_mb = 8),
        warning: '1 到 12 MB',
      },
      {
        label: 'outbound total null',
        mutate: () => (state.deliveryForm.outbound_max_total_mb = null),
        restore: () => (state.deliveryForm.outbound_max_total_mb = 8),
        warning: '外发附件合计上限',
      },
      {
        label: 'inbound count 101',
        mutate: () => (state.deliveryForm.inbound_max_attachments = 101),
        restore: () => (state.deliveryForm.inbound_max_attachments = 20),
        warning: '入站附件数量上限',
      },
      {
        label: 'inbound single 51 MB',
        mutate: () => (state.deliveryForm.inbound_max_single_mb = 51),
        restore: () => (state.deliveryForm.inbound_max_single_mb = 10),
        warning: '入站单个附件上限',
      },
      {
        label: 'inbound single 0',
        mutate: () => (state.deliveryForm.inbound_max_single_mb = 0),
        restore: () => (state.deliveryForm.inbound_max_single_mb = 10),
        warning: '入站单个附件上限',
      },
      {
        label: 'inbound total 0',
        mutate: () => (state.deliveryForm.inbound_max_total_mb = 0),
        restore: () => (state.deliveryForm.inbound_max_total_mb = 16),
        warning: '入站附件合计上限',
      },
      {
        label: 'inbound total 101',
        mutate: () => (state.deliveryForm.inbound_max_total_mb = 101),
        restore: () => (state.deliveryForm.inbound_max_total_mb = 16),
        warning: '入站附件合计上限',
      },
      {
        label: 'inbound single greater than total',
        mutate: () => {
          state.deliveryForm.inbound_max_single_mb = 20
          state.deliveryForm.inbound_max_total_mb = 16
        },
        restore: () => {
          state.deliveryForm.inbound_max_single_mb = 10
          state.deliveryForm.inbound_max_total_mb = 16
        },
        warning: '不能大于入站附件合计上限',
      },
      {
        label: 'invalid hostname',
        mutate: () => (state.deliveryForm.hostname = 'not a domain'),
        restore: () => (state.deliveryForm.hostname = 'mail.hhzx.top'),
        warning: '完整域名',
      },
      {
        label: 'direct port 0',
        mutate: () => (state.deliveryForm.direct_port = 0),
        restore: () => (state.deliveryForm.direct_port = 25),
        warning: 'MX 直投端口',
      },
      {
        label: 'direct port null',
        mutate: () => (state.deliveryForm.direct_port = null),
        restore: () => (state.deliveryForm.direct_port = 25),
        warning: 'MX 直投端口',
      },
      {
        label: 'relay port out of range',
        mutate: () => (state.deliveryForm.relay_port = 70000),
        restore: () => (state.deliveryForm.relay_port = 587),
        warning: 'SMTP 中继端口',
      },
      {
        label: 'invalid default_from',
        mutate: () => (state.deliveryForm.default_from = 'Hhzx Mail <not-an-email>'),
        restore: () => (state.deliveryForm.default_from = 'Hhzx Mail <no-reply@hhzx.top>'),
        warning: '默认发件人',
      },
      {
        label: 'relay host with protocol',
        mutate: () => (state.deliveryForm.relay_host = 'smtp://smtp.example.com'),
        restore: () => (state.deliveryForm.relay_host = 'smtp.example.com'),
        warning: '不要包含协议和路径',
      },
      {
        label: 'relay host empty',
        mutate: () => (state.deliveryForm.relay_host = '   '),
        restore: () => (state.deliveryForm.relay_host = 'smtp.example.com'),
        warning: 'SMTP 中继主机不能为空',
      },
      {
        label: 'mx override with path',
        mutate: () => (state.deliveryForm.direct_mx_override = 'mx.example.test/path'),
        restore: () => (state.deliveryForm.direct_mx_override = ''),
        warning: '受控 MX 路由',
      },
      {
        label: 'invalid public_ip',
        mutate: () => (state.deliveryForm.public_ip = '999.300.1.1'),
        restore: () => (state.deliveryForm.public_ip = '191.124.153.54'),
        warning: '公网 IP',
      },
      {
        label: 'invalid probe domain',
        mutate: () => (state.deliveryForm.diagnostic_probe_domain = 'not a domain'),
        restore: () => (state.deliveryForm.diagnostic_probe_domain = 'qq.com'),
        warning: '抽样域名',
      },
    ]

    for (const item of invalidCases) {
      item.mutate()
      await state.saveDelivery()
      expect(mocks.updateDeliveryConfig, item.label).not.toHaveBeenCalled()
      expect(mocks.message.warning, item.label).toHaveBeenLastCalledWith(expect.stringContaining(item.warning))
      expect(state.savingDelivery, item.label).toBe(false)
      item.restore()
    }
    expect(mocks.updateDeliveryConfig).not.toHaveBeenCalled()
    wrapper.unmount()
  })
})
