import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { DiagnosticReport, MailRuntimeView, SentMessageDetail, UpdateMailRuntimePayload } from '@/types'

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  request: vi.fn(),
}))

vi.mock('../http', () => ({
  default: { get: mocks.get },
  request: mocks.request,
}))

import { inboxApi, mailboxApi } from '../index'

const report: DiagnosticReport = {
  status: 'ok',
  summary: '全部通过',
  checked_at: '2026-12-26T10:00:00Z',
  duration_ms: 1234,
  mailbox: null,
  delivery_mode: 'direct',
  checks: [],
  test_message_id: 42,
  test_subject: '[收发信自检] 测试',
}

describe('inboxApi diagnostics and attachments contract', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('calls POST /inbox/diagnostics with a per-request 45000ms timeout and returns the report', async () => {
    mocks.request.mockResolvedValueOnce(report)
    await expect(inboxApi.diagnose()).resolves.toEqual(report)
    expect(mocks.request).toHaveBeenCalledTimes(1)
    expect(mocks.request).toHaveBeenCalledWith({ url: '/inbox/diagnostics', method: 'POST', timeout: 45000 })
  })

  it('downloads inbox, sent and admin attachments as blobs through the shared http instance', async () => {
    const inboxBlob = new Blob(['inbox'], { type: 'application/pdf' })
    const sentBlob = new Blob(['sent'], { type: 'application/zip' })
    const adminBlob = new Blob(['admin'], { type: 'application/pdf' })
    mocks.get
      .mockResolvedValueOnce({ data: inboxBlob })
      .mockResolvedValueOnce({ data: sentBlob })
      .mockResolvedValueOnce({ data: adminBlob })

    await expect(inboxApi.downloadInboxAttachment(21, 5)).resolves.toBe(inboxBlob)
    expect(mocks.get).toHaveBeenNthCalledWith(1, '/inbox/messages/21/attachments/5', {
      responseType: 'blob',
      timeout: 60000,
    })

    await expect(inboxApi.downloadSentAttachment(11, 9)).resolves.toBe(sentBlob)
    expect(mocks.get).toHaveBeenNthCalledWith(2, '/inbox/sent/11/attachments/9', {
      responseType: 'blob',
      timeout: 60000,
    })

    await expect(inboxApi.adminDownloadAttachment(7, 21, 5)).resolves.toBe(adminBlob)
    expect(mocks.get).toHaveBeenNthCalledWith(3, '/admin/mailboxes/7/messages/21/attachments/5', {
      responseType: 'blob',
      timeout: 60000,
    })
  })

  it('keeps the enhanced send payload contract (body_html, body_text and attachments)', async () => {
    const detail = { id: 31, attachments: [] } as unknown as SentMessageDetail
    mocks.request.mockResolvedValueOnce(detail)
    const payload = {
      to: ['bob@example.org'],
      cc: [],
      bcc: [],
      subject: '富文本',
      body_text: '你好',
      body_html: '<p><b>你好</b></p>',
      attachments: [{ filename: '说明.txt', content_type: 'text/plain', data_base64: 'aGVsbG8=' }],
    }
    await expect(inboxApi.send(payload)).resolves.toBe(detail)
    expect(mocks.request).toHaveBeenCalledWith({ url: '/inbox/send', method: 'POST', data: payload })
  })
})

describe('mailboxApi delivery config contract', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('reads and updates /admin/mailboxes/delivery-config with the full runtime payload', async () => {
    const runtime: MailRuntimeView = {
      mode: 'relay',
      hostname: 'mail.hhzx.top',
      default_from: 'Hhzx Mail <no-reply@hhzx.top>',
      direct_port: 25,
      direct_mx_override: null,
      relay_host: 'smtp.example.com',
      relay_port: 587,
      relay_username: 'mailer',
      relay_password_configured: false,
      relay_starttls: true,
      public_ip: null,
      diagnostic_probe_domain: null,
      limits: {
        outbound_max_attachments: 2,
        outbound_max_total_mb: 1,
        inbound_max_attachments: 8,
        inbound_max_single_mb: 3,
        inbound_max_total_mb: 6,
      },
    }
    mocks.request.mockResolvedValueOnce(runtime)
    await expect(mailboxApi.deliveryConfig()).resolves.toEqual(runtime)
    expect(mocks.request).toHaveBeenNthCalledWith(1, {
      url: '/admin/mailboxes/delivery-config',
      method: 'GET',
    })

    const payload: UpdateMailRuntimePayload = {
      mode: 'relay',
      hostname: 'mail.hhzx.top',
      default_from: 'Hhzx Mail <no-reply@hhzx.top>',
      direct_port: 25,
      direct_mx_override: null,
      relay_host: 'smtp.example.com',
      relay_port: 587,
      relay_username: 'mailer',
      relay_password: 'only-write',
      relay_starttls: true,
      public_ip: '2001:db8::10',
      diagnostic_probe_domain: 'example.org',
      limits: runtime.limits,
    }
    mocks.request.mockResolvedValueOnce(runtime)
    await expect(mailboxApi.updateDeliveryConfig(payload)).resolves.toEqual(runtime)
    expect(mocks.request).toHaveBeenNthCalledWith(2, {
      url: '/admin/mailboxes/delivery-config',
      method: 'PUT',
      data: payload,
    })
  })
})
