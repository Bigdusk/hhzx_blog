<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import {
  ArrowBackOutline,
  AttachOutline,
  CheckmarkDoneOutline,
  CheckmarkCircleOutline,
  CloseCircleOutline,
  CreateOutline,
  DownloadOutline,
  MailOpenOutline,
  PaperPlaneOutline,
  PulseOutline,
  RefreshOutline,
  RemoveCircleOutline,
  SearchOutline,
  TrashOutline,
  WarningOutline,
} from '@vicons/ionicons5'
import { inboxApi } from '@/api'
import MailComposer from '@/components/MailComposer.vue'
import { useAuthStore } from '@/stores/auth'
import { dialog, message } from '@/utils/feedback'
import { formatDateTime } from '@/utils/format'
import {
  DEFAULT_MAIL_LIMITS,
  canRetrySent,
  deliveryModeMeta,
  diagnosticCheckMeta,
  diagnosticStatusMeta,
  describeSentResult,
  formatBytes,
  hasComposeContent,
  parseMailAddresses,
  sentStatusMeta,
  triggerBlobDownload,
} from '@/utils/mail'
import { sanitizeEmailHtml } from '@/utils/sanitize'
import type {
  DeliveryMode,
  DiagnosticReport,
  InboxMessageDetail,
  InboxMessageSummary,
  InboxPage,
  MailAttachment,
  SendMailPayload,
  SentMessageDetail,
  SentMessageSummary,
  SentMessageStatus,
  SentPage,
} from '@/types'

type MailTab = 'inbox' | 'sent'

const PAGE_SIZE = 15
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const activeTab = ref<MailTab>('inbox')
const loading = ref(false)
const sentLoading = ref(false)
const markingAll = ref(false)
const retryingId = ref<number | null>(null)

function emptyInboxPage(): InboxPage {
  return {
    mailbox: null,
    items: [],
    total: 0,
    unread: 0,
    page: 1,
    size: PAGE_SIZE,
    delivery_mode: 'outbox',
    delivery_available: false,
    limits: { ...DEFAULT_MAIL_LIMITS },
  }
}

function emptySentPage(): SentPage {
  return {
    items: [],
    total: 0,
    page: 1,
    size: PAGE_SIZE,
    delivery_mode: 'outbox',
    delivery_available: false,
  }
}

const data = ref<InboxPage>(emptyInboxPage())
const sentData = ref<SentPage>(emptySentPage())
const sentLoaded = ref(false)
const filters = reactive({ page: 1, keyword: '', unreadOnly: false })
const sentFilters = reactive<{ page: number; keyword: string; status: SentMessageStatus | '' }>({
  page: 1,
  keyword: '',
  status: '',
})

const showDetail = ref(false)
const detail = ref<InboxMessageDetail | null>(null)
const showHtml = ref(false)

const showSentDetail = ref(false)
const sentDetail = ref<SentMessageDetail | null>(null)
const showSentHtml = ref(false)

const showCompose = ref(false)
const sending = ref(false)
const composeError = ref('')
const composerRef = ref<InstanceType<typeof MailComposer> | null>(null)
const sendResult = ref<SentMessageDetail | null>(null)
const lastSendResult = ref<SentMessageDetail | null>(null)

const downloadingAttachment = ref<string | null>(null)

const showDiagnostics = ref(false)
const diagnosing = ref(false)
const diagnosticReport = ref<DiagnosticReport | null>(null)
const diagnosticError = ref('')

let listGeneration = 0
let sentGeneration = 0
let detailGeneration = 0
let sentDetailGeneration = 0
let sendGeneration = 0
let scopeEpoch = 0
let diagnosticGeneration = 0

const scopeMailboxId = computed<number | null>(() => {
  if (!auth.hasPermission('mailbox:manage')) return null
  const raw = Array.isArray(route.query.mailbox_id) ? route.query.mailbox_id[0] : route.query.mailbox_id
  if (!raw) return null
  const id = Number(raw)
  return Number.isInteger(id) && id > 0 ? id : null
})
const isAdminScope = computed(() => scopeMailboxId.value !== null)
const canUseMailTabs = computed(() => !isAdminScope.value && data.value.mailbox !== null)
const canCompose = computed(() => canUseMailTabs.value && data.value.mailbox?.status === 'active')
const viewingSent = computed(() => canUseMailTabs.value && activeTab.value === 'sent')
const pageTitle = computed(() => (isAdminScope.value ? '邮箱收件箱' : '我的收件箱'))
const sanitizedHtml = computed(() => (detail.value?.body_html ? sanitizeEmailHtml(detail.value.body_html) : ''))
const sentSanitizedHtml = computed(() =>
  sentDetail.value?.body_html ? sanitizeEmailHtml(sentDetail.value.body_html) : '',
)

const deliveryMode = computed<DeliveryMode>(() =>
  viewingSent.value && sentLoaded.value ? sentData.value.delivery_mode : data.value.delivery_mode,
)
const deliveryAvailable = computed(() =>
  viewingSent.value && sentLoaded.value ? sentData.value.delivery_available : data.value.delivery_available,
)
const deliveryModeInfo = computed(() => deliveryModeMeta(deliveryMode.value))

const sendResultInfo = computed(() =>
  sendResult.value ? describeSentResult(sendResult.value.status, sendResult.value.error) : null,
)
const lastSendResultInfo = computed(() =>
  lastSendResult.value ? describeSentResult(lastSendResult.value.status, lastSendResult.value.error) : null,
)

// 写信附件限制由后端 InboxPage.limits 下发（管理员可在收信网关后台修改），这里的默认值仅作数据加载前的 fallback。
const composeMaxAttachments = computed(
  () => data.value.limits?.outbound_max_attachments ?? DEFAULT_MAIL_LIMITS.outbound_max_attachments,
)
const composeMaxTotalBytes = computed(() => {
  const megabytes = data.value.limits?.outbound_max_total_mb
  if (typeof megabytes !== 'number' || !Number.isFinite(megabytes) || megabytes <= 0) {
    return DEFAULT_MAIL_LIMITS.outbound_max_total_mb * 1024 * 1024
  }
  return Math.floor(megabytes * 1024 * 1024)
})

const DIAGNOSTIC_TONE_ICONS = {
  success: CheckmarkCircleOutline,
  warning: WarningOutline,
  error: CloseCircleOutline,
  neutral: RemoveCircleOutline,
} as const

const diagnosticMeta = computed(() => {
  const meta = diagnosticStatusMeta(diagnosticReport.value?.status)
  return { ...meta, icon: DIAGNOSTIC_TONE_ICONS[meta.tone] }
})
const hasTestMessage = computed(
  () => diagnosticReport.value?.test_message_id !== null && diagnosticReport.value?.test_message_id !== undefined,
)

function diagnosticCheckView(status: string | null | undefined) {
  const meta = diagnosticCheckMeta(status)
  return { ...meta, icon: DIAGNOSTIC_TONE_ICONS[meta.tone] }
}

const sentStatusOptions = [
  { label: '全部状态', value: '' },
  { label: '已发送', value: 'sent' },
  { label: '已写入发件箱/待投递', value: 'outbox' },
  { label: '发送失败', value: 'failed' },
  { label: '已退信', value: 'bounced' },
  { label: '待投递', value: 'pending' },
]

