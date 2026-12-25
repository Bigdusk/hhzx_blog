<script setup lang="ts">
import { computed, h, onMounted, reactive, ref } from 'vue'
import { NButton, NTag, type DataTableColumns } from 'naive-ui'
import { AddOutline, RefreshOutline, SendOutline } from '@vicons/ionicons5'
import { syncApi } from '@/api'
import { dialog, message } from '@/utils/feedback'
import { formatDateTime } from '@/utils/format'
import type { PageData, SyncLogItem, SyncTargetPayload, SyncTargetView } from '@/types'

const PAGE_SIZE = 20
const loading = ref(false)
const testingId = ref<number | null>(null)
const retryingId = ref<number | null>(null)
const targets = ref<SyncTargetView[]>([])
const logs = ref<PageData<SyncLogItem>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const filters = reactive({ page: 1, status: '', articleId: '' })
const manualArticleId = ref<number | null>(null)
const manualLoading = ref(false)
const showEditor = ref(false)
const saving = ref(false)
const editingId = ref<number | null>(null)
const form = reactive({
  name: '',
  platform: 'wechat_mp' as 'wechat_mp' | 'webhook',
  enabled: true,
  app_id: '',
  app_secret: '',
  default_thumb_media_id: '',
  author: '',
  api_base: '',
  url: '',
  token: '',
  secret: '',
  timeout_secs: 10,
  clear_secrets: false,
})

const platformLabel: Record<string, string> = { wechat_mp: '微信公众号', webhook: '通用 Webhook' }
const statusMeta: Record<string, { label: string; type: 'default' | 'info' | 'success' | 'warning' | 'error' }> = {
  pending: { label: '排队中', type: 'info' },
  processing: { label: '同步中', type: 'info' },
  success: { label: '成功', type: 'success' },
  failed: { label: '失败', type: 'error' },
  skipped: { label: '已跳过', type: 'warning' },
}
const statusOptions = [
  { label: '全部状态', value: '' },
  { label: '排队中', value: 'pending' },
  { label: '同步中', value: 'processing' },
  { label: '成功', value: 'success' },
  { label: '失败', value: 'failed' },
  { label: '已跳过', value: 'skipped' },
]
const logPagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: logs.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

async function loadTargets() {
  targets.value = await syncApi.targets()
}
async function loadLogs() {
  loading.value = true
  try {
    logs.value = await syncApi.logs({
      page: filters.page,
      size: PAGE_SIZE,
      status: filters.status || undefined,
      article_id: filters.articleId.trim() ? Number(filters.articleId) : undefined,
    })
  } finally {
    loading.value = false
  }
}
async function loadAll() {
  await Promise.all([loadTargets(), loadLogs()])
}
onMounted(loadAll)

function resetForm() {
  Object.assign(form, {
    name: '', platform: 'wechat_mp', enabled: true, app_id: '', app_secret: '', default_thumb_media_id: '',
    author: '', api_base: '', url: '', token: '', secret: '', timeout_secs: 10, clear_secrets: false,
  })
}
function openCreate() {
  editingId.value = null
  resetForm()
  showEditor.value = true
}
function openEdit(target: SyncTargetView) {
  editingId.value = target.id
  resetForm()
  Object.assign(form, {
    name: target.name,
    platform: target.platform === 'webhook' ? 'webhook' : 'wechat_mp',
    enabled: target.enabled,
    app_id: target.app_id || '',
    default_thumb_media_id: target.default_thumb_media_id || '',
    author: target.author || '',
    api_base: target.api_base || '',
    url: target.url || '',
    timeout_secs: target.timeout_secs,
  })
  showEditor.value = true
}
async function saveTarget() {
  if (!form.name.trim()) { message.warning('请填写同步目标名称'); return }
  const payload: SyncTargetPayload = {
    name: form.name.trim(),
    platform: form.platform,
    enabled: form.enabled,
    timeout_secs: form.timeout_secs,
    clear_secrets: form.clear_secrets,
  }
  if (form.platform === 'wechat_mp') {
    Object.assign(payload, {
      app_id: form.app_id.trim(),
      app_secret: form.app_secret.trim(),
      default_thumb_media_id: form.default_thumb_media_id.trim(),
      author: form.author.trim(),
      api_base: form.api_base.trim(),
    })
  } else {
    Object.assign(payload, { url: form.url.trim(), token: form.token.trim(), secret: form.secret.trim() })
  }
  saving.value = true
  try {
    if (editingId.value) {
      await syncApi.updateTarget(editingId.value, payload)
      message.success('同步目标已更新')
    } else {
      await syncApi.createTarget(payload)
      message.success('同步目标已创建，之后发布的文章会自动同步')
    }
    showEditor.value = false
    await loadTargets()
  } catch {
    // HTTP interceptor displays the error.
  } finally {
    saving.value = false
  }
}
function deleteTarget(target: SyncTargetView) {
  dialog.warning({
    title: '删除同步目标',
    content: `确定删除「${target.name}」吗？历史同步日志会保留，之后不再向该目标同步。`,
    positiveText: '删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await syncApi.deleteTarget(target.id)
        message.success('同步目标已删除')
        await loadTargets()
      } catch {
        // HTTP interceptor displays the error.
      }
    },
  })
}
async function testTarget(target: SyncTargetView) {
  testingId.value = target.id
  try {
    const result = await syncApi.testTarget(target.id)
    message.success(result.detail || '连接测试成功')
  } catch {
    // HTTP interceptor displays the error.
  } finally {
    testingId.value = null
  }
}
async function retryLog(row: SyncLogItem) {
  retryingId.value = row.id
  try {
    await syncApi.retryLog(row.id)
    message.success('已创建新的同步任务')
    await loadLogs()
  } catch {
    // HTTP interceptor displays the error.
  } finally {
    retryingId.value = null
  }
}
async function syncArticle() {
  if (!manualArticleId.value) { message.warning('请输入已发布文章 ID'); return }
  manualLoading.value = true
  try {
    const result = await syncApi.syncArticle(manualArticleId.value)
    message.success(result.queued ? `已为 ${result.queued} 个同步目标创建任务` : '没有启用的同步目标')
    await loadLogs()
  } catch {
    // HTTP interceptor displays the error.
  } finally {
    manualLoading.value = false
  }
}
function searchLogs() {
  filters.page = 1
  loadLogs()
}
function changeLogPage(page: number) {
  filters.page = page
  loadLogs()
}

