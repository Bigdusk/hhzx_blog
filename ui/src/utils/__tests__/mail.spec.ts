import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  DELIVERY_MODE_META,
  DIAGNOSTIC_CHECK_META,
  DIAGNOSTIC_STATUS_META,
  EDITOR_FONT_SIZES,
  EMOJI_OPTIONS,
  FONT_FAMILY_OPTIONS,
  FONT_SIZE_OPTIONS,
  BLOCK_FORMAT_OPTIONS,
  MAX_ATTACHMENT_TOTAL_BYTES,
  MAX_ATTACHMENTS,
  SENT_STATUS_META,
  attachmentSummary,
  buildLinkHref,
  canRetrySent,
  diagnosticCheckMeta,
  diagnosticStatusMeta,
  deliveryModeMeta,
  describeSentResult,
  fileToBase64,
  formatBytes,
  formatMegabyteLimit,
  hasComposeContent,
  isSafeLinkHref,
  planAttachmentAddition,
  parseMailAddresses,
  readEditableText,
  sentStatusMeta,
  triggerBlobDownload,
} from '../mail'

describe('mail address parsing', () => {
  it('splits recipients on commas, semicolons, whitespace and full-width separators', () => {
    expect(
      parseMailAddresses(
        ' alice@example.com,bob@example.org; carol@example.net\n dave@example.com，eve@example.org；frank@example.net、grace@example.com\t heidi@example.org ',
      ),
    ).toEqual([
      'alice@example.com',
      'bob@example.org',
      'carol@example.net',
      'dave@example.com',
      'eve@example.org',
      'frank@example.net',
      'grace@example.com',
      'heidi@example.org',
    ])
  })

  it('returns an empty array for blank input and tolerates repeated separators', () => {
    expect(parseMailAddresses('')).toEqual([])
    expect(parseMailAddresses('  , ; \n\t ')).toEqual([])
    expect(parseMailAddresses(null)).toEqual([])
    expect(parseMailAddresses(undefined)).toEqual([])
    expect(parseMailAddresses('a@example.com,, ; b@example.org')).toEqual(['a@example.com', 'b@example.org'])
  })
})

describe('delivery mode description', () => {
  it('maps direct / relay / outbox to the user-facing labels', () => {
    expect(deliveryModeMeta('direct').label).toBe('Lettre MX直投')
    expect(deliveryModeMeta('relay').label).toBe('SMTP中继')
    expect(deliveryModeMeta('outbox').label).toBe('仅记录')
    expect(Object.keys(DELIVERY_MODE_META)).toEqual(['direct', 'relay', 'outbox'])
  })

  it('falls back safely for unknown modes', () => {
    expect(deliveryModeMeta('something-else').label).toBe('未知')
    expect(deliveryModeMeta(undefined).label).toBe('未知')
  })
})

describe('sent message status handling', () => {
  it('labels every backend status and only allows retry for failed / outbox', () => {
    expect(sentStatusMeta('pending').label).toBe('待投递')
    expect(sentStatusMeta('outbox').label).toBe('已写入发件箱/待投递')
    expect(sentStatusMeta('sent').label).toBe('已发送')
    expect(sentStatusMeta('failed').label).toBe('发送失败')
    expect(sentStatusMeta('bounced').label).toBe('已退信')
    expect(Object.keys(SENT_STATUS_META)).toEqual(['pending', 'outbox', 'sent', 'failed', 'bounced'])
    expect(canRetrySent('outbox')).toBe(true)
    expect(canRetrySent('failed')).toBe(true)
    expect(canRetrySent('pending')).toBe(false)
    expect(canRetrySent('sent')).toBe(false)
    expect(canRetrySent('bounced')).toBe(false)
    expect(canRetrySent('mystery')).toBe(false)
    expect(sentStatusMeta('mystery')).toEqual({ label: 'mystery', tagType: 'default', canRetry: false })
  })

  it('describes sent results and shows the outbox-only warning', () => {
    expect(describeSentResult('sent')).toMatchObject({ title: '已发送', tone: 'success' })
    const outbox = describeSentResult('outbox')
    expect(outbox.title).toBe('已写入发件箱/待投递')
    expect(outbox.detail).toContain('服务器未配置外发通道，仅本站用户可收到')
    expect(outbox.tone).toBe('warning')
  })

  it('surfaces the backend error reason for failed and bounced messages', () => {
    const failed = describeSentResult('failed', '550 5.1.1 mailbox unavailable')
    expect(failed.title).toBe('发送失败')
    expect(failed.detail).toBe('550 5.1.1 mailbox unavailable')
    expect(failed.tone).toBe('error')
    const bounced = describeSentResult('bounced', '550 5.1.1 user unknown')
    expect(bounced.title).toBe('已退信')
    expect(bounced.detail).toBe('550 5.1.1 user unknown')
    expect(bounced.tone).toBe('error')
    // Missing reasons still produce a readable message instead of an empty result panel.
    expect(describeSentResult('failed', '   ').detail).toContain('邮件投递失败')
    expect(describeSentResult('bounced', null).detail).toContain('退信')
    expect(describeSentResult('pending').tone).toBe('info')
  })
})

