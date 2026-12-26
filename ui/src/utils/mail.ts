import type { DeliveryMode, MailLimitsView, SentMessageStatus } from '@/types'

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

/**
 * 后端默认限制的初始 fallback（真实限制由 GET /admin/mailboxes/delivery-config 与
 * InboxPage.limits 下发，管理员可在后台修改）。调用方未传入 limits 时保持兼容默认值。
 */
export const DEFAULT_MAIL_LIMITS: Readonly<MailLimitsView> = {
  outbound_max_attachments: 10,
  outbound_max_total_mb: 8,
  inbound_max_attachments: 20,
  inbound_max_single_mb: 10,
  inbound_max_total_mb: 16,
}
export const MAX_ATTACHMENTS = DEFAULT_MAIL_LIMITS.outbound_max_attachments
export const MAX_ATTACHMENT_TOTAL_BYTES = DEFAULT_MAIL_LIMITS.outbound_max_total_mb * 1024 * 1024

export interface AttachmentLimits {
  maxAttachments?: number
  maxTotalBytes?: number
}

function effectiveAttachmentCountLimit(value: number | undefined): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < 1) return MAX_ATTACHMENTS
  return Math.floor(value)
}

function effectiveAttachmentBytesLimit(value: number | undefined): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || value <= 0) return MAX_ATTACHMENT_TOTAL_BYTES
  return Math.floor(value)
}

/** 把字节上限格式化为 MB 文案（默认 8 MB；自定义如 1 MB / 12 MB）。 */
export function formatMegabyteLimit(maxTotalBytes?: number): string {
  const bytes = effectiveAttachmentBytesLimit(maxTotalBytes)
  const megabytes = bytes / (1024 * 1024)
  return `${Number.isInteger(megabytes) ? String(megabytes) : String(Number(megabytes.toFixed(2)))} MB`
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

export interface AttachmentCandidate {
  name: string
  size: number
}

export interface RejectedAttachment {
  index: number
  name: string
  reason: 'count' | 'size'
  message: string
}

export interface AttachmentPlan {
  /** 可接受文件在 candidates 中的下标（保持选择顺序）。 */
  accepted: number[]
  rejected: RejectedAttachment[]
  /** 面向用户的 message.warning 文案，按原因合并。 */
  warnings: string[]
  count: number
  totalBytes: number
}

function summarizeNames(names: string[]): string {
  const shown = names.slice(0, 3).join('、')
  return names.length > 3 ? `${shown} 等 ${names.length} 个文件` : shown
}

/**
 * 在已有附件基础上规划新选文件的接收/拒绝。
 * 逐项检查：超限文件被拒绝，不会影响后续仍可容纳的文件，也绝不改变已有附件。
 */
export function planAttachmentAddition(
  existingSizes: number[],
  candidates: AttachmentCandidate[],
  limits?: AttachmentLimits,
): AttachmentPlan {
  const maxAttachments = effectiveAttachmentCountLimit(limits?.maxAttachments)
  const maxTotalBytes = effectiveAttachmentBytesLimit(limits?.maxTotalBytes)
  const maxTotalLabel = formatMegabyteLimit(maxTotalBytes)
  let count = existingSizes.length
  let total = existingSizes.reduce((sum, size) => sum + (Number.isFinite(size) && size > 0 ? size : 0), 0)
  const accepted: number[] = []
  const rejected: RejectedAttachment[] = []
  candidates.forEach((file, index) => {
    const name = file.name || `附件 ${index + 1}`
    const size = Number.isFinite(file.size) && file.size > 0 ? file.size : 0
    if (count >= maxAttachments) {
      rejected.push({ index, name, reason: 'count', message: `最多添加 ${maxAttachments} 个附件` })
      return
    }
    if (total + size > maxTotalBytes) {
      rejected.push({
        index,
        name,
        reason: 'size',
        message: `附件合计不能超过 ${maxTotalLabel}`,
      })
      return
    }
    accepted.push(index)
    count += 1
    total += size
  })

  const warnings: string[] = []
  const tooMany = rejected.filter((item) => item.reason === 'count').map((item) => item.name)
  if (tooMany.length) {
    warnings.push(`最多添加 ${maxAttachments} 个附件，已忽略：${summarizeNames(tooMany)}`)
  }
  const tooLarge = rejected.filter((item) => item.reason === 'size').map((item) => item.name)
  if (tooLarge.length) {
    warnings.push(`附件合计不能超过 ${maxTotalLabel}，已忽略：${summarizeNames(tooLarge)}`)
  }
  return { accepted, rejected, warnings, count, totalBytes: total }
}

/** 把 File/Blob 读成纯 Base64（不含 data URL 前缀）。空文件返回空字符串。 */
export function fileToBase64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = () => reject(reader.error || new Error('读取附件失败'))
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : ''
      const comma = result.indexOf(',')
      if (comma < 0) {
        reject(new Error('读取附件失败'))
        return
      }
      resolve(result.slice(comma + 1))
    }
    reader.readAsDataURL(file)
  })
}