const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: data.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))
const sentPagination = computed(() => ({
  page: sentFilters.page,
  pageSize: PAGE_SIZE,
  itemCount: sentData.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))
const currentRefreshing = computed(() => (viewingSent.value ? sentLoading.value : loading.value))

async function loadMessages() {
  const generation = ++listGeneration
  loading.value = true
  const params = {
    page: filters.page,
    size: PAGE_SIZE,
    keyword: filters.keyword.trim() || undefined,
    unread_only: filters.unreadOnly || undefined,
  }
  const adminScope = isAdminScope.value
  const mailboxId = scopeMailboxId.value
  try {
    const result = adminScope
      ? await inboxApi.adminList(mailboxId as number, params)
      : await inboxApi.list(params)
    if (generation !== listGeneration) return
    data.value = result
  } catch {
    // The HTTP interceptor displays the error.
  } finally {
    if (generation === listGeneration) loading.value = false
  }
}

async function loadSent() {
  if (isAdminScope.value) return
  const generation = ++sentGeneration
  sentLoading.value = true
  const params = {
    page: sentFilters.page,
    size: PAGE_SIZE,
    keyword: sentFilters.keyword.trim() || undefined,
    status: sentFilters.status || undefined,
  }
  try {
    const result = await inboxApi.sentList(params)
    // Ignore stale responses (scope change, newer search/page/send refresh).
    if (generation !== sentGeneration) return
    sentData.value = result
    sentLoaded.value = true
  } catch {
    // The HTTP interceptor displays the error.
  } finally {
    if (generation === sentGeneration) sentLoading.value = false
  }
}

onMounted(loadMessages)

watch(scopeMailboxId, () => {
  // Invalidate every in-flight request so a response from the previous scope cannot leak in.
  scopeEpoch += 1
  listGeneration += 1
  sentGeneration += 1
  detailGeneration += 1
  sentDetailGeneration += 1
  sendGeneration += 1
  filters.page = 1
  filters.keyword = ''
  filters.unreadOnly = false
  sentFilters.page = 1
  sentFilters.keyword = ''
  sentFilters.status = ''
  showDetail.value = false
  detail.value = null
  showSentDetail.value = false
  sentDetail.value = null
  showDiagnostics.value = false
  resetDiagnostics()
  downloadingAttachment.value = null
  activeTab.value = 'inbox'
  sending.value = false
  showCompose.value = false
  sendResult.value = null
  lastSendResult.value = null
  retryingId.value = null
  sentLoading.value = false
  sentLoaded.value = false
  sentData.value = emptySentPage()
  resetComposeForm()
  loadMessages()
})

function refreshCurrent() {
  if (viewingSent.value) {
    loadSent()
  } else {
    loadMessages()
  }
}

function switchTab(tab: MailTab) {
  if (isAdminScope.value || !data.value.mailbox) return
  if (activeTab.value === tab) return
  activeTab.value = tab
  if (tab === 'sent') {
    loadSent()
  } else {
    loadMessages()
  }
}

function search() {
  filters.page = 1
  loadMessages()
}

function changePage(page: number) {
  filters.page = page
  loadMessages()
}

function searchSent() {
  sentFilters.page = 1
  loadSent()
}

function changeSentPage(page: number) {
  sentFilters.page = page
  loadSent()
}

function dismissLastSendResult() {
  lastSendResult.value = null
}

async function openDetail(row: Pick<InboxMessageSummary, 'id'>) {
  const generation = ++detailGeneration
  const adminScope = isAdminScope.value
  const mailboxId = scopeMailboxId.value
  try {
    const result = adminScope
      ? await inboxApi.adminGet(mailboxId as number, row.id)
      : await inboxApi.get(row.id)
    if (generation !== detailGeneration) return
    detail.value = result
    // 有 HTML 正文时默认展示排版后的富文本，仍可在详情中切回纯文本。
    showHtml.value = Boolean(result.body_html)
    showDetail.value = true
    // Opening marks the message as read; reload the list and unread counter in the background.
    await loadMessages()
  } catch {
    // The HTTP interceptor displays the error.
  }
}

function attachmentKey(kind: 'inbox' | 'sent', messageId: number, attachmentId: number): string {
  return `${kind}:${messageId}:${attachmentId}`
}

async function downloadInboxAttachment(attachment: MailAttachment) {
  const current = detail.value
  if (!current || downloadingAttachment.value !== null) return
  const key = attachmentKey('inbox', current.id, attachment.id)
  const adminScope = isAdminScope.value
  const mailboxId = scopeMailboxId.value
  const epoch = scopeEpoch
  downloadingAttachment.value = key
  try {
    // 管理员查看他人邮箱时必须走管理员专属下载接口，不能落到当前管理员自己的附件路由。
    const blob = adminScope
      ? await inboxApi.adminDownloadAttachment(mailboxId as number, current.id, attachment.id)
      : await inboxApi.downloadInboxAttachment(current.id, attachment.id)
    if (epoch !== scopeEpoch) return
    triggerBlobDownload(blob, attachment.filename)
  } catch {
    // HTTP 拦截器已经提示失败，这里保持页面状态并允许重试。
  } finally {
    if (downloadingAttachment.value === key) downloadingAttachment.value = null
  }
}

async function downloadSentAttachment(attachment: MailAttachment) {
  const current = sentDetail.value
  if (!current || downloadingAttachment.value !== null || isAdminScope.value) return
  const key = attachmentKey('sent', current.id, attachment.id)
  const epoch = scopeEpoch
  downloadingAttachment.value = key
  try {
    const blob = await inboxApi.downloadSentAttachment(current.id, attachment.id)
    if (epoch !== scopeEpoch) return
    triggerBlobDownload(blob, attachment.filename)
  } catch {
    // HTTP 拦截器已经提示失败，这里保持页面状态并允许重试。
  } finally {
    if (downloadingAttachment.value === key) downloadingAttachment.value = null
  }
}

function confirmDelete(target: Pick<InboxMessageSummary, 'id' | 'subject'>) {
  dialog.warning({
    title: '删除邮件',
    content: `确定删除「${target.subject || '（无主题）'}」吗？删除后无法恢复。`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        if (isAdminScope.value) {
          await inboxApi.adminRemove(scopeMailboxId.value as number, target.id)
        } else {
          await inboxApi.remove(target.id)
        }
        if (detail.value?.id === target.id) {
          showDetail.value = false
          detail.value = null
        }
        message.success('邮件已删除')
        if (data.value.items.length === 1 && filters.page > 1) filters.page -= 1
        await loadMessages()
      } catch {
        // The HTTP interceptor displays the error.
      }
    },
  })
}

async function markAllRead() {
  if (!data.value.mailbox || data.value.unread === 0) return
  markingAll.value = true
  try {
    const updated = isAdminScope.value
      ? await inboxApi.adminReadAll(scopeMailboxId.value as number)
      : await inboxApi.readAll()
    message.success(updated > 0 ? `已将 ${updated} 封邮件标为已读` : '没有未读邮件')
    await loadMessages()
  } catch {
    // The HTTP interceptor displays the error.
  } finally {
    markingAll.value = false
  }
}

function resetComposeForm() {
  composerRef.value?.reset()
  composeError.value = ''
}

function openCompose() {
  if (!canCompose.value) return
  sendGeneration += 1
  sending.value = false
  sendResult.value = null
  lastSendResult.value = null
  resetComposeForm()
  showCompose.value = true
  void composerRef.value?.focusStart()
}

function closeCompose() {
  if (sending.value) return
  showCompose.value = false
}

function continueCompose() {
  if (sending.value) return
  sendGeneration += 1
  sendResult.value = null
  composeError.value = ''
  resetComposeForm()
  void composerRef.value?.focusStart()
}

// Modal can also be dismissed with the close icon / ESC / mask when no send is in flight.
watch(showCompose, (visible) => {
  if (visible || sending.value) return
  sendResult.value = null
  composeError.value = ''
  resetComposeForm()
})

async function submitCompose() {
  if (sending.value || !canCompose.value || sendResult.value) return
  const draft = composerRef.value?.readDraft()
  if (!draft) return
  const to = parseMailAddresses(draft.to)
  const cc = parseMailAddresses(draft.cc)
  const bcc = parseMailAddresses(draft.bcc)
  if (to.length === 0) {
    composeError.value = '请至少填写一个收件人地址'
    message.warning(composeError.value)
    return
  }
  if (draft.attachments.some((item) => item.reading)) {
    composeError.value = '附件仍在读取中，请稍候再发送'
    message.warning(composeError.value)
    return
  }
  if (!hasComposeContent(draft.bodyText, draft.attachments.length)) {
    composeError.value = '请填写邮件正文或添加附件'
    message.warning(composeError.value)
    return
  }
  composeError.value = ''
  const generation = ++sendGeneration
  sending.value = true
  try {
    const payload: SendMailPayload = {
      to,
      cc,
      bcc,
      subject: draft.subject.trim(),
      body_text: draft.bodyText,
      body_html: draft.bodyHtml,
      attachments: draft.attachments.map((item) => ({
        filename: item.filename,
        content_type: item.contentType || 'application/octet-stream',
        data_base64: item.dataBase64,
      })),
    }
    const result = await inboxApi.send(payload)
    if (generation !== sendGeneration) return
    sendResult.value = result
    lastSendResult.value = result
    // 发送成功后切到「已发送」并清空筛选，确保新记录一定出现在列表里。
    activeTab.value = 'sent'
    sentFilters.page = 1
    sentFilters.keyword = ''
    sentFilters.status = ''
    await loadSent()
  } catch (error) {
    if (generation !== sendGeneration) return
    composeError.value = error instanceof Error && error.message ? error.message : '邮件发送失败，请稍后重试'
  } finally {
    if (generation === sendGeneration) sending.value = false
  }
}

async function openSentDetail(row: SentMessageSummary) {
  if (isAdminScope.value) return
  const generation = ++sentDetailGeneration
  try {
    const result = await inboxApi.sentGet(row.id)
    if (generation !== sentDetailGeneration) return
    sentDetail.value = result
    showSentHtml.value = Boolean(result.body_html)
    showSentDetail.value = true
  } catch {
    // The HTTP interceptor displays the error.
  }
}

/* ------------------------------------------------------------------ */
/* 真实收发信诊断                                                       */
/* ------------------------------------------------------------------ */

function resetDiagnostics() {
  diagnosticGeneration += 1
  diagnosing.value = false
  diagnosticReport.value = null
  diagnosticError.value = ''
}

function openDiagnostics() {
  if (diagnosing.value || !canUseMailTabs.value) return
  showDiagnostics.value = true
  diagnosticReport.value = null
  diagnosticError.value = ''
  void runDiagnose()
}

function closeDiagnostics() {
  showDiagnostics.value = false
  resetDiagnostics()
}

watch(showDiagnostics, (visible) => {
  if (!visible) resetDiagnostics()
})