describe('attachment helpers', () => {
  it('formats byte sizes and attachment summaries', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(1023)).toBe('1023 B')
    expect(formatBytes(1536)).toBe('1.5 KB')
    expect(formatBytes(1024 * 1024)).toBe('1.00 MB')
    expect(formatBytes(-1)).toBe('—')
    expect(formatBytes(Number.NaN)).toBe('—')
    expect(attachmentSummary(0, 0)).toBe('附件 0 个 · 合计 0 B / 8 MB')
    expect(attachmentSummary(2, 1024 * 1024 + 512 * 1024)).toBe('附件 2 个 · 合计 1.50 MB / 8 MB')
  })

  it('accepts zero-byte files and rejects only the items that would exceed count or total size limits', () => {
    expect(MAX_ATTACHMENTS).toBe(10)
    expect(MAX_ATTACHMENT_TOTAL_BYTES).toBe(8 * 1024 * 1024)

    const zero = planAttachmentAddition([], [{ name: '空文件.txt', size: 0 }])
    expect(zero.accepted).toEqual([0])
    expect(zero.rejected).toEqual([])
    expect(zero.totalBytes).toBe(0)

    const existingEight = Array.from({ length: 8 }, (_, index) => ({ name: `已有${index}.txt`, size: 10 }))
    const countPlan = planAttachmentAddition(
      existingEight.map((item) => item.size),
      [
        { name: '第九个.txt', size: 10 },
        { name: '第十个.txt', size: 10 },
        { name: '第十一个.txt', size: 10 },
        { name: '第十二个.txt', size: 10 },
      ],
    )
    expect(countPlan.accepted).toEqual([0, 1])
    expect(countPlan.rejected.map((item) => item.reason)).toEqual(['count', 'count'])
    expect(countPlan.count).toBe(10)
    expect(countPlan.warnings[0]).toContain('最多添加 10 个附件')
    expect(countPlan.warnings[0]).toContain('第十一个.txt')

    const sevenMb = 7 * 1024 * 1024
    const sizePlan = planAttachmentAddition(
      [sevenMb],
      [
        { name: '太大.bin', size: 2 * 1024 * 1024 },
        { name: '刚好可以.txt', size: 512 * 1024 },
        { name: '再加就超了.bin', size: 2 * 1024 * 1024 },
      ],
    )
    expect(sizePlan.accepted).toEqual([1])
    expect(sizePlan.rejected.map((item) => [item.name, item.reason])).toEqual([
      ['太大.bin', 'size'],
      ['再加就超了.bin', 'size'],
    ])
    expect(sizePlan.totalBytes).toBe(sevenMb + 512 * 1024)
    expect(sizePlan.warnings.some((warning) => warning.includes('附件合计不能超过 8 MB'))).toBe(true)

    const exact = planAttachmentAddition([MAX_ATTACHMENT_TOTAL_BYTES - 1], [{ name: '最后一个字节.bin', size: 1 }])
    expect(exact.accepted).toEqual([0])
    expect(exact.totalBytes).toBe(MAX_ATTACHMENT_TOTAL_BYTES)
    const over = planAttachmentAddition([], [{ name: '超限.bin', size: MAX_ATTACHMENT_TOTAL_BYTES + 1 }])
    expect(over.accepted).toEqual([])
    expect(over.rejected[0].reason).toBe('size')
  })

  it('reads UTF-8 files into pure base64 without the data URL prefix', async () => {
    const file = new File(['你好 mail'], '中文 附件.txt', { type: 'text/plain' })
    const base64 = await fileToBase64(file)
    expect(base64).toBe('5L2g5aW9IG1haWw=')
    expect(base64.startsWith('data:')).toBe(false)
    expect(await fileToBase64(new File([], 'empty.txt', { type: 'text/plain' }))).toBe('')
  })

  it('honors backend-provided attachment count / total limits instead of hardcoded defaults', () => {
    expect(formatMegabyteLimit()).toBe('8 MB')
    expect(formatMegabyteLimit(1024 * 1024)).toBe('1 MB')
    expect(formatMegabyteLimit(12 * 1024 * 1024)).toBe('12 MB')
    expect(attachmentSummary(1, 512 * 1024, 1024 * 1024)).toBe('附件 1 个 · 合计 512.0 KB / 1 MB')
    expect(attachmentSummary(2, 3 * 1024 * 1024, 12 * 1024 * 1024)).toBe('附件 2 个 · 合计 3.00 MB / 12 MB')

    const oneMb = 1024 * 1024
    const plan = planAttachmentAddition(
      [],
      [
        { name: '已占 600K.bin', size: 600 * 1024 },
        { name: '超出 1MB 上限.bin', size: 600 * 1024 },
        { name: '小文件.txt', size: 10 * 1024 },
        { name: '第三个.txt', size: 1 },
      ],
      { maxAttachments: 2, maxTotalBytes: oneMb },
    )
    expect(plan.accepted).toEqual([0, 2])
    expect(plan.rejected.map((item) => [item.name, item.reason, item.message])).toEqual([
      ['超出 1MB 上限.bin', 'size', '附件合计不能超过 1 MB'],
      ['第三个.txt', 'count', '最多添加 2 个附件'],
    ])
    expect(plan.count).toBe(2)
    expect(plan.totalBytes).toBe(610 * 1024)
    expect(plan.warnings).toEqual([
      '最多添加 2 个附件，已忽略：第三个.txt',
      '附件合计不能超过 1 MB，已忽略：超出 1MB 上限.bin',
    ])

    const exactCustom = planAttachmentAddition([oneMb - 1], [{ name: '最后 1 字节.bin', size: 1 }], {
      maxAttachments: 2,
      maxTotalBytes: oneMb,
    })
    expect(exactCustom.accepted).toEqual([0])
    expect(exactCustom.totalBytes).toBe(oneMb)
    const overCustom = planAttachmentAddition([], [{ name: '超过 1MB.bin', size: oneMb + 1 }], {
      maxAttachments: 2,
      maxTotalBytes: oneMb,
    })
    expect(overCustom.accepted).toEqual([])
    expect(overCustom.warnings[0]).toContain('附件合计不能超过 1 MB')
  })

  it('treats whitespace-only bodies as empty unless an attachment is present', () => {
    expect(hasComposeContent('', 0)).toBe(false)
    expect(hasComposeContent('   \n\t\u00a0\u200b ', 0)).toBe(false)
    expect(hasComposeContent('  hello  ', 0)).toBe(true)
    expect(hasComposeContent('', 1)).toBe(true)
    expect(hasComposeContent('   ', 2)).toBe(true)
  })

  it('reads editable plain text safely in environments without innerText', () => {
    const element = document.createElement('div')
    element.innerHTML = '<b>粗体</b> 文本'
    expect(readEditableText(element)).toContain('文本')
  })
})

