import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { DiagnosticReport, SentMessageDetail } from '@/types'

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  request: vi.fn(),
}))

vi.mock('../http', () => ({
  default: { get: mocks.get },
  request: mocks.request,
}))

import { inboxApi } from '../index'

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