const logColumns: DataTableColumns<SyncLogItem> = [
  { title: '时间', key: 'created_at', width: 158, render: (row) => h('span', { class: 'muted' }, formatDateTime(row.updated_at || row.created_at)) },
  { title: '文章 ID', key: 'article_id', width: 86 },
  {
    title: '同步目标',
    key: 'target_name',
    minWidth: 160,
    render: (row) => h('div', { class: 'target-cell' }, [
      h('strong', row.target_name),
      h('small', platformLabel[row.platform] || row.platform),
    ]),
  },
  {
    title: '状态',
    key: 'status',
    width: 98,
    render: (row) => {
      const meta = statusMeta[row.status] || statusMeta.pending
      return h(NTag, { size: 'small', bordered: false, type: meta.type }, { default: () => meta.label })
    },
  },
  { title: '尝试', key: 'attempts', width: 64 },
  {
    title: '远端 / 响应',
    key: 'detail',
    minWidth: 320,
    render: (row) => h('div', { class: 'detail-cell' }, [
      row.remote_id ? h('code', `remote: ${row.remote_id}`) : null,
      h('span', { class: row.status === 'failed' ? 'error-text' : 'muted', title: row.detail || '' }, row.detail || '—'),
    ]),
  },
  {
    title: '操作',
    key: 'actions',
    width: 90,
    fixed: 'right',
    render: (row) => row.status === 'success' || row.status === 'pending' || row.status === 'processing'
      ? h('span', { class: 'muted' }, '—')
      : h(NButton, { size: 'small', secondary: true, type: 'primary', loading: retryingId.value === row.id, onClick: () => retryLog(row) }, { default: () => '重试' }),
  },
]
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>内容同步</h1>
        <p>文章发布或更新后，通过持久化任务队列自动同步到已启用的目标。失败任务按退避策略重试，可在下方查看日志或手动重试。</p>
      </div>
      <div class="head-actions">
        <n-button secondary :loading="loading" @click="loadAll">
          <template #icon><n-icon :component="RefreshOutline" /></template>
          刷新
        </n-button>
        <n-button type="primary" @click="openCreate">
          <template #icon><n-icon :component="AddOutline" /></template>
          添加同步目标
        </n-button>
      </div>
    </div>

    <section class="admin-panel targets-panel">
      <div class="section-head">
        <div>
          <p class="eyebrow">PUBLISH TARGETS</p>
          <h2>同步目标</h2>
        </div>
        <span class="muted">已启用 {{ targets.filter((item) => item.enabled).length }} / {{ targets.length }} 个</span>
      </div>
      <div v-if="targets.length" class="target-grid">
        <article v-for="target in targets" :key="target.id" class="target-card" :class="{ disabled: !target.enabled }">
          <div class="target-head">
            <div>
              <span class="platform-badge">{{ platformLabel[target.platform] || target.platform }}</span>
              <h3>{{ target.name }}</h3>
            </div>
            <n-tag size="small" :bordered="false" :type="target.enabled ? 'success' : 'default'">{{ target.enabled ? '已启用' : '已停用' }}</n-tag>
          </div>
          <template v-if="target.platform === 'wechat_mp'">
            <p class="target-meta">AppID：<code>{{ target.app_id || '—' }}</code></p>
            <p class="target-meta">AppSecret：{{ target.app_secret_configured ? '已配置（不回显）' : '未配置' }} · 默认封面素材：{{ target.default_thumb_media_id ? '已配置' : '跟随文章封面' }}</p>
            <p class="target-note">同步到微信公众号草稿箱，不自动群发。正文中的站内图片会改写为公网绝对地址；文章封面会上传为永久图片素材，缺少封面时可使用默认 thumb_media_id。</p>
          </template>
          <template v-else>
            <p class="target-meta endpoint">{{ target.url || '未配置地址' }}</p>
            <p class="target-meta">Bearer Token：{{ target.token_configured ? '已配置' : '未配置' }} · HMAC 签名：{{ target.secret_configured ? '已配置' : '未配置' }} · 超时 {{ target.timeout_secs }} 秒</p>
            <p class="target-note">发送 article.published JSON；签名头 x-hhzx-signature: sha256=HMAC_SHA256(body)，可用于自建系统或自动化网关。</p>
          </template>
          <div class="target-actions">
            <n-button size="small" secondary type="primary" :loading="testingId === target.id" @click="testTarget(target)">测试连接</n-button>
            <n-button size="small" secondary @click="openEdit(target)">编辑</n-button>
            <n-button size="small" quaternary type="error" @click="deleteTarget(target)">删除</n-button>
          </div>
        </article>
      </div>
      <div v-else class="empty-box">
        <p>还没有同步目标。可以添加微信公众号或通用 Webhook；目标启用后，新发布和已发布文章更新会自动入队，不会阻塞发布响应。</p>
      </div>
    </section>

    <section class="admin-panel logs-panel">
      <div class="section-head">
        <div>
          <p class="eyebrow">SYNC HISTORY</p>
          <h2>同步记录</h2>
        </div>
        <div class="manual-sync">
          <n-input-number v-model:value="manualArticleId" :min="1" placeholder="已发布文章 ID" style="width: 160px" />
          <n-button secondary type="primary" :loading="manualLoading" @click="syncArticle">
            <template #icon><n-icon :component="SendOutline" /></template>
            手动同步该文章
          </n-button>
        </div>
      </div>
      <div class="filters-row">
        <n-select v-model:value="filters.status" :options="statusOptions" style="width: 150px" @update:value="searchLogs" />
        <n-input v-model:value="filters.articleId" placeholder="按文章 ID 筛选" clearable style="width: 180px" @keyup.enter="searchLogs" />
        <n-button secondary @click="searchLogs">筛选</n-button>
        <span class="log-total">共 {{ logs.total }} 条同步记录</span>
      </div>
      <n-data-table
        remote
        :loading="loading"
        :columns="logColumns"
        :data="logs.items"
        :pagination="logPagination"
        :row-key="(row: SyncLogItem) => row.id"
        :scroll-x="1120"
        :bordered="false"
        :single-line="false"
        @update:page="changeLogPage"
      />
    </section>

    <n-modal v-model:show="showEditor" preset="card" :title="editingId ? '编辑同步目标' : '添加同步目标'" style="width: min(680px, 94vw)">
      <div class="sync-form">
        <div class="form-row two">
          <label>目标名称<input v-model="form.name" maxlength="100" placeholder="例如：HHZX 微信公众号" /></label>
          <label>平台
            <select v-model="form.platform">
              <option value="wechat_mp">微信公众号</option>
              <option value="webhook">通用 Webhook</option>
            </select>
          </label>
        </div>
        <div class="form-row switch-row">
          <label><input v-model="form.enabled" type="checkbox" /> 启用自动同步（文章发布或更新后自动入队）</label>
        </div>
        <template v-if="form.platform === 'wechat_mp'">
          <div class="form-row two">
            <label>AppID<input v-model="form.app_id" placeholder="公众号后台 → 基本配置 → 开发者 ID" /></label>
            <label>AppSecret<input v-model="form.app_secret" type="password" autocomplete="new-password" :placeholder="editingId ? '已配置，留空保持不变' : '公众号开发者密码'" /></label>
          </div>
          <div class="form-row two">
            <label>默认封面素材 thumb_media_id<input v-model="form.default_thumb_media_id" placeholder="文章无封面时可使用" /></label>
            <label>作者名<input v-model="form.author" placeholder="留空使用博客文章作者昵称" /></label>
          </div>
          <div class="form-row two">
            <label>API 基础地址<input v-model="form.api_base" placeholder="https://api.weixin.qq.com（留空使用默认）" /></label>
            <label>超时（秒）<input v-model.number="form.timeout_secs" type="number" min="2" max="30" /></label>
          </div>
          <p class="form-tip">需要公众号具备草稿箱接口权限，并把当前服务器公网出口 IP 加入公众号 IP 白名单。同步仅创建/更新草稿，不会自动群发；请在公众号后台检查排版后手动发表。</p>
        </template>
        <template v-else>
          <label class="block-label">Webhook 接收地址<input v-model="form.url" placeholder="https://your-service.example/hooks/article" /></label>
          <div class="form-row two">
            <label>Bearer Token<input v-model="form.token" type="password" autocomplete="new-password" :placeholder="editingId ? '已配置，留空保持不变' : '可选'" /></label>
            <label>HMAC Secret<input v-model="form.secret" type="password" autocomplete="new-password" :placeholder="editingId ? '已配置，留空保持不变' : '可选，用于请求签名'" /></label>
          </div>
          <label class="block-label narrow">超时（秒）<input v-model.number="form.timeout_secs" type="number" min="2" max="30" /></label>
          <p class="form-tip">接收端需返回 2xx；可返回 {"id":"远端ID","url":"远端文章地址"} 写入日志。适合对接自建站点、n8n、自动化平台或支持 Webhook 的内容系统。</p>
        </template>
        <label v-if="editingId" class="clear-row"><input v-model="form.clear_secrets" type="checkbox" /> 清除已保存的全部密钥（AppSecret / Token / HMAC Secret）</label>
      </div>
      <template #footer>
        <div class="modal-actions">
          <n-button @click="showEditor = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="saveTarget">保存目标</n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
