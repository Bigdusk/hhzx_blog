<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import {
  ArrowBackOutline,
  CheckmarkDoneOutline,
  CreateOutline,
  MailOpenOutline,
  PaperPlaneOutline,
  RefreshOutline,
  SearchOutline,
  TrashOutline,
} from '@vicons/ionicons5'
import { inboxApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import { dialog, message } from '@/utils/feedback'
import { formatDateTime } from '@/utils/format'
import {
  canRetrySent,
  deliveryModeMeta,
  describeSentResult,
  parseMailAddresses,
  sentStatusMeta,
} from '@/utils/mail'
import { sanitizeEmailHtml } from '@/utils/sanitize'
import type {
  DeliveryMode,
  InboxMessageDetail,
  InboxMessageSummary,
  InboxPage,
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
const composeForm = reactive({ to: '', cc: '', bcc: '', subject: '', body_text: '' })
const sendResult = ref<SentMessageDetail | null>(null)
const lastSendResult = ref<SentMessageDetail | null>(null)

let listGeneration = 0
let sentGeneration = 0
let detailGeneration = 0
let sentDetailGeneration = 0
let sendGeneration = 0
let scopeEpoch = 0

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

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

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

async function openDetail(row: InboxMessageSummary) {
  const generation = ++detailGeneration
  const adminScope = isAdminScope.value
  const mailboxId = scopeMailboxId.value
  try {
    const result = adminScope
      ? await inboxApi.adminGet(mailboxId as number, row.id)
      : await inboxApi.get(row.id)
    if (generation !== detailGeneration) return
    detail.value = result
    showHtml.value = false
    showDetail.value = true
    // Opening marks the message as read; reload the list and unread counter in the background.
    await loadMessages()
  } catch {
    // The HTTP interceptor displays the error.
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
  composeForm.to = ''
  composeForm.cc = ''
  composeForm.bcc = ''
  composeForm.subject = ''
  composeForm.body_text = ''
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
  const to = parseMailAddresses(composeForm.to)
  const cc = parseMailAddresses(composeForm.cc)
  const bcc = parseMailAddresses(composeForm.bcc)
  if (to.length === 0) {
    composeError.value = '请至少填写一个收件人地址'
    message.warning(composeError.value)
    return
  }
  if (!composeForm.body_text.trim()) {
    composeError.value = '请填写邮件正文'
    message.warning(composeError.value)
    return
  }
  composeError.value = ''
  const generation = ++sendGeneration
  sending.value = true
  try {
    const result = await inboxApi.send({
      to,
      cc,
      bcc,
      subject: composeForm.subject.trim(),
      body_text: composeForm.body_text,
    })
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
    showSentHtml.value = false
    showSentDetail.value = true
  } catch {
    // The HTTP interceptor displays the error.
  }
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
          网页内容已在浏览器中移除脚本、表单、内嵌框架与图片；不会自动加载远程图片或跟踪像素。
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
          网页内容已在浏览器中移除脚本、表单、内嵌框架与图片；不会自动加载远程图片或跟踪像素。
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

    <n-modal
      v-model:show="showCompose"
      preset="card"
      :bordered="false"
      :style="{ width: 'min(760px, 95vw)' }"
      title="写邮件"
      :mask-closable="!sending"
      :closable="!sending"
      :close-on-esc="!sending"
    >
      <div class="compose-body">
        <div
          v-if="sendResult && sendResultInfo"
          class="compose-result"
          :class="`tone-${sendResultInfo.tone}`"
          role="status"
        >
          <div class="compose-result-head">
            <span class="result-dot" aria-hidden="true"></span>
            <strong>{{ sendResultInfo.title }}</strong>
          </div>
          <p class="compose-result-detail">{{ sendResultInfo.detail }}</p>
          <dl class="compose-result-meta">
            <div>
              <dt>主题</dt>
              <dd>{{ sendResult.subject || '（无主题）' }}</dd>
            </div>
            <div>
              <dt>收件人</dt>
              <dd>{{ sendResult.to_emails.join(', ') || '—' }}</dd>
            </div>
            <div v-if="sendResult.cc_emails.length">
              <dt>抄送</dt>
              <dd>{{ sendResult.cc_emails.join(', ') }}</dd>
            </div>
            <div v-if="sendResult.bcc_emails.length">
              <dt>密送</dt>
              <dd>{{ sendResult.bcc_emails.join(', ') }}</dd>
            </div>
            <div v-if="sendResult.error">
              <dt>错误原因</dt>
              <dd class="error-text">{{ sendResult.error }}</dd>
            </div>
          </dl>
          <p class="compose-result-note">这封邮件已保存到「已发送」，可在列表中查看详情、重试或删除。</p>
        </div>

        <div v-else class="compose-form">
          <div class="compose-field">
            <label for="compose-to">收件人</label>
            <n-input
              v-model:value="composeForm.to"
              :disabled="sending"
              placeholder="收件人邮箱，多个地址用逗号、分号或空格分隔"
              :input-props="{ id: 'compose-to', 'aria-label': '收件人' }"
            />
            <small>必填，多个地址可用逗号、分号或空格分隔。</small>
          </div>
          <div class="compose-field-grid">
            <div class="compose-field">
              <label for="compose-cc">抄送</label>
              <n-input
                v-model:value="composeForm.cc"
                :disabled="sending"
                placeholder="抄送邮箱（选填），多个地址用逗号、分号或空格分隔"
                :input-props="{ id: 'compose-cc', 'aria-label': '抄送' }"
              />
            </div>
            <div class="compose-field">
              <label for="compose-bcc">密送</label>
              <n-input
                v-model:value="composeForm.bcc"
                :disabled="sending"
                placeholder="密送邮箱（选填），多个地址用逗号、分号或空格分隔"
                :input-props="{ id: 'compose-bcc', 'aria-label': '密送' }"
              />
            </div>
          </div>
          <p class="compose-field-tip">抄送、密送同样支持用逗号、分号或空格分隔多个地址；密送地址不会出现在收件人看到的邮件头里。</p>
          <div class="compose-field">
            <label for="compose-subject">主题</label>
            <n-input
              v-model:value="composeForm.subject"
              :disabled="sending"
              :maxlength="200"
              placeholder="邮件主题"
              :input-props="{ id: 'compose-subject', 'aria-label': '主题' }"
            />
          </div>
          <div class="compose-field">
            <label for="compose-body">正文</label>
            <n-input
              v-model:value="composeForm.body_text"
              type="textarea"
              :disabled="sending"
              :autosize="{ minRows: 8, maxRows: 16 }"
              placeholder="写下邮件正文…"
              :input-props="{ id: 'compose-body', 'aria-label': '正文' }"
            />
          </div>
          <p v-if="composeError" class="compose-error" role="alert">{{ composeError }}</p>
        </div>
      </div>
      <template #footer>
        <div class="modal-actions">
          <template v-if="sendResult">
            <n-button secondary :disabled="sending" @click="continueCompose">再写一封</n-button>
            <n-button type="primary" :disabled="sending" @click="closeCompose">关闭</n-button>
          </template>
          <template v-else>
            <n-button :disabled="sending" @click="closeCompose">取消</n-button>
            <n-button type="primary" :loading="sending" @click="submitCompose">{{ sending ? '发送中…' : '发送' }}</n-button>
          </template>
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
  min-height: 160px;
  max-height: 52vh;
  padding: 16px 18px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 13px;
  color: var(--text);
  background: #fffdf8;
  font-size: 14px;
  line-height: 1.8;
  overflow-wrap: anywhere;
}

.mail-html-body :deep(table) {
  max-width: 100%;
  border-collapse: collapse;
}

.mail-html-body :deep(a) {
  color: var(--accent-strong);
  text-decoration: underline;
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

  .compose-field-grid {
    grid-template-columns: 1fr;
  }
}
</style>