/** 正文是否视为空：innerText 去除空白（含零宽字符）后为空且没有附件。 */
export function hasComposeContent(bodyText: string, attachmentCount: number): boolean {
  if (attachmentCount > 0) return true
  return bodyText.replace(/[\s\u200b\u200c\u200d\ufeff]/g, '').length > 0
}

/** 读取 contenteditable 的纯文本；在未实现 innerText 的环境（如 jsdom）退回 textContent。 */
export function readEditableText(editor: HTMLElement): string {
  const inner = editor.innerText
  return typeof inner === 'string' ? inner : editor.textContent || ''
}

export function attachmentSummary(count: number, totalBytes: number, maxTotalBytes?: number): string {
  return `附件 ${count} 个 · 合计 ${formatBytes(totalBytes)} / ${formatMegabyteLimit(maxTotalBytes)}`
}

export interface SelectOption {
  label: string
  value: string
}

/** 段落样式（execCommand formatBlock 的语义标签）。 */
export const BLOCK_FORMAT_OPTIONS: SelectOption[] = [
  { label: '正文', value: 'p' },
  { label: '标题 1', value: 'h1' },
  { label: '标题 2', value: 'h2' },
  { label: '标题 3', value: 'h3' },
  { label: '引用', value: 'blockquote' },
  { label: '代码块', value: 'pre' },
]

export const DEFAULT_EDITOR_FONT_FAMILY =
  '"Microsoft YaHei", "PingFang SC", "Hiragino Sans GB", sans-serif'

export const FONT_FAMILY_OPTIONS: SelectOption[] = [
  { label: '默认', value: '' },
  { label: '微软雅黑', value: '"Microsoft YaHei", "PingFang SC", sans-serif' },
  { label: '宋体', value: 'SimSun, "Songti SC", serif' },
  { label: '黑体', value: 'SimHei, "Heiti SC", sans-serif' },
  { label: 'Arial', value: 'Arial, Helvetica, sans-serif' },
  { label: 'Times New Roman', value: '"Times New Roman", Times, serif' },
  { label: '等宽', value: 'Consolas, "Courier New", monospace' },
]

/** 字号选项：value 为像素数，'default' 表示未显式指定字号。 */
export const FONT_SIZE_OPTIONS: SelectOption[] = [
  { label: '默认', value: 'default' },
  { label: '12 px', value: '12' },
  { label: '14 px', value: '14' },
  { label: '16 px', value: '16' },
  { label: '18 px', value: '18' },
  { label: '24 px', value: '24' },
  { label: '32 px', value: '32' },
]

export const EDITOR_FONT_SIZES = [12, 14, 16, 18, 24, 32] as const

/** 常用 Emoji（≥ 24 个），点击后插入当前选区。 */
export const EMOJI_OPTIONS = [
  '😀', '😄', '😁', '😂', '🙂', '😉', '😊', '😍',
  '🤔', '😅', '😎', '🥳', '👍', '👏', '🙏', '🤝',
  '👌', '💪', '🎉', '✅', '❤️', '💡', '📌', '📎',
  '📅', '⏰', '🚀', '🔥', '✨', '💬', '📧', '🎯',
]

export const LINK_PROTOCOL_ERROR = '仅支持 http://、https://、mailto:、tel: 链接'

export type LinkHrefResult = { ok: true; href: string } | { ok: false; error: string }

/**
 * 校验并规范化写信时输入的链接地址。
 * - 允许 http://、https://、mailto:、tel:；无协议时自动补 https://。
 * - 拒绝 javascript:、data: 等其它协议、控制字符与无效地址。
 */
