import { describe, expect, it } from 'vitest'
import {
  DELIVERY_MODE_META,
  SENT_STATUS_META,
  canRetrySent,
  deliveryModeMeta,
  describeSentResult,
  parseMailAddresses,
  sentStatusMeta,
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