async function runDiagnose() {
  if (diagnosing.value || isAdminScope.value || !canUseMailTabs.value) return
  const epoch = scopeEpoch
  const generation = ++diagnosticGeneration
  diagnosing.value = true
  diagnosticError.value = ''
  diagnosticReport.value = null
  try {
    const report = await inboxApi.diagnose()
    if (generation !== diagnosticGeneration || epoch !== scopeEpoch || isAdminScope.value) return
    diagnosticReport.value = report
    // 只有真实生成了测试邮件时才把用户带回收件箱并清空筛选，方便立刻看到「[收发信自检]」邮件。
    if (report.test_message_id !== null && report.test_message_id !== undefined) {
      activeTab.value = 'inbox'
      filters.page = 1
      filters.keyword = ''
      filters.unreadOnly = false
    }
    await loadMessages()
  } catch (error) {
    if (generation !== diagnosticGeneration || epoch !== scopeEpoch) return
    diagnosticError.value = error instanceof Error && error.message ? error.message : '诊断请求失败，请稍后重试'
  } finally {
    if (generation === diagnosticGeneration) diagnosing.value = false
  }
}

async function openDiagnosticTestMessage() {
  const testId = diagnosticReport.value?.test_message_id
  if (testId === null || testId === undefined || isAdminScope.value) return
  closeDiagnostics()
  activeTab.value = 'inbox'
  await openDetail({ id: testId })
}

async function retrySent(target: Pick<SentMessageSummary, 'id' | 'status'>) {
  if (isAdminScope.value || !canRetrySent(target.status) || retryingId.value !== null) return
  const id = target.id
  const epoch = scopeEpoch
  retryingId.value = id
  try {
    const updated = await inboxApi.sentRetry(id)
    if (epoch !== scopeEpoch || isAdminScope.value) return
    const info = describeSentResult(updated.status, updated.error)
    if (updated.status === 'sent') {
      message.success('邮件已发送')
    } else if (updated.status === 'outbox' || updated.status === 'pending') {
      message.warning(info.detail)
    } else {
      message.error(`${info.title}：${info.detail}`)
    }
    if (sentDetail.value?.id === id) sentDetail.value = updated
    if (lastSendResult.value?.id === id) lastSendResult.value = updated
    await loadSent()
  } catch {
    // The HTTP interceptor displays the error (for example: no outbound channel configured).
  } finally {
    if (epoch === scopeEpoch && retryingId.value === id) retryingId.value = null
  }
}

function confirmDeleteSent(target: Pick<SentMessageSummary, 'id' | 'subject' | 'to_emails'>) {
  const recipients = target.to_emails.length ? target.to_emails.join(', ') : '（无收件人）'
  dialog.warning({
    title: '删除发件记录',
    content: `确定删除发给「${recipients}」的邮件「${target.subject || '（无主题）'}」吗？删除后无法恢复。`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await inboxApi.sentRemove(target.id)
        if (sentDetail.value?.id === target.id) {
          showSentDetail.value = false
          sentDetail.value = null
        }
        if (lastSendResult.value?.id === target.id) lastSendResult.value = null
        message.success('发件记录已删除')
        if (sentData.value.items.length === 1 && sentFilters.page > 1) sentFilters.page -= 1
        if (!isAdminScope.value) await loadSent()
      } catch {
        // The HTTP interceptor displays the error.
      }
    },
  })
}

const columns: DataTableColumns<InboxMessageSummary> = [
  {
    title: '状态',
    key: 'is_read',
    width: 76,
    render(row) {
      return h(
        NTag,
        { size: 'small', bordered: false, type: row.is_read ? 'default' : 'warning' },
        { default: () => (row.is_read ? '已读' : '未读') },
      )
    },
  },
  {
    title: '发件人',
    key: 'from_email',
    minWidth: 205,
    render(row) {
      return h('div', { class: 'sender-cell' }, [
        h('strong', row.from_name || row.from_email),
        h('small', row.from_name ? row.from_email : row.sender || '—'),
      ])
    },
  },
  {
    title: '主题与摘要',
    key: 'subject',
    minWidth: 330,
    render(row) {
      return h('div', { class: 'subject-cell' }, [
        h('strong', { class: row.is_read ? '' : 'unread-title' }, row.subject || '（无主题）'),
        h('small', row.preview || '（无正文预览）'),
      ])
    },
  },
  {
    title: '收件时间',
    key: 'received_at',
    width: 154,
    render(row) {
      return h('span', { class: 'muted' }, formatDateTime(row.received_at))
    },
  },
  {
    title: '大小',
    key: 'size_bytes',
    width: 88,
    render(row) {
      return h('span', { class: 'muted' }, formatBytes(row.size_bytes))
    },
  },
  {
    title: '操作',
    key: 'actions',
    width: 150,
    fixed: 'right',
    render(row) {
      return h(
        NSpace,
        { size: 6, wrap: false },
        {
          default: () => [
            h(NButton, { size: 'small', secondary: true, type: 'primary', onClick: () => openDetail(row) }, { default: () => '阅读' }),
            h(NButton, { size: 'small', secondary: true, type: 'error', onClick: () => confirmDelete(row) }, { default: () => '删除' }),
          ],
        },
      )
    },
  },
]

const sentColumns: DataTableColumns<SentMessageSummary> = [
  {
    title: '状态',
    key: 'status',
    width: 164,
    render(row) {
      const meta = sentStatusMeta(row.status)
      return h(NTag, { size: 'small', bordered: false, type: meta.tagType }, { default: () => meta.label })
    },
  },
  {
    title: '收件人',
    key: 'to_emails',
    minWidth: 215,
    render(row) {
      const recipients = row.to_emails || []
      const joined = recipients.join(', ')
      return h('div', { class: 'sender-cell' }, [
        h('strong', { title: joined }, joined || '（无收件人）'),
        row.cc_emails.length || row.bcc_emails.length
          ? h('small', `抄送 ${row.cc_emails.length} 个 · 密送 ${row.bcc_emails.length} 个`)
          : null,
      ])
    },
  },
  {
    title: '主题与摘要',
    key: 'subject',
    minWidth: 300,
    render(row) {
      return h('div', { class: 'subject-cell' }, [
        h('strong', row.subject || '（无主题）'),
        h('small', row.preview || '（无正文预览）'),
        row.error && (row.status === 'failed' || row.status === 'bounced')
          ? h('small', { class: 'sent-error-text', title: row.error }, `错误原因：${row.error}`)
          : null,
      ])
    },
  },
  {
    title: '时间',
    key: 'created_at',
    width: 154,
    render(row) {
      return h('span', { class: 'muted' }, formatDateTime(row.created_at))
    },
  },
  {
    title: '操作',
    key: 'actions',
    width: 226,
    fixed: 'right',
    render(row) {
      const buttons = [
        h(
          NButton,
          { size: 'small', secondary: true, type: 'primary', onClick: () => openSentDetail(row) },
          { default: () => '查看详情' },
        ),
      ]
      if (canRetrySent(row.status)) {
        buttons.push(
          h(
            NButton,
            {
              size: 'small',
              secondary: true,
              type: 'warning',
              loading: retryingId.value === row.id,
              disabled: retryingId.value !== null && retryingId.value !== row.id,
              onClick: () => retrySent(row),
            },
            { default: () => '重试' },
          ),
        )
      }
      buttons.push(
        h(
          NButton,
          { size: 'small', secondary: true, type: 'error', onClick: () => confirmDeleteSent(row) },
          { default: () => '删除' },
        ),
      )
      return h(NSpace, { size: 6, wrap: false }, { default: () => buttons })
    },
  },
]
</script>

