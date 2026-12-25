<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, watch } from 'vue'
import { NButton, NTag, type DataTableColumns } from 'naive-ui'
import { SearchOutline } from '@vicons/ionicons5'
import { auditApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import { message } from '@/utils/feedback'
import type { AuditLogItem, EmailOutboxItem, PageData } from '@/types'
import { formatDateTime } from '@/utils/format'

const PAGE_SIZE = 20
const auth = useAuthStore()
const canViewEmails = computed(() => auth.permissions.includes('*'))
const tab = ref<'audit' | 'emails'>('audit')
const loading = ref(false)
const retryingId = ref<number | null>(null)
const logs = ref<PageData<AuditLogItem>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const emails = ref<PageData<EmailOutboxItem>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const filters = reactive({ keyword: '', page: 1 })

const logPagination = computed(() => ({ page: filters.page, pageSize: PAGE_SIZE, itemCount: logs.value.total, showSizePicker: false, pageSlot: 5 }))
const emailPagination = computed(() => ({ page: filters.page, pageSize: PAGE_SIZE, itemCount: emails.value.total, showSizePicker: false, pageSlot: 5 }))

async function loadLogs() {
  loading.value = true
  try {
    logs.value = await auditApi.logs({ page: filters.page, size: PAGE_SIZE, keyword: filters.keyword.trim() || undefined })
  } finally { loading.value = false }
}
async function loadEmails() {
  if (!canViewEmails.value) {
    tab.value = 'audit'
    return
  }
  loading.value = true
  try {
    emails.value = await auditApi.emails({ page: filters.page, size: PAGE_SIZE })
  } finally { loading.value = false }
}
async function loadCurrent() {
  if (tab.value === 'audit') await loadLogs()
  else if (canViewEmails.value) await loadEmails()
  else {
    tab.value = 'audit'
  }
}
onMounted(loadCurrent)
watch(tab, (value) => {
  if (value === 'emails' && !canViewEmails.value) {
    tab.value = 'audit'
    return
  }
  filters.page = 1
  filters.keyword = ''
  loadCurrent()
})
watch(canViewEmails, (allowed) => {
  if (!allowed && tab.value === 'emails') tab.value = 'audit'
})
function search() { filters.page = 1; loadLogs() }
function changePage(page: number) { filters.page = page; loadCurrent() }
async function retryEmail(row: EmailOutboxItem) {
  if (!canViewEmails.value || retryingId.value === row.id) return
  retryingId.value = row.id
  try {
    const updated = await auditApi.retryEmail(row.id)
    if (updated.status === 'sent') message.success('邮件已重新发送')
    else message.error(`重试未成功：${updated.error || 'SMTP 发送失败'}`)
    await loadEmails()
  } catch {
    // HTTP interceptor displays the error; keep the rejection from surfacing as an unhandled event error.
  } finally {
    retryingId.value = null
  }
}

const logColumns: DataTableColumns<AuditLogItem> = [
  { title: '时间', key: 'created_at', width: 155, render: (row) => h('span', { class: 'muted' }, formatDateTime(row.created_at)) },
  { title: '操作者', key: 'username', width: 120, render: (row) => row.username || '系统/匿名' },
  { title: '动作', key: 'action', minWidth: 280, render: (row) => h('code', { class: 'action-code' }, row.action) },
  { title: '资源', key: 'resource_type', width: 140, render: (row) => h('span', { class: 'muted' }, `${row.resource_type || '—'}${row.resource_id ? ' #' + row.resource_id : ''}`) },
  { title: 'IP', key: 'ip', width: 130, render: (row) => h('span', { class: 'muted' }, row.ip || '—') },
  { title: '结果', key: 'detail', width: 110, render: (row) => h('span', { class: 'muted' }, row.detail || '—') },
]
const emailColumns: DataTableColumns<EmailOutboxItem> = [
  { title: '时间', key: 'created_at', width: 155, render: (row) => h('span', { class: 'muted' }, formatDateTime(row.created_at)) },
  { title: '收件人', key: 'to_email', width: 190 },
  { title: '主题', key: 'subject', minWidth: 240 },
  { title: '状态', key: 'status', width: 95, render: (row) => h(NTag, { size: 'small', bordered: false, type: row.status === 'sent' ? 'success' : row.status === 'failed' ? 'error' : 'warning' }, { default: () => (row.status === 'sent' ? '已发送' : row.status === 'failed' ? '失败' : 'Outbox') }) },
  { title: '内容摘要', key: 'body_preview', minWidth: 260, render: (row) => h('span', { class: 'muted preview-cell', title: row.error || row.body_preview }, row.error ? `发送失败：${row.error}` : row.body_preview || '—') },
  {
    title: '操作',
    key: 'actions',
    width: 96,
    fixed: 'right',
    render: (row) =>
      row.status === 'sent'
        ? h('span', { class: 'muted' }, '—')
        : h(
            NButton,
            { size: 'small', secondary: true, type: 'primary', loading: retryingId.value === row.id, onClick: () => retryEmail(row) },
            { default: () => '重试发送' },
          ),
  },
]
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>系统维护</h1>
        <p>查看后台操作审计与邮件发送记录。未配置 SMTP 时邮件进入 Outbox；配置 SMTP 后可在下方对失败或未发送的邮件重试发送。</p>
      </div>
    </div>
    <section class="admin-panel">
      <n-tabs v-model:value="tab" type="segment" style="max-width: 300px; margin-bottom: 18px">
        <n-tab name="audit">操作审计</n-tab>
        <n-tab v-if="canViewEmails" name="emails">邮件发件箱</n-tab>
      </n-tabs>
      <div v-if="tab === 'audit'" class="toolbar-row filters-row">
        <n-input v-model:value="filters.keyword" placeholder="搜索动作、用户名或详情" clearable style="width: 290px" @keyup.enter="search">
          <template #prefix><n-icon :component="SearchOutline" /></template>
        </n-input>
        <n-button type="primary" secondary @click="search">搜索</n-button>
      </div>
      <n-data-table v-if="tab === 'audit'" remote :loading="loading" :columns="logColumns" :data="logs.items" :pagination="logPagination" :row-key="(row: AuditLogItem) => row.id" :scroll-x="980" :bordered="false" :single-line="false" @update:page="changePage" />
      <n-data-table v-else remote :loading="loading" :columns="emailColumns" :data="emails.items" :pagination="emailPagination" :row-key="(row: EmailOutboxItem) => row.id" :scroll-x="1160" :bordered="false" :single-line="false" @update:page="changePage" />
    </section>
  </div>
</template>

<style scoped>
.filters-row { margin-bottom: 18px; }
:deep(.action-code) { padding: 2px 6px; border-radius: 6px; color: var(--accent-strong); background: var(--accent-soft); font-family: var(--font-mono); font-size: 11.5px; }
:deep(.preview-cell) { display: block; overflow: hidden; font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
</style>
