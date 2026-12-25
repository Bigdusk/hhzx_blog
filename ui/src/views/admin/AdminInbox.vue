<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import {
  ArrowBackOutline,
  CheckmarkDoneOutline,
  MailOpenOutline,
  RefreshOutline,
  SearchOutline,
  TrashOutline,
} from '@vicons/ionicons5'
import { inboxApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import { dialog, message } from '@/utils/feedback'
import { formatDateTime } from '@/utils/format'
import { sanitizeEmailHtml } from '@/utils/sanitize'
import type { InboxMessageDetail, InboxMessageSummary, InboxPage } from '@/types'

const PAGE_SIZE = 15
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const loading = ref(false)
const markingAll = ref(false)
const data = ref<InboxPage>({ mailbox: null, items: [], total: 0, unread: 0, page: 1, size: PAGE_SIZE })
const filters = reactive({ page: 1, keyword: '', unreadOnly: false })
const showDetail = ref(false)
const detail = ref<InboxMessageDetail | null>(null)
const showHtml = ref(false)
let listGeneration = 0
let detailGeneration = 0

const scopeMailboxId = computed<number | null>(() => {
  if (!auth.hasPermission('mailbox:manage')) return null
  const raw = Array.isArray(route.query.mailbox_id) ? route.query.mailbox_id[0] : route.query.mailbox_id
  if (!raw) return null
  const id = Number(raw)
  return Number.isInteger(id) && id > 0 ? id : null
})
const isAdminScope = computed(() => scopeMailboxId.value !== null)
const pageTitle = computed(() => (isAdminScope.value ? '邮箱收件箱' : '我的收件箱'))
const sanitizedHtml = computed(() => (detail.value?.body_html ? sanitizeEmailHtml(detail.value.body_html) : ''))
const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: data.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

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

onMounted(loadMessages)
watch(scopeMailboxId, () => {
  detailGeneration += 1
  filters.page = 1
  filters.keyword = ''
  filters.unreadOnly = false
  showDetail.value = false
  detail.value = null
  loadMessages()
})

function search() {
  filters.page = 1
  loadMessages()
}

function changePage(page: number) {
  filters.page = page
  loadMessages()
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
</script>

<template>
  <div class="admin-page inbox-page">
    <div class="page-head">
      <div>
        <p v-if="isAdminScope" class="eyebrow">MAILBOX INBOX</p>
        <h1>{{ pageTitle }}</h1>
        <p v-if="data.mailbox">
          <template v-if="isAdminScope">
            管理员正在查看 <code>{{ data.mailbox.address }}</code> 收到的邮件，包括未绑定用户的邮箱；打开邮件会将其标记为已读。
          </template>
          <template v-else>
            外部邮件会投递到 <code>{{ data.mailbox.address }}</code>。只有绑定该邮箱的账号和管理员可以查看邮件内容。
          </template>
        </p>
        <p v-else>当前账号尚未分配邮箱地址，暂时无法使用站内收件箱。</p>
      </div>
      <div class="head-actions">
        <n-button v-if="isAdminScope" secondary @click="router.push('/admin/mailboxes')">
          <template #icon><n-icon :component="ArrowBackOutline" /></template>
          返回邮箱管理
        </n-button>
        <n-button secondary :loading="loading" @click="loadMessages">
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
      </div>
      <div class="banner-stats">
        <div><small>全部邮件</small><b>{{ data.total }}</b></div>
        <div><small>未读邮件</small><b class="unread-count" :class="{ zero: data.unread === 0 }">{{ data.unread }}</b></div>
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
            <span v-else>把外部邮件发送到 <code>{{ data.mailbox?.address }}</code> 即可在这里收到；同时请确认域名 MX 记录已指向本服务。</span>
          </div>
        </template>
      </n-data-table>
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

.banner-main strong {
  font-family: var(--font-mono);
  font-size: 19px;
  overflow-wrap: anywhere;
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

  .mark-all-button {
    margin-left: 0;
  }

  .mail-meta-grid {
    grid-template-columns: 1fr;
  }
}
</style>