<template>
  <div class="admin-page inbox-page">
    <div class="page-head">
      <div>
        <p v-if="isAdminScope" class="eyebrow">MAILBOX INBOX</p>
        <h1>{{ pageTitle }}</h1>
        <p v-if="data.mailbox">
          <template v-if="isAdminScope">
            管理员正在查看 <code>{{ data.mailbox.address }}</code> 收到的邮件，包括未绑定用户的邮箱；打开邮件会将其标记为已读。管理员视图不显示个人发件箱与发信入口。
          </template>
          <template v-else>
            当前邮箱 <code>{{ data.mailbox.address }}</code>：在这里接收外部与站内邮件，也可以写邮件、查看已发送记录。只有绑定该邮箱的账号和管理员可以查看邮件内容。
          </template>
        </p>
        <p v-else>当前账号尚未分配邮箱地址，暂时无法使用站内收件箱。</p>
      </div>
      <div class="head-actions">
        <n-button v-if="isAdminScope" secondary @click="router.push('/admin/mailboxes')">
          <template #icon><n-icon :component="ArrowBackOutline" /></template>
          返回邮箱管理
        </n-button>
        <n-button
          v-if="canUseMailTabs"
          type="primary"
          :disabled="!canCompose"
          :title="canCompose ? '写邮件' : '当前邮箱已停用，无法发信'"
          @click="openCompose"
        >
          <template #icon><n-icon :component="CreateOutline" /></template>
          写邮件
        </n-button>
        <n-button
          v-if="canUseMailTabs"
          class="diagnose-button"
          secondary
          :loading="diagnosing"
          :disabled="diagnosing"
          :title="diagnosing ? '正在检测收发信…' : '检测收发信：真实探测本机 ESMTP、外发通道与公网 MX，并发送测试邮件到当前收件箱'"
          aria-label="检测收发信"
          @click="openDiagnostics"
        >
          <template #icon><n-icon :component="PulseOutline" /></template>
          检测收发信
        </n-button>
        <n-button secondary :loading="currentRefreshing" @click="refreshCurrent">
          <template #icon><n-icon :component="RefreshOutline" /></template>
          刷新
        </n-button>
      </div>
    </div>

    <section v-if="data.mailbox" class="inbox-banner">
      <span class="banner-icon"><n-icon :size="26" :component="MailOpenOutline" /></span>
      <div class="banner-main">
        <span class="banner-caption">{{ isAdminScope ? '正在管理的收件邮箱' : '我的站内邮箱' }}</span>
        <strong>{{ data.mailbox.address }}</strong>
        <div class="banner-mode">
          <span class="mode-title">投递模式</span>
          <span class="mode-pill" :class="`mode-${deliveryMode}`">{{ deliveryModeInfo.label }}</span>
          <span class="mode-desc">{{ deliveryModeInfo.description }}</span>
        </div>
      </div>
      <div class="banner-stats">
        <template v-if="viewingSent">
          <div><small>发件记录</small><b>{{ sentData.total }}</b></div>
        </template>
        <template v-else>
          <div><small>全部邮件</small><b>{{ data.total }}</b></div>
          <div><small>未读邮件</small><b class="unread-count" :class="{ zero: data.unread === 0 }">{{ data.unread }}</b></div>
        </template>
        <n-tag :bordered="false" size="small" :type="data.mailbox.status === 'active' ? 'success' : 'default'">
          {{ data.mailbox.status === 'active' ? '收件正常' : '邮箱已停用' }}
        </n-tag>
      </div>
    </section>

    <section v-if="!data.mailbox" class="admin-panel no-mailbox">
      <span class="no-mailbox-icon"><n-icon :size="34" :component="MailOpenOutline" /></span>
      <h2>还没有可用的收件邮箱</h2>
      <p>请联系管理员在「邮箱管理」中为你创建并绑定邮箱，或者让管理员在分配规则中开启注册自动分配。</p>
      <n-button v-if="auth.hasPermission('mailbox:manage')" type="primary" @click="router.push('/admin/mailboxes')">前往邮箱管理</n-button>
    </section>

    <section v-else class="admin-panel inbox-panel">
      <div v-if="canUseMailTabs" class="mail-tabs" role="tablist" aria-label="邮箱文件夹">
        <button
          type="button"
          role="tab"
          class="mail-tab"
          :class="{ active: activeTab === 'inbox' }"
          :aria-selected="activeTab === 'inbox'"
          @click="switchTab('inbox')"
        >
          <n-icon :component="MailOpenOutline" aria-hidden="true" />
          <span>收件箱</span>
        </button>
        <button
          type="button"
          role="tab"
          class="mail-tab"
          :class="{ active: activeTab === 'sent' }"
          :aria-selected="activeTab === 'sent'"
          @click="switchTab('sent')"
        >
          <n-icon :component="PaperPlaneOutline" aria-hidden="true" />
          <span>已发送</span>
        </button>
      </div>

      <template v-if="!viewingSent">
        <div class="toolbar-row inbox-toolbar">
          <n-input
            v-model:value="filters.keyword"
            placeholder="搜索发件人、主题、摘要或正文"
            clearable
            style="width: 290px"
            @keyup.enter="search"
          >
            <template #prefix><n-icon :component="SearchOutline" /></template>
          </n-input>
          <n-checkbox v-model:checked="filters.unreadOnly" @update:checked="search">只看未读</n-checkbox>
          <n-button type="primary" secondary @click="search">搜索</n-button>
          <span class="result-note">共 {{ data.total }} 封符合条件</span>
          <n-button
            class="mark-all-button"
            secondary
            :loading="markingAll"
            :disabled="data.unread === 0"
            @click="markAllRead"
          >
            <template #icon><n-icon :component="CheckmarkDoneOutline" /></template>
            全部标为已读
          </n-button>
        </div>

        <n-data-table
          remote
          :loading="loading"
          :columns="columns"
          :data="data.items"
          :pagination="pagination"
          :row-key="(row: InboxMessageSummary) => row.id"
          :scroll-x="1030"
          :bordered="false"
          :single-line="false"
          @update:page="changePage"
        >
          <template #empty>
            <div class="table-empty">
              <strong>{{ filters.keyword || filters.unreadOnly ? '没有符合条件的邮件' : '收件箱还是空的' }}</strong>
              <span v-if="filters.keyword || filters.unreadOnly">可以调整搜索关键字，或取消「只看未读」后再试。</span>
              <span v-else-if="isAdminScope">
                把外部邮件发送到 <code>{{ data.mailbox?.address }}</code> 即可在这里收到；同时请确认域名 MX 记录已指向本服务。
              </span>
              <span v-else>
                把邮件发送到 <code>{{ data.mailbox?.address }}</code> 即可在这里收到；外部来信请确认域名 MX 记录已指向本服务，也可以点击「写邮件」给本站用户发信。
              </span>
            </div>
          </template>
        </n-data-table>
      </template>

      <template v-else>
        <div
          v-if="lastSendResult && lastSendResultInfo"
          class="send-result-banner"
          :class="`tone-${lastSendResultInfo.tone}`"
          role="status"
        >
          <div class="send-result-copy">
            <strong>{{ lastSendResultInfo.title }}：{{ lastSendResult.subject || '（无主题）' }}</strong>
            <span>{{ lastSendResultInfo.detail }}</span>
          </div>
          <n-button size="small" quaternary @click="dismissLastSendResult">知道了</n-button>
        </div>

        <div class="toolbar-row inbox-toolbar">
          <n-input
            v-model:value="sentFilters.keyword"
            placeholder="搜索收件人、主题、摘要或正文"
            clearable
            style="width: 290px"
            @keyup.enter="searchSent"
          >
            <template #prefix><n-icon :component="SearchOutline" /></template>
          </n-input>
          <n-select
            v-model:value="sentFilters.status"
            :options="sentStatusOptions"
            style="width: 204px"
            @update:value="searchSent"
          />
          <n-button type="primary" secondary @click="searchSent">搜索</n-button>
          <span class="result-note">共 {{ sentData.total }} 封符合条件</span>
          <span v-if="!deliveryAvailable" class="outbox-hint">服务器未配置外发通道，仅本站用户可收到；外发邮件仅记录。</span>
        </div>

        <n-data-table
          remote
          :loading="sentLoading"
          :columns="sentColumns"
          :data="sentData.items"
          :pagination="sentPagination"
          :row-key="(row: SentMessageSummary) => row.id"
          :scroll-x="1060"
          :bordered="false"
          :single-line="false"
          @update:page="changeSentPage"
        >
          <template #empty>
            <div class="table-empty">
              <strong>{{ sentFilters.keyword || sentFilters.status ? '没有符合条件的发件记录' : '已发送文件夹还是空的' }}</strong>
              <span v-if="sentFilters.keyword || sentFilters.status">可以调整搜索关键字或状态筛选后再试。</span>
              <span v-else>从 <code>{{ data.mailbox?.address }}</code> 发出的邮件会显示在这里，点击右上角「写邮件」开始写第一封邮件。</span>
            </div>
          </template>
        </n-data-table>
      </template>
    </section>

    <n-modal
      v-model:show="showDetail"
      preset="card"
      :bordered="false"
      :style="{ width: 'min(880px, 95vw)' }"
      :title="detail?.subject || '邮件详情'"
    >
      <div v-if="detail" class="mail-detail">
        <div class="mail-meta-grid">
          <div>
            <span>发件人</span>
            <strong>{{ detail.from_name ? `${detail.from_name} <${detail.from_email}>` : detail.from_email }}</strong>
          </div>
          <div>
            <span>收件邮箱</span>
            <strong class="mono">{{ detail.to_email }}</strong>
          </div>
          <div>
            <span>收到时间</span>
            <strong>{{ formatDateTime(detail.received_at) }}</strong>
          </div>
          <div>
            <span>邮件大小</span>
            <strong>{{ formatBytes(detail.size_bytes) }}</strong>
          </div>
        </div>
        <p v-if="detail.sender && detail.sender !== detail.from_email" class="envelope-note">
          SMTP 信封发件人：<code>{{ detail.sender }}</code>
        </p>

        <div v-if="detail.attachments?.length" class="mail-attachments" aria-label="邮件附件">
          <div class="mail-attachments-title">
            <strong>附件</strong>
            <span>{{ detail.attachments.length }} 个</span>
          </div>
          <ul class="mail-attachment-list">
            <li v-for="attachment in detail.attachments" :key="attachment.id">
              <button
                type="button"
                class="mail-attachment"
                :class="{ downloading: downloadingAttachment === attachmentKey('inbox', detail.id, attachment.id) }"
                :disabled="downloadingAttachment !== null"
                :aria-busy="downloadingAttachment === attachmentKey('inbox', detail.id, attachment.id)"
                :title="`下载附件 ${attachment.filename}`"
                :aria-label="`下载附件 ${attachment.filename}（${formatBytes(attachment.size_bytes)}）`"
                @click="downloadInboxAttachment(attachment)"
              >
                <n-icon :component="AttachOutline" aria-hidden="true" />
                <span class="mail-attachment-name">{{ attachment.filename }}</span>
                <span class="mail-attachment-size">{{ formatBytes(attachment.size_bytes) }}</span>
                <span class="mail-attachment-action">
                  <n-icon :component="DownloadOutline" aria-hidden="true" />
                  {{ downloadingAttachment === attachmentKey('inbox', detail.id, attachment.id) ? '下载中…' : '下载' }}
                </span>
              </button>
            </li>
          </ul>
        </div>

        <div class="mail-body-head">
          <strong>邮件正文</strong>
          <div v-if="detail.body_html" class="view-switch">
            <n-button size="tiny" :secondary="!showHtml" :type="!showHtml ? 'primary' : 'default'" @click="showHtml = false">纯文本</n-button>
            <n-button size="tiny" :secondary="showHtml" :type="showHtml ? 'primary' : 'default'" @click="showHtml = true">网页视图</n-button>
          </div>
        </div>
        <pre v-if="!showHtml || !detail.body_html" class="mail-text-body">{{ detail.body_text || '（这封邮件没有可显示的文本正文）' }}</pre>
        <!-- sanitizedHtml is produced by DOMPurify's sanitizeEmailHtml before reaching v-html. -->
        <div v-else class="mail-html-body" v-html="sanitizedHtml"></div>
        <p v-if="showHtml && detail.body_html" class="mail-safety-note">
          网页内容已在浏览器中移除脚本、表单、内嵌框架、图片与外部样式；仅保留安全排版，不会自动加载远程资源或跟踪像素。
        </p>
      </div>
      <template #footer>
        <div class="modal-actions">
          <n-button v-if="detail" secondary type="error" @click="confirmDelete(detail)">
            <template #icon><n-icon :component="TrashOutline" /></template>
            删除邮件
          </n-button>
          <n-button @click="showDetail = false">关闭</n-button>
        </div>
      </template>
    </n-modal>

    <n-modal
      v-model:show="showSentDetail"
      preset="card"
      :bordered="false"
      :style="{ width: 'min(880px, 95vw)' }"
      :title="sentDetail?.subject || '发件详情'"
    >
      <div v-if="sentDetail" class="mail-detail sent-detail">
        <div class="mail-meta-grid">
          <div>
            <span>发件人</span>
            <strong>{{ sentDetail.from_name ? `${sentDetail.from_name} <${sentDetail.from_email}>` : sentDetail.from_email }}</strong>
          </div>
          <div>
            <span>状态</span>
            <strong class="sent-status-value">
              <n-tag size="small" :bordered="false" :type="sentStatusMeta(sentDetail.status).tagType">
                {{ sentStatusMeta(sentDetail.status).label }}
              </n-tag>
              <small v-if="sentDetail.attempts > 0" class="attempts-note">已尝试 {{ sentDetail.attempts }} / {{ sentDetail.max_attempts }} 次</small>
            </strong>
          </div>
          <div>
            <span>收件人</span>
            <strong class="mono">{{ sentDetail.to_emails.join(', ') || '—' }}</strong>
          </div>
          <div>
            <span>抄送</span>
            <strong class="mono">{{ sentDetail.cc_emails.join(', ') || '—' }}</strong>
          </div>
          <div>
            <span>密送</span>
            <strong class="mono">{{ sentDetail.bcc_emails.join(', ') || '—' }}</strong>
          </div>
          <div>
            <span>创建时间</span>
            <strong>{{ formatDateTime(sentDetail.created_at) }}</strong>
          </div>
          <div>
            <span>最近投递时间</span>
            <strong>{{ formatDateTime(sentDetail.last_attempt_at) }}</strong>
          </div>
          <div>
            <span>发送时间</span>
            <strong>{{ formatDateTime(sentDetail.sent_at) }}</strong>
          </div>
          <div v-if="sentDetail.message_id">
            <span>Message-ID</span>
            <strong class="mono">{{ sentDetail.message_id }}</strong>
          </div>
        </div>

        <div
          v-if="sentDetail.error || sentDetail.status === 'failed' || sentDetail.status === 'bounced'"
          class="sent-error-block"
          role="alert"
        >
          <strong>错误原因</strong>
          <p>{{ sentDetail.error || '服务器未返回具体错误原因。' }}</p>
        </div>
        <p v-else-if="sentDetail.status === 'outbox'" class="sent-outbox-note">
          已写入发件箱/待投递：服务器未配置外发通道，仅本站用户可收到。
        </p>

        <div v-if="sentDetail.attachments?.length" class="mail-attachments" aria-label="邮件附件">
          <div class="mail-attachments-title">
            <strong>附件</strong>
            <span>{{ sentDetail.attachments.length }} 个</span>
          </div>
          <ul class="mail-attachment-list">
            <li v-for="attachment in sentDetail.attachments" :key="attachment.id">
              <button
                type="button"
                class="mail-attachment"
                :class="{ downloading: downloadingAttachment === attachmentKey('sent', sentDetail.id, attachment.id) }"
                :disabled="downloadingAttachment !== null"
                :aria-busy="downloadingAttachment === attachmentKey('sent', sentDetail.id, attachment.id)"
                :title="`下载附件 ${attachment.filename}`"
                :aria-label="`下载附件 ${attachment.filename}（${formatBytes(attachment.size_bytes)}）`"
                @click="downloadSentAttachment(attachment)"
              >
                <n-icon :component="AttachOutline" aria-hidden="true" />
                <span class="mail-attachment-name">{{ attachment.filename }}</span>
                <span class="mail-attachment-size">{{ formatBytes(attachment.size_bytes) }}</span>
                <span class="mail-attachment-action">
                  <n-icon :component="DownloadOutline" aria-hidden="true" />
                  {{ downloadingAttachment === attachmentKey('sent', sentDetail.id, attachment.id) ? '下载中…' : '下载' }}
                </span>
              </button>
            </li>
          </ul>
        </div>

        <div class="mail-body-head">
          <strong>邮件正文</strong>
          <div v-if="sentDetail.body_html" class="view-switch">
            <n-button size="tiny" :secondary="!showSentHtml" :type="!showSentHtml ? 'primary' : 'default'" @click="showSentHtml = false">纯文本</n-button>
            <n-button size="tiny" :secondary="showSentHtml" :type="showSentHtml ? 'primary' : 'default'" @click="showSentHtml = true">网页视图</n-button>
          </div>
        </div>
        <pre v-if="!showSentHtml || !sentDetail.body_html" class="mail-text-body">{{ sentDetail.body_text || '（这封邮件没有可显示的文本正文）' }}</pre>
        <!-- sentSanitizedHtml is produced by DOMPurify's sanitizeEmailHtml before reaching v-html. -->
        <div v-else class="mail-html-body" v-html="sentSanitizedHtml"></div>
        <p v-if="showSentHtml && sentDetail.body_html" class="mail-safety-note">
          网页内容已在浏览器中移除脚本、表单、内嵌框架、图片与外部样式；仅保留安全排版，不会自动加载远程资源或跟踪像素。
        </p>
      </div>
      <template #footer>
        <div class="modal-actions">
          <n-button
            v-if="sentDetail && canRetrySent(sentDetail.status)"
            secondary
            type="warning"
            :loading="retryingId === sentDetail.id"
            @click="retrySent(sentDetail)"
          >
            重试发送
          </n-button>
          <n-button v-if="sentDetail" secondary type="error" @click="confirmDeleteSent(sentDetail)">
            <template #icon><n-icon :component="TrashOutline" /></template>
            删除记录
          </n-button>
          <n-button @click="showSentDetail = false">关闭</n-button>
        </div>
      </template>
    </n-modal>

    <MailComposer
      ref="composerRef"
      v-model:show="showCompose"
      :mailbox-address="data.mailbox?.address || ''"
      :sending="sending"
      :error="composeError"
      :result="sendResult"
      :max-attachments="composeMaxAttachments"
      :max-total-bytes="composeMaxTotalBytes"
      @send="submitCompose"
      @cancel="closeCompose"
      @close="closeCompose"
      @continue="continueCompose"
    />

    <n-modal
      v-model:show="showDiagnostics"
      preset="card"
      :bordered="false"
      :style="{ width: 'min(780px, 95vw)' }"
      title="收发信诊断"
    >
      <div
        class="diagnostic-modal"
        :class="diagnosticReport ? `diag-tone-${diagnosticMeta.tone}` : ''"
        aria-label="收发信诊断结果"
      >
        <div v-if="diagnosing" class="diag-running" role="status" aria-live="polite">
          <span class="diag-spinner" aria-hidden="true"></span>
          <strong>正在真实探测 SMTP 并发送测试邮件…</strong>
          <p>正在检查本机 ESMTP、外发通道、公网 MX 抽样，并发送一封「[收发信自检]」测试邮件到当前收件箱，可能需要数秒，请稍候。</p>
        </div>

        <div v-else-if="diagnosticError" class="diag-error" role="alert">
          <div class="diag-error-head">
            <n-icon :size="22" :component="CloseCircleOutline" aria-hidden="true" />
            <strong>诊断请求失败</strong>
          </div>
          <p class="diag-error-message">{{ diagnosticError }}</p>
          <p class="diag-error-hint">未能取得真实探测结果。请确认后端服务与登录状态正常后，点击下方「重新检测」。</p>
        </div>

        <template v-else-if="diagnosticReport">
          <div class="diag-summary" :class="`diag-tone-${diagnosticMeta.tone}`" role="status" aria-live="polite">
            <span class="diag-summary-icon">
              <n-icon :size="28" :component="diagnosticMeta.icon" aria-hidden="true" />
            </span>
            <div class="diag-summary-copy">
              <span class="diag-badge">{{ diagnosticMeta.label }}</span>
              <strong class="diag-summary-text">{{ diagnosticReport.summary || diagnosticMeta.description }}</strong>
              <p
                v-if="diagnosticMeta.tone !== 'success' || (diagnosticReport.summary && diagnosticReport.summary !== diagnosticMeta.description)"
                class="diag-summary-desc"
              >
                {{ diagnosticMeta.description }}
              </p>
            </div>
          </div>

          <dl class="diag-meta">
            <div>
              <dt>邮箱</dt>
              <dd>{{ diagnosticReport.mailbox?.address || data.mailbox?.address || '未分配' }}</dd>
            </div>
            <div>
              <dt>投递模式</dt>
              <dd>{{ deliveryModeMeta(diagnosticReport.delivery_mode).label }}</dd>
            </div>
            <div>
              <dt>总耗时</dt>
              <dd>{{ diagnosticReport.duration_ms }} ms</dd>
            </div>
            <div>
              <dt>检测时间</dt>
              <dd>{{ formatDateTime(diagnosticReport.checked_at) }}</dd>
            </div>
          </dl>

          <p v-if="diagnosticReport.test_subject" class="diag-test-note">
            测试邮件主题：<strong>{{ diagnosticReport.test_subject }}</strong>
          </p>

          <ul v-if="diagnosticReport.checks?.length" class="diag-checks" aria-label="逐项检测结果">
            <li
              v-for="check in diagnosticReport.checks"
              :key="check.id"
              class="diag-check"
              :class="`diag-check-${diagnosticCheckView(check.status).tone}`"
            >
              <span class="diag-check-icon" aria-hidden="true">
                <n-icon :size="19" :component="diagnosticCheckView(check.status).icon" />
              </span>
              <div class="diag-check-body">
                <div class="diag-check-head">
                  <strong>{{ check.label }}</strong>
                  <span class="diag-check-tag">{{ diagnosticCheckView(check.status).label }}</span>
                </div>
                <p class="diag-check-summary">{{ check.summary }}</p>
                <p v-if="check.detail" class="diag-check-detail">{{ check.detail }}</p>
              </div>
            </li>
          </ul>
          <p v-else class="diag-no-checks" role="alert">
            服务端未返回逐项检测结果，无法确认链路状态，请重新检测。
          </p>

          <p v-if="!hasTestMessage" class="diag-no-test" role="alert">
            本次未生成可打开的测试邮件，无法完成真实回环验证{{
              diagnosticMeta.tone === 'success' ? '，请重新检测确认。' : '；请先处理上方失败或警告项，再重新检测。'
            }}
          </p>
          <p v-else class="diag-test-ready">
            测试邮件已真实投递到当前收件箱，可点击「打开测试邮件」查看排版与附件能力。
          </p>
        </template>

        <div v-else class="diag-idle" role="status">
          <p>尚未开始检测，请点击「重新检测」。</p>
        </div>
      </div>
      <template #footer>
        <div class="modal-actions diag-actions">
          <n-button secondary class="diag-close-button" title="关闭诊断窗口" @click="closeDiagnostics">关闭</n-button>
          <n-button
            secondary
            class="diag-rerun-button"
            :loading="diagnosing"
            :disabled="diagnosing"
            title="重新检测收发信"
            @click="runDiagnose"
          >
            重新检测
          </n-button>
          <n-button
            v-if="hasTestMessage"
            type="primary"
            class="diag-open-test-button"
            title="打开测试邮件"
            @click="openDiagnosticTestMessage"
          >
            打开测试邮件
          </n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