.head-actions { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
.section-head { display: flex; justify-content: space-between; align-items: flex-end; gap: 16px; margin-bottom: 16px; flex-wrap: wrap; }
.section-head h2 { margin: 3px 0 0; font-family: var(--font-serif); font-size: 21px; }
.targets-panel { margin-bottom: 20px; }
.target-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 16px; }
.target-card { border: 1px solid var(--line); border-radius: 16px; padding: 18px; background: var(--surface-soft); display: flex; flex-direction: column; gap: 8px; }
.target-card.disabled { opacity: .68; }
.target-head { display: flex; justify-content: space-between; gap: 12px; align-items: flex-start; }
.target-head h3 { margin: 5px 0 0; font-size: 17px; }
.platform-badge { display: inline-block; padding: 2px 8px; border-radius: 999px; font-size: 11px; font-weight: 700; color: var(--accent-strong); background: var(--accent-soft); }
.target-meta { margin: 0; color: var(--text-soft); font-size: 12.5px; line-height: 1.7; overflow-wrap: anywhere; }
.target-meta.endpoint { font-family: var(--font-mono); }
.target-note { margin: 4px 0 0; color: var(--muted); font-size: 12px; line-height: 1.7; }
.target-actions { display: flex; gap: 6px; margin-top: auto; padding-top: 8px; }
.empty-box { padding: 28px 16px; color: var(--muted); font-size: 13px; line-height: 1.9; text-align: center; }
.logs-panel { padding-bottom: 10px; }
.manual-sync { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.filters-row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin-bottom: 16px; }
.log-total { margin-left: auto; color: var(--muted); font-size: 12.5px; }
:deep(.target-cell) { display: flex; flex-direction: column; gap: 2px; }
:deep(.target-cell small) { color: var(--muted); font-size: 11px; }
:deep(.detail-cell) { display: flex; flex-direction: column; gap: 3px; max-width: 420px; font-size: 12px; line-height: 1.6; }
:deep(.detail-cell code) { width: fit-content; font-size: 11px; color: var(--accent-strong); }
:deep(.detail-cell .error-text) { color: var(--error); overflow-wrap: anywhere; }
.sync-form { display: flex; flex-direction: column; gap: 14px; }
.form-row { display: grid; gap: 14px; }
.form-row.two { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.sync-form label { display: flex; flex-direction: column; gap: 6px; color: var(--text-soft); font-size: 12.5px; font-weight: 600; }
.sync-form label.block-label { display: flex; }
.sync-form label.narrow { max-width: 200px; }
.sync-form input:not([type="checkbox"]), .sync-form select { width: 100%; padding: 9px 11px; border: 1px solid var(--line); border-radius: 9px; background: var(--bg-elevated, #fffdf8); color: var(--text); font: inherit; font-weight: 400; box-sizing: border-box; }
.sync-form input[type="checkbox"] { margin-right: 6px; vertical-align: middle; }
.sync-form .switch-row label, .sync-form .clear-row { flex-direction: row; align-items: center; font-weight: 500; }
.form-tip { margin: 0; padding: 10px 12px; border-radius: 10px; color: var(--muted); background: var(--accent-soft); font-size: 12px; line-height: 1.8; }
.modal-actions { display: flex; justify-content: flex-end; gap: 8px; }
@media (max-width: 640px) { .form-row.two { grid-template-columns: 1fr; } .log-total { width: 100%; margin-left: 0; } }
</style>