describe('link URL validation', () => {
  it('adds https:// to protocol-less addresses and keeps explicit safe protocols', () => {
    expect(buildLinkHref('example.com/docs')).toEqual({ ok: true, href: 'https://example.com/docs' })
    expect(buildLinkHref('  www.example.com  ')).toEqual({ ok: true, href: 'https://www.example.com/' })
    expect(buildLinkHref('example.com:8080/path')).toEqual({ ok: true, href: 'https://example.com:8080/path' })
    expect(buildLinkHref('https://example.com/a?b=1')).toEqual({ ok: true, href: 'https://example.com/a?b=1' })
    expect(buildLinkHref('http://example.com')).toEqual({ ok: true, href: 'http://example.com/' })
    expect(buildLinkHref('mailto:alice@example.com')).toEqual({ ok: true, href: 'mailto:alice@example.com' })
    expect(buildLinkHref('tel:+86 138-0013-8000')).toEqual({ ok: true, href: 'tel:+86138-0013-8000' })
  })

  it('rejects javascript:, data: and other unsafe or malformed addresses', () => {
    for (const bad of [
      '',
      '   ',
      'javascript:alert(1)',
      'JaVaScRiPt:alert(1)',
      'java script:alert(1)',
      'data:text/html,<script>alert(1)</script>',
      'vbscript:msgbox(1)',
      'file:///etc/passwd',
      '//evil.example/x',
      'https://',
      'mailto:not-an-email',
      'tel:abc',
    ]) {
      expect(buildLinkHref(bad).ok, bad).toBe(false)
    }
    expect(buildLinkHref('java\nscript:alert(1)')).toEqual({ ok: false, error: '链接地址包含非法字符' })
    expect(buildLinkHref('javascript:alert(1)')).toMatchObject({ ok: false })
  })

  it('matches the renderer whitelist: http(s), mailto and tel only', () => {
    expect(isSafeLinkHref('https://example.com/a')).toBe(true)
    expect(isSafeLinkHref('http://example.com')).toBe(true)
    expect(isSafeLinkHref('mailto:alice@example.com?subject=hi')).toBe(true)
    expect(isSafeLinkHref('tel:+8613800138000')).toBe(true)
    expect(isSafeLinkHref('javascript:alert(1)')).toBe(false)
    expect(isSafeLinkHref('data:text/html,hi')).toBe(false)
    expect(isSafeLinkHref('/relative/path')).toBe(false)
    expect(isSafeLinkHref('https://example.com/a b')).toBe(false)
  })
})