.head-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.page-head code,
.table-empty code {
  padding: 1px 6px;
  border-radius: 6px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
  font-size: 12.5px;
  overflow-wrap: anywhere;
}

.inbox-banner {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 18px 20px;
  border: 1px solid color-mix(in srgb, var(--accent) 25%, var(--line));
  border-radius: var(--radius-md);
  background:
    radial-gradient(circle at 100% 0%, color-mix(in srgb, var(--accent-soft) 85%, transparent), transparent 24rem),
    var(--surface);
  box-shadow: var(--shadow-sm);
}

.banner-icon,
.no-mailbox-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 50px;
  height: 50px;
  border-radius: 15px;
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.banner-main {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  gap: 3px;
}

.banner-caption {
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 700;
  letter-spacing: 0.05em;
}

.banner-main > strong {
  font-family: var(--font-mono);
  font-size: 19px;
  overflow-wrap: anywhere;
}

.banner-mode {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px 8px;
  margin-top: 5px;
}

.mode-title {
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 700;
}

.mode-pill {
  display: inline-flex;
  align-items: center;
  padding: 1px 9px;
  border-radius: 99px;
  font-size: 11.5px;
  font-weight: 750;
  white-space: nowrap;
}

.mode-direct {
  color: var(--success);
  background: color-mix(in srgb, var(--success) 13%, transparent);
}

