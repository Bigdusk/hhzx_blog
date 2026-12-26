import type { DeliveryMode, SentMessageStatus } from '@/types'

export interface DeliveryModeMeta {
  label: string
  description: string
}

/** 后端返回的投递模式：Lettre MX 直投 / SMTP 中继 / 仅记录。 */
export const DELIVERY_MODE_META: Record<DeliveryMode, DeliveryModeMeta> = {
  direct: {
    label: 'Lettre MX直投',
    description: '外发邮件由 Lettre 直接投递到收件域的 MX 服务器。',
  },
  relay: {
    label: 'SMTP中继',
    description: '外发邮件通过已配置的 SMTP 中继（Lettre）投递。',
  },
  outbox: {
    label: '仅记录',
    description: '当前只记录发件：服务器未配置外发通道，仅本站用户可收到。',
  },
}

export function deliveryModeMeta(mode: string | null | undefined): DeliveryModeMeta {
  if (mode && mode in DELIVERY_MODE_META) return DELIVERY_MODE_META[mode as DeliveryMode]
  return { label: '未知', description: '暂时无法获取服务器的投递模式。' }
}

/**
 * 把输入框里的多个邮箱地址拆成字符串数组。
 * 支持英文/中文逗号、英文/中文分号、顿号以及任意空白（空格、换行、制表符）分隔。
 */
export function parseMailAddresses(raw: string | null | undefined): string[] {
  if (!raw) return []
  return raw
    .split(/[\s,;，；、]+/)
    .map((item) => item.trim())
    .filter((item) => item.length > 0)
}

export type MailTagType = 'default' | 'info' | 'success' | 'warning' | 'error'

export interface SentStatusMeta {
  label: string
  tagType: MailTagType
  canRetry: boolean
}

/** 发件记录状态：仅 failed / outbox 允许手动重试（bounced 为永久退信，后端拒绝重试）。 */
export const SENT_STATUS_META: Record<SentMessageStatus, SentStatusMeta> = {
  pending: { label: '待投递', tagType: 'info', canRetry: false },
  outbox: { label: '已写入发件箱/待投递', tagType: 'warning', canRetry: true },
  sent: { label: '已发送', tagType: 'success', canRetry: false },
  failed: { label: '发送失败', tagType: 'error', canRetry: true },
  bounced: { label: '已退信', tagType: 'error', canRetry: false },
}

export function sentStatusMeta(status: string | null | undefined): SentStatusMeta {
  if (status && status in SENT_STATUS_META) return SENT_STATUS_META[status as SentMessageStatus]
  return { label: status || '未知状态', tagType: 'default', canRetry: false }
}

export function canRetrySent(status: string | null | undefined): boolean {
  return sentStatusMeta(status).canRetry
}

export interface SentResultInfo {
  title: string
  detail: string
  tone: 'success' | 'warning' | 'error' | 'info'
}

/** 写邮件或重试后展示给用户的结果说明。 */
export function describeSentResult(status: string, error?: string | null): SentResultInfo {
  const meta = sentStatusMeta(status)
  const reason = (error || '').trim()
  switch (status) {
    case 'sent':
      return { title: '已发送', detail: '邮件已提交发送。', tone: 'success' }
    case 'outbox':
      return {
        title: meta.label,
        detail: '服务器未配置外发通道，仅本站用户可收到。邮件已写入发件箱，等待外发通道可用后投递。',
        tone: 'warning',
      }
    case 'failed':
      return {
        title: meta.label,
        detail: reason || '邮件投递失败，服务器未返回具体原因。',
        tone: 'error',
      }
    case 'bounced':
      return {
        title: meta.label,
        detail: reason || '邮件被退信，服务器未返回具体原因。',
        tone: 'error',
      }
    case 'pending':
      return { title: meta.label, detail: '邮件已写入发件箱，等待后台投递。', tone: 'info' }
    default:
      return {
        title: meta.label,
        detail: reason || '服务器返回了未知的发送状态。',
        tone: meta.tagType === 'error' ? 'error' : 'info',
      }
  }
}