describe('rich text tool options and diagnostics metadata', () => {
  it('offers block formats, font families, px sizes and at least 24 emojis', () => {
    expect(BLOCK_FORMAT_OPTIONS.map((option) => option.value)).toEqual(['p', 'h1', 'h2', 'h3', 'blockquote', 'pre'])
    expect(FONT_FAMILY_OPTIONS.map((option) => option.label)).toEqual(
      expect.arrayContaining(['默认', '微软雅黑', '宋体', '黑体', 'Arial', 'Times New Roman', '等宽']),
    )
    expect(FONT_SIZE_OPTIONS.map((option) => option.label)).toEqual(
      expect.arrayContaining(['12 px', '14 px', '16 px', '18 px', '24 px', '32 px']),
    )
    expect(EDITOR_FONT_SIZES).toEqual([12, 14, 16, 18, 24, 32])
    expect(EMOJI_OPTIONS.length).toBeGreaterThanOrEqual(24)
    expect(new Set(EMOJI_OPTIONS).size).toBe(EMOJI_OPTIONS.length)
  })

  it('maps overall diagnostic status without ever treating warning/error as success', () => {
    expect(Object.keys(DIAGNOSTIC_STATUS_META)).toEqual(['ok', 'warning', 'error'])
    expect(diagnosticStatusMeta('ok')).toMatchObject({ tone: 'success', label: '收发检测通过' })
    expect(diagnosticStatusMeta('warning')).toMatchObject({ tone: 'warning', label: '存在警告' })
    expect(diagnosticStatusMeta('error')).toMatchObject({ tone: 'error', label: '检测未通过' })
    expect(diagnosticStatusMeta('unexpected')).toMatchObject({ tone: 'warning', label: '状态未知' })
  })

  it('maps pass / warn / fail / skip checks to distinct tones', () => {
    expect(Object.keys(DIAGNOSTIC_CHECK_META)).toEqual(['pass', 'warn', 'fail', 'skip'])
    expect(diagnosticCheckMeta('pass')).toEqual({ label: '通过', tone: 'success' })
    expect(diagnosticCheckMeta('warn')).toEqual({ label: '警告', tone: 'warning' })
    expect(diagnosticCheckMeta('fail')).toEqual({ label: '失败', tone: 'error' })
    expect(diagnosticCheckMeta('skip')).toEqual({ label: '已跳过', tone: 'neutral' })
    expect(diagnosticCheckMeta('other')).toEqual({ label: 'other', tone: 'neutral' })
  })
})

describe('blob download helper', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    vi.useRealTimers()
  })

  it('creates a temporary object URL, clicks a hidden anchor with download name and revokes the URL', () => {
    const originalCreate = Object.getOwnPropertyDescriptor(URL, 'createObjectURL')
    const originalRevoke = Object.getOwnPropertyDescriptor(URL, 'revokeObjectURL')
    const createObjectURL = vi.fn(() => 'blob:temp-mail-attachment')
    const revokeObjectURL = vi.fn()
    Object.defineProperty(URL, 'createObjectURL', { value: createObjectURL, configurable: true, writable: true })
    Object.defineProperty(URL, 'revokeObjectURL', { value: revokeObjectURL, configurable: true, writable: true })
    try {
      vi.useFakeTimers()
      let clickedHref = ''
      let clickedDownload = ''
      vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
        clickedHref = this.href
        clickedDownload = this.download
      })
      const blob = new Blob(['attachment-bytes'], { type: 'application/octet-stream' })
      triggerBlobDownload(blob, '季度 报告.pdf')
      expect(createObjectURL).toHaveBeenCalledWith(blob)
      expect(clickedHref).toContain('blob:temp-mail-attachment')
      expect(clickedDownload).toBe('季度 报告.pdf')
      expect(document.querySelectorAll('a[download]').length).toBe(0)
      expect(revokeObjectURL).not.toHaveBeenCalled()
      vi.runAllTimers()
      expect(revokeObjectURL).toHaveBeenCalledWith('blob:temp-mail-attachment')
    } finally {
      if (originalCreate) Object.defineProperty(URL, 'createObjectURL', originalCreate)
      else delete (URL as unknown as Record<string, unknown>).createObjectURL
      if (originalRevoke) Object.defineProperty(URL, 'revokeObjectURL', originalRevoke)
      else delete (URL as unknown as Record<string, unknown>).revokeObjectURL
    }
  })
})