.mode-relay {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.mode-outbox {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 11%, transparent);
}

.mode-desc {
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.55;
}

.banner-stats {
  display: flex;
  align-items: center;
  gap: 22px;
}

.banner-stats > div {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 58px;
}

.banner-stats small {
  color: var(--muted);
  font-size: 11.5px;
}

.banner-stats b {
  font-family: var(--font-serif);
  font-size: 22px;
  line-height: 1.15;
}

.banner-stats .unread-count {
  color: var(--accent-strong);
}

.banner-stats .unread-count.zero {
  color: var(--muted);
}

.mail-tabs {
  display: inline-flex;
  gap: 4px;
  margin-bottom: 16px;
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--surface-soft);
}

.mail-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 7px 18px;
  border: 0;
  border-radius: 9px;
  color: var(--text-soft);
  background: transparent;
  font: inherit;
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
  transition: color 0.18s ease, background 0.18s ease, box-shadow 0.18s ease;
}

.mail-tab:hover {
  color: var(--accent-strong);
}

.mail-tab.active {
  color: var(--accent-contrast);
  background: linear-gradient(100deg, var(--accent), var(--accent-bright));
  box-shadow: 0 5px 12px rgba(var(--accent-rgb), 0.2);
}

.inbox-toolbar {
  margin-bottom: 16px;
}

.result-note {
  color: var(--muted);
  font-size: 12.5px;
}

.mark-all-button {
  margin-left: auto;
}

.outbox-hint {
  margin-left: auto;
  color: var(--accent-strong);
  font-size: 12px;
  font-weight: 650;
  line-height: 1.6;
}

.send-result-banner {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 16px;
  padding: 12px 14px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--surface-soft);
}

.send-result-banner.tone-success {
  border-color: color-mix(in srgb, var(--success) 35%, var(--line));
  background: color-mix(in srgb, var(--success) 9%, var(--surface));
}

.send-result-banner.tone-warning {
  border-color: color-mix(in srgb, var(--accent) 40%, var(--line));
  background: color-mix(in srgb, var(--accent-soft) 65%, var(--surface));
}

.send-result-banner.tone-error {
  border-color: color-mix(in srgb, var(--danger) 38%, var(--line));
  background: color-mix(in srgb, var(--danger) 8%, var(--surface));
}