export function buildLinkHref(raw: string): LinkHrefResult {
  const input = (raw || '').trim()
  if (!input) return { ok: false, error: '请输入链接地址' }
  if (/[\u0000-\u001f\u007f]/.test(input)) return { ok: false, error: '链接地址包含非法字符' }

  // 去掉空白后再识别协议，防止 "java\nscript:" / "java script:" 这类混淆。
  const compact = input.replace(/\s+/g, '')
  const schemeMatch = /^([a-z][a-z0-9+.-]*):(.*)$/is.exec(compact)
  if (schemeMatch && !/^\d+(?:[/?#]|$)/.test(schemeMatch[2])) {
    const scheme = schemeMatch[1].toLowerCase()
    if (scheme === 'http' || scheme === 'https') {
      const normalized = input.replace(/^(https?):\/*/i, '$1://')
      try {
        const url = new URL(normalized)
        if ((url.protocol !== 'http:' && url.protocol !== 'https:') || !url.hostname) {
          return { ok: false, error: '请输入有效的网页链接' }
        }
        return { ok: true, href: url.href }
      } catch {
        return { ok: false, error: '请输入有效的网页链接' }
      }
    }
    if (scheme === 'mailto') {
      const rest = input.slice(input.indexOf(':') + 1).trim()
      const address = rest.split('?')[0]
      if (!rest || /\s/.test(rest) || !/^[^@\s]+@[^@\s]+$/.test(address)) {
        return { ok: false, error: '请输入有效的邮箱地址（如 mailto:name@example.com）' }
      }
      return { ok: true, href: `mailto:${rest}` }
    }
    if (scheme === 'tel') {
      const rest = input.slice(input.indexOf(':') + 1).trim()
      if (!/^\+?\d[\d()\-.\s]{2,}$/.test(rest)) {
        return { ok: false, error: '请输入有效的电话号码（如 tel:+8613800138000）' }
      }
      // 去掉电话号码里的空格，保证写入 href 后仍是可点击且能通过渲染端链接白名单的地址。
      return { ok: true, href: `tel:${rest.replace(/\s+/g, '')}` }
    }
    return { ok: false, error: LINK_PROTOCOL_ERROR }
  }

  if (input.startsWith('//')) return { ok: false, error: '请输入有效的链接地址' }
  const candidate = `https://${input.replace(/^\/+/, '')}`
  try {
    const url = new URL(candidate)
    if ((url.protocol !== 'http:' && url.protocol !== 'https:') || !url.hostname) {
      return { ok: false, error: '请输入有效的链接地址' }
    }
    return { ok: true, href: url.href }
  } catch {
    return { ok: false, error: '请输入有效的链接地址' }
  }
}

/** 渲染邮件 HTML 时的链接白名单：只允许 http(s) 完整地址、mailto: 与 tel:。 */
export function isSafeLinkHref(raw: string | null | undefined): boolean {
  if (!raw) return false
  const value = raw.trim()
  if (!value || /[\u0000-\u0020\u007f]/.test(value)) return false
  if (/^https?:\/\//i.test(value)) {
    try {
      const url = new URL(value)
      return (url.protocol === 'http:' || url.protocol === 'https:') && Boolean(url.hostname)
    } catch {
      return false
    }
  }
  if (/^mailto:/i.test(value)) return /^mailto:[^\s]+$/i.test(value)
  if (/^tel:/i.test(value)) return /^tel:\+?[\d][\d().\-]{1,}$/i.test(value)
  return false
}

/**
 * 用临时 Object URL + 隐藏的 <a download> 触发浏览器保存附件，随后释放 URL。
 */
export function triggerBlobDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = filename || 'attachment'
  anchor.rel = 'noopener'
  anchor.style.display = 'none'
  document.body.appendChild(anchor)
  try {
    anchor.click()
  } finally {
    anchor.remove()
    setTimeout(() => URL.revokeObjectURL(url), 0)
  }
}

export type DiagnosticTone = 'success' | 'warning' | 'error' | 'neutral'

export interface DiagnosticOverallMeta {
  label: string
  tone: Exclude<DiagnosticTone, 'neutral'>
  description: string
}

/** 诊断总体结论：ok / warning / error 必须呈现为不同的标签、颜色与图标。 */
export const DIAGNOSTIC_STATUS_META: Record<'ok' | 'warning' | 'error', DiagnosticOverallMeta> = {
  ok: {
    label: '收发检测通过',
    tone: 'success',
    description: '所有关键链路均通过真实探测。',
  },
  warning: {
    label: '存在警告',
    tone: 'warning',
    description: '部分链路可用，但存在需要注意的问题，请查看各项检测详情。',
  },
  error: {
    label: '检测未通过',
    tone: 'error',
    description: '收发链路存在失败项，请根据下方原因排查后重新检测。',
  },
}

export function diagnosticStatusMeta(status: string | null | undefined): DiagnosticOverallMeta {
  if (status && status in DIAGNOSTIC_STATUS_META) {
    return DIAGNOSTIC_STATUS_META[status as keyof typeof DIAGNOSTIC_STATUS_META]
  }
  return {
    label: '状态未知',
    tone: 'warning',
    description: '服务端返回了无法识别的诊断状态，请重新检测或查看原始详情。',
  }
}

export interface DiagnosticCheckMeta {
  label: string
  tone: DiagnosticTone
}

export const DIAGNOSTIC_CHECK_META: Record<'pass' | 'warn' | 'fail' | 'skip', DiagnosticCheckMeta> = {
  pass: { label: '通过', tone: 'success' },
  warn: { label: '警告', tone: 'warning' },
  fail: { label: '失败', tone: 'error' },
  skip: { label: '已跳过', tone: 'neutral' },
}

export function diagnosticCheckMeta(status: string | null | undefined): DiagnosticCheckMeta {
  if (status && status in DIAGNOSTIC_CHECK_META) {
    return DIAGNOSTIC_CHECK_META[status as keyof typeof DIAGNOSTIC_CHECK_META]
  }
  return { label: status || '未知', tone: 'neutral' }
}