.send-result-copy {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.send-result-copy strong {
  font-size: 13px;
  overflow-wrap: anywhere;
}

.send-result-copy span {
  color: var(--text-soft);
  font-size: 12.5px;
  line-height: 1.65;
  overflow-wrap: anywhere;
}

.no-mailbox {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 48px 24px;
  text-align: center;
}

.no-mailbox h2 {
  margin: 4px 0 0;
  font-family: var(--font-serif);
  font-size: 22px;
}

.no-mailbox p {
  max-width: 480px;
  margin: 0 0 8px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.8;
}

:deep(.sender-cell),
:deep(.subject-cell) {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

:deep(.sender-cell strong),
:deep(.subject-cell strong) {
  overflow: hidden;
  font-size: 13.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.sender-cell small) {
  overflow: hidden;
  color: var(--muted);
  font-size: 11.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.subject-cell small) {
  display: -webkit-box;
  overflow: hidden;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.55;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

:deep(.subject-cell .unread-title) {
  font-weight: 800;
}

:deep(.subject-cell .sent-error-text) {
  color: var(--danger);
  font-weight: 650;
}

:deep(.table-empty) {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 34px 16px;
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.7;
  text-align: center;
  white-space: normal;
}

:deep(.table-empty strong) {
  color: var(--text);
  font-size: 15px;
}

.mail-detail {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.mail-meta-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
  gap: 12px 20px;
  padding: 14px 16px;
  border: 1px solid var(--line);
  border-radius: 13px;
  background: var(--surface-soft);
}

.mail-meta-grid > div {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.mail-meta-grid span {
  color: var(--muted);
  font-size: 11.5px;
}

.mail-meta-grid strong {
  font-size: 13px;
  overflow-wrap: anywhere;
}

.mail-meta-grid .mono {
  font-family: var(--font-mono);
  font-size: 12.5px;
}

.sent-status-value {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 8px;
}

.attempts-note {
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 500;
}

.sent-error-block {
  padding: 12px 14px;
  border: 1px solid color-mix(in srgb, var(--danger) 38%, var(--line));
  border-radius: 12px;
  background: color-mix(in srgb, var(--danger) 8%, var(--surface));
}

.sent-error-block strong {
  display: block;
  color: var(--danger);
  font-size: 12.5px;
}

.sent-error-block p {
  margin: 4px 0 0;
  color: var(--text-soft);
  font-size: 12.5px;
  line-height: 1.7;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.sent-outbox-note {
  margin: 0;
  padding: 11px 13px;
  border: 1px solid color-mix(in srgb, var(--accent) 35%, var(--line));
  border-radius: 12px;
  color: var(--text-soft);
  background: color-mix(in srgb, var(--accent-soft) 65%, var(--surface));
  font-size: 12.5px;
  line-height: 1.7;
}

.envelope-note {
  margin: -6px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  overflow-wrap: anywhere;
}

.envelope-note code {
  font-family: var(--font-mono);
}

.mail-body-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.mail-body-head strong {
  font-size: 14px;
}

.view-switch {
  display: flex;
  gap: 6px;
}

.mail-text-body {
  min-height: 160px;
  max-height: 52vh;
  margin: 0;
  padding: 16px 18px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 13px;
  color: var(--text);
  background: var(--surface-soft);
  font-family: var(--font-sans);
  font-size: 14px;
  line-height: 1.85;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  tab-size: 4;
}

.mail-html-body {
  --mail-ink: #2b2438;
  --mail-soft: #554d66;
  --mail-lavender: #5a4694;
  --mail-line: #e2daea;
  min-height: 160px;
  max-height: 52vh;
  padding: 18px 20px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 13px;
  color: var(--mail-ink);
  background: #fffdf8;
  font-size: 14px;
  line-height: 1.8;
  overflow-wrap: anywhere;
  word-break: break-word;
}

.mail-html-body :deep(p) {
  margin: 0 0 0.85em;
}

.mail-html-body :deep(p:last-child) {
  margin-bottom: 0;
}

.mail-html-body :deep(h1),
.mail-html-body :deep(h2),
.mail-html-body :deep(h3) {
  margin: 0.85em 0 0.45em;
  color: var(--mail-ink);
  font-family: var(--font-serif);
  font-weight: 800;
  line-height: 1.35;
}

.mail-html-body :deep(h1) {
  font-size: 1.72em;
}

.mail-html-body :deep(h2) {
  font-size: 1.42em;
}

.mail-html-body :deep(h3) {
  font-size: 1.18em;
}

.mail-html-body :deep(h1:first-child),
.mail-html-body :deep(h2:first-child),
.mail-html-body :deep(h3:first-child) {
  margin-top: 0;
}

.mail-html-body :deep(ul),
.mail-html-body :deep(ol) {
  margin: 0.55em 0 0.9em;
  padding-left: 1.65em;
}

.mail-html-body :deep(ul) {
  list-style: disc outside;
}

.mail-html-body :deep(ol) {
  list-style: decimal outside;
}

.mail-html-body :deep(li) {
  margin: 0.22em 0;
}

.mail-html-body :deep(blockquote) {
  margin: 0.9em 0;
  padding: 0.55em 0.95em;
  border-left: 3px solid #8a74c4;
  border-radius: 0 8px 8px 0;
  color: var(--mail-soft);
  background: #f5f1fa;
}

.mail-html-body :deep(pre) {
  margin: 0.85em 0;
  padding: 11px 13px;
  overflow-x: auto;
  border: 1px solid #e8e1ef;
  border-radius: 10px;
  color: #30283f;
  background: #f5f2f8;
  font-family: var(--font-mono);
  font-size: 12.5px;
  line-height: 1.65;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.mail-html-body :deep(code) {
  padding: 1px 5px;
  border-radius: 5px;
  color: #4f3c82;
  background: #f3eff8;
  font-family: var(--font-mono);
  font-size: 0.92em;
}

.mail-html-body :deep(pre code) {
  padding: 0;
  color: inherit;
  background: transparent;
  font-size: inherit;
}

.mail-html-body :deep(a) {
  color: var(--mail-lavender);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.mail-html-body :deep(hr) {
  margin: 1.05em 0;
  border: 0;
  border-top: 1px solid #d5cbe2;
}

.mail-html-body :deep(font),
.mail-html-body :deep(span) {
  /* 让 execCommand / 邮件客户端写入的 font、span 内联样式（颜色、字号、高亮、字体）原样生效。 */
  line-height: inherit;
}

.mail-html-body :deep(b),
.mail-html-body :deep(strong) {
  font-weight: 800;
}

.mail-html-body :deep(i),
.mail-html-body :deep(em) {
  font-style: italic;
}

.mail-html-body :deep(u) {
  text-decoration: underline;
}

.mail-html-body :deep(s),
.mail-html-body :deep(strike),
.mail-html-body :deep(del) {
  text-decoration: line-through;
}

.mail-html-body :deep(table) {
  max-width: 100%;
  border-collapse: collapse;
}

.mail-html-body :deep(td),
.mail-html-body :deep(th) {
  padding: 4px 8px;
  border: 1px solid var(--mail-line);
  vertical-align: top;
}

.mail-attachments {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 14px;
  border: 1px solid color-mix(in srgb, var(--accent) 24%, var(--line));
  border-radius: 13px;
  background: color-mix(in srgb, var(--accent-soft) 42%, var(--surface));
}

.mail-attachments-title {
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.mail-attachments-title strong {
  font-size: 13px;
}

.mail-attachments-title span {
  color: var(--muted);
  font-size: 11.5px;
}

.mail-attachment-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.mail-attachment {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  min-width: 0;
  padding: 8px 11px;
  border: 1px solid var(--line);
  border-radius: 10px;
  color: var(--text);
  background: var(--surface);
  font: inherit;
  font-size: 12.5px;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.16s ease, background 0.16s ease, box-shadow 0.16s ease;
}

.mail-attachment:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--accent) 55%, var(--line));
  background: var(--surface);
  box-shadow: 0 4px 12px rgba(var(--accent-rgb), 0.12);
}

.mail-attachment:focus-visible {
  outline: 2px solid var(--accent-strong);
  outline-offset: 2px;
}

.mail-attachment:disabled {
  opacity: 0.6;
  cursor: progress;
}

.mail-attachment > .n-icon {
  flex-shrink: 0;
  color: var(--accent-strong);
  font-size: 17px;
}

.mail-attachment-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  font-weight: 700;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.mail-attachment-size {
  flex-shrink: 0;
  color: var(--muted);
  font-family: var(--font-mono);
  font-size: 11.5px;
  white-space: nowrap;
}

.mail-attachment-action {
  display: inline-flex;
  flex-shrink: 0;
  align-items: center;
  gap: 4px;
  color: var(--accent-strong);
  font-size: 12px;
  font-weight: 700;
  white-space: nowrap;
}

.mail-safety-note {
  margin: -6px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.6;
}

.compose-form {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.compose-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.compose-field > label {
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 750;
}

.compose-field > small {
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.6;
}

.compose-field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 14px;
}

.compose-field-tip {
  margin: -8px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.6;
}

.compose-error {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--danger) 38%, var(--line));
  border-radius: 10px;
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 8%, var(--surface));
  font-size: 12.5px;
  line-height: 1.65;
  overflow-wrap: anywhere;
}

.compose-result {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--surface-soft);
}

.compose-result.tone-success {
  border-color: color-mix(in srgb, var(--success) 35%, var(--line));
  background: color-mix(in srgb, var(--success) 9%, var(--surface));
}

.compose-result.tone-warning {
  border-color: color-mix(in srgb, var(--accent) 40%, var(--line));
  background: color-mix(in srgb, var(--accent-soft) 65%, var(--surface));
}

.compose-result.tone-error {
  border-color: color-mix(in srgb, var(--danger) 38%, var(--line));
  background: color-mix(in srgb, var(--danger) 8%, var(--surface));
}

.compose-result-head {
  display: flex;
  align-items: center;
  gap: 9px;
}

.result-dot {
  flex-shrink: 0;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: var(--muted);
}

.compose-result.tone-success .result-dot {
  background: var(--success);
}

.compose-result.tone-warning .result-dot {
  background: var(--accent-strong);
}

.compose-result.tone-error .result-dot {
  background: var(--danger);
}

.compose-result-head strong {
  font-family: var(--font-serif);
  font-size: 21px;
  line-height: 1.3;
}

.compose-result-detail {
  margin: 0;
  color: var(--text-soft);
  font-size: 13.5px;
  line-height: 1.75;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.compose-result-meta {
  display: grid;
  gap: 7px;
  margin: 0;
  padding-top: 12px;
  border-top: 1px dashed var(--line-strong);
}

.compose-result-meta > div {
  display: grid;
  grid-template-columns: 70px minmax(0, 1fr);
  gap: 10px;
  align-items: baseline;
}

.compose-result-meta dt {
  color: var(--muted);
  font-size: 12px;
}

.compose-result-meta dd {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.65;
  overflow-wrap: anywhere;
}

.compose-result-meta .error-text {
  color: var(--danger);
  font-weight: 650;
}

.compose-result-note {
  margin: 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.65;
}

.diagnostic-modal {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-height: 120px;
}

.diag-running {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 34px 22px;
  border: 1px dashed color-mix(in srgb, var(--accent) 45%, var(--line-strong));
  border-radius: 14px;
  text-align: center;
  background:
    radial-gradient(circle at 50% 0%, color-mix(in srgb, var(--accent-soft) 75%, transparent), transparent 20rem),
    var(--surface);
}

.diag-spinner {
  width: 36px;
  height: 36px;
  border: 3px solid color-mix(in srgb, var(--accent) 26%, var(--line));
  border-top-color: var(--accent-strong);
  border-radius: 50%;
  animation: diag-spin 0.85s linear infinite;
}

@keyframes diag-spin {
  to {
    transform: rotate(360deg);
  }
}

.diag-running strong {
  color: var(--text);
  font-family: var(--font-serif);
  font-size: 18px;
  line-height: 1.45;
}

.diag-running p {
  max-width: 520px;
  margin: 0;
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.75;
}

.diag-error {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 16px;
  border: 1px solid color-mix(in srgb, var(--danger) 42%, var(--line));
  border-radius: 14px;
  background: color-mix(in srgb, var(--danger) 8%, var(--surface));
}

.diag-error-head {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--danger);
  font-size: 15px;
}

.diag-error-message {
  margin: 0;
  color: var(--danger);
  font-size: 13.5px;
  font-weight: 650;
  line-height: 1.7;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.diag-error-hint {
  margin: 0;
  color: var(--text-soft);
  font-size: 12px;
  line-height: 1.7;
}

.diag-summary {
  display: flex;
  align-items: flex-start;
  gap: 13px;
  padding: 15px 16px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--surface-soft);
}

.diag-summary-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 46px;
  height: 46px;
  border-radius: 13px;
  color: var(--muted);
  background: var(--surface-strong);
}

.diag-summary-copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.diag-badge {
  align-self: flex-start;
  padding: 1px 9px;
  border-radius: 99px;
  color: var(--muted);
  background: var(--surface-strong);
  font-size: 11px;
  font-weight: 800;
  letter-spacing: 0.04em;
}

.diag-summary-text {
  color: var(--text);
  font-family: var(--font-serif);
  font-size: 18px;
  line-height: 1.45;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.diag-summary-desc {
  margin: 0;
  color: var(--text-soft);
  font-size: 12.5px;
  line-height: 1.65;
  overflow-wrap: anywhere;
}

.diag-summary.diag-tone-success {
  border-color: color-mix(in srgb, var(--success) 40%, var(--line));
  background: color-mix(in srgb, var(--success) 8%, var(--surface));
}

.diag-tone-success .diag-summary-icon {
  color: var(--success);
  background: color-mix(in srgb, var(--success) 14%, transparent);
}

.diag-tone-success .diag-badge {
  color: var(--success);
  background: color-mix(in srgb, var(--success) 14%, transparent);
}

.diag-summary.diag-tone-warning {
  border-color: color-mix(in srgb, #c2831c 48%, var(--line));
  background: color-mix(in srgb, #e9ad45 12%, var(--surface));
}

.diag-tone-warning .diag-summary-icon {
  color: #9a6210;
  background: color-mix(in srgb, #e9ad45 22%, transparent);
}

.diag-tone-warning .diag-badge {
  color: #80500a;
  background: color-mix(in srgb, #e9ad45 26%, transparent);
}

.diag-summary.diag-tone-error {
  border-color: color-mix(in srgb, var(--danger) 44%, var(--line));
  background: color-mix(in srgb, var(--danger) 9%, var(--surface));
}

.diag-tone-error .diag-summary-icon {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 14%, transparent);
}

.diag-tone-error .diag-badge {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 14%, transparent);
}

.diag-meta {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px 14px;
  margin: 0;
  padding: 12px 14px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--surface-soft);
}

.diag-meta > div {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.diag-meta dt {
  color: var(--muted);
  font-size: 11.5px;
}

.diag-meta dd {
  margin: 0;
  color: var(--text);
  font-size: 13px;
  font-weight: 700;
  overflow-wrap: anywhere;
}

.diag-test-note {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: 11px;
  color: var(--text-soft);
  background: var(--surface-soft);
  font-size: 12.5px;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.diag-test-note strong {
  color: var(--text);
}

.diag-test-ready {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--success) 32%, var(--line));
  border-radius: 11px;
  color: var(--success);
  background: color-mix(in srgb, var(--success) 8%, var(--surface));
  font-size: 12.5px;
  font-weight: 650;
  line-height: 1.7;
}

.diag-no-test,
.diag-no-checks {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, #c2831c 42%, var(--line));
  border-radius: 11px;
  color: #85540c;
  background: color-mix(in srgb, #e9ad45 12%, var(--surface));
  font-size: 12.5px;
  font-weight: 650;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.diag-no-checks {
  border-color: color-mix(in srgb, var(--danger) 38%, var(--line));
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 8%, var(--surface));
}

.diag-checks {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.diag-check {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 11px 12px;
  border: 1px solid var(--line);
  border-left-width: 4px;
  border-radius: 11px;
  background: var(--surface);
}

.diag-check-success {
  border-left-color: var(--success);
}

.diag-check-warning {
  border-left-color: #d08c22;
  background: color-mix(in srgb, #e9ad45 7%, var(--surface));
}

.diag-check-error {
  border-left-color: var(--danger);
  background: color-mix(in srgb, var(--danger) 6%, var(--surface));
}

.diag-check-neutral {
  border-left-color: var(--line-strong);
  background: var(--surface-soft);
}

.diag-check-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 28px;
  height: 28px;
  border-radius: 50%;
  color: var(--muted);
  background: var(--surface-strong);
}

.diag-check-success .diag-check-icon {
  color: var(--success);
  background: color-mix(in srgb, var(--success) 12%, transparent);
}

.diag-check-warning .diag-check-icon {
  color: #9a6210;
  background: color-mix(in srgb, #e9ad45 20%, transparent);
}

.diag-check-error .diag-check-icon {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 12%, transparent);
}

.diag-check-body {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.diag-check-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px 8px;
}

.diag-check-head strong {
  color: var(--text);
  font-size: 13.5px;
}

.diag-check-tag {
  padding: 1px 8px;
  border-radius: 99px;
  color: var(--muted);
  background: var(--surface-strong);
  font-size: 10.5px;
  font-weight: 800;
  white-space: nowrap;
}

.diag-check-success .diag-check-tag {
  color: var(--success);
  background: color-mix(in srgb, var(--success) 12%, transparent);
}

.diag-check-warning .diag-check-tag {
  color: #80500a;
  background: color-mix(in srgb, #e9ad45 24%, transparent);
}

.diag-check-error .diag-check-tag {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 12%, transparent);
}

.diag-check-summary {
  margin: 0;
  color: var(--text);
  font-size: 12.5px;
  font-weight: 650;
  line-height: 1.65;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.diag-check-detail {
  margin: 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.7;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.diag-check-warning .diag-check-detail,
.diag-check-error .diag-check-detail {
  color: var(--text-soft);
  font-weight: 550;
}

.diag-idle {
  padding: 24px;
  color: var(--muted);
  font-size: 13px;
  text-align: center;
}

.diag-idle p {
  margin: 0;
}

.diag-actions {
  flex-wrap: wrap;
}

.modal-actions {
  display: flex;
  justify-content: flex-end;
  gap: 9px;
}

@media (max-width: 720px) {
  .inbox-banner {
    align-items: flex-start;
    flex-wrap: wrap;
  }

  .banner-stats {
    width: 100%;
    padding-left: 64px;
  }

  .mail-tabs {
    display: flex;
    width: 100%;
  }

  .mail-tab {
    flex: 1;
    justify-content: center;
  }

  .mark-all-button,
  .outbox-hint {
    margin-left: 0;
  }

  .mail-meta-grid {
    grid-template-columns: 1fr;
  }

  .diag-meta {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .mail-attachment {
    flex-wrap: wrap;
  }

  .mail-attachment-action {
    margin-left: auto;
  }

  .compose-field-grid {
    grid-template-columns: 1fr;
  }
}
</style>
