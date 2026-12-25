<script setup lang="ts">
import { computed, h, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { NButton, NTag, type DataTableColumns } from 'naive-ui'
import {
  CheckmarkCircleOutline,
  CloudDoneOutline,
  GlobeOutline,
  RefreshOutline,
  RocketOutline,
  SaveOutline,
  SearchOutline,
} from '@vicons/ionicons5'
import { seoPushApi } from '@/api'
import type { ArticleIndexStatus, IndexEngineStatus, PageData, SeoPushConfigView, SeoPushLogItem } from '@/types'
import { formatDateTime } from '@/utils/format'
import { message } from '@/utils/feedback'

const PAGE_SIZE = 20
const INDEX_PAGE_SIZE = 10
const router = useRouter()
const loading = ref(false)
const pushingId = ref<number | null>(null)
const config = ref<SeoPushConfigView | null>(null)
const saving = ref(false)
const tokenConfigured = ref(false)
const logs = ref<PageData<SeoPushLogItem>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const filters = reactive({ channel: '', status: '', page: 1 })
const indexLoading = ref(false)
const checkingId = ref<number | null>(null)
const batchChecking = ref(false)
const indexRows = ref<PageData<ArticleIndexStatus>>({ items: [], total: 0, page: 1, size: INDEX_PAGE_SIZE })
const indexFilters = reactive({ keyword: '', page: 1 })
const form = reactive({
  auto_submit: true,
  indexnow_enabled: true,
  indexnow_key: '',
  indexnow_endpoint: 'https://api.indexnow.org/indexnow',
  indexnow_key_location: '',
  baidu_token: '',
  clear_baidu_token: false,
  baidu_site: '',
  baidu_endpoint: 'http://data.zz.baidu.com/urls',
  bing_api_key: '',
  clear_bing_api_key: false,
  bing_site_url: '',
  google_service_account_json: '',
  clear_google_service_account: false,
  google_site_url: '',
  timeout_secs: 8,
})

const channelOptions = [
  { label: '全部通道', value: '' },
  { label: 'IndexNow', value: 'indexnow' },
  { label: '百度', value: 'baidu' },
]
const statusOptions = [
  { label: '全部状态', value: '' },
  { label: '成功', value: 'success' },
  { label: '失败', value: 'failed' },
]

const channelLabel: Record<string, string> = { indexnow: 'IndexNow', baidu: '百度' }
const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: logs.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))
const indexPagination = computed(() => ({
  page: indexFilters.page,
  pageSize: INDEX_PAGE_SIZE,
  itemCount: indexRows.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

function fillForm(current: SeoPushConfigView) {
  form.auto_submit = current.auto_submit
  form.indexnow_enabled = current.indexnow_enabled
  form.indexnow_key = current.indexnow_key
  form.indexnow_endpoint = current.indexnow_endpoint
  form.indexnow_key_location = current.indexnow_key_location
  form.baidu_token = ''
  form.clear_baidu_token = false
  form.baidu_site = current.baidu_site
  form.baidu_endpoint = current.baidu_endpoint
  form.bing_api_key = ''
  form.clear_bing_api_key = false
  form.bing_site_url = current.bing_site_url
  form.google_service_account_json = ''
  form.clear_google_service_account = false
  form.google_site_url = current.google_site_url
  form.timeout_secs = current.timeout_secs
  tokenConfigured.value = current.baidu_configured
}

function generateIndexNowKey() {
  const bytes = new Uint8Array(16)
  crypto.getRandomValues(bytes)
  form.indexnow_key = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')
  message.success('已生成新的随机 IndexNow 密钥，保存后立即生效')
}

function setTimeoutValue(value: number | null) {
  form.timeout_secs = value ?? 8
}

async function saveConfig() {
  if (!Number.isFinite(form.timeout_secs) || form.timeout_secs < 2 || form.timeout_secs > 30) {
    message.warning('推送超时必须在 2 到 30 秒之间')
    return
  }
  saving.value = true
  try {
    const updated = await seoPushApi.update({
      auto_submit: form.auto_submit,
      indexnow_enabled: form.indexnow_enabled,
      indexnow_key: form.indexnow_key.trim(),
      indexnow_endpoint: form.indexnow_endpoint.trim(),
      indexnow_key_location: form.indexnow_key_location.trim(),
      baidu_token: form.clear_baidu_token ? undefined : form.baidu_token.trim() || undefined,
      clear_baidu_token: form.clear_baidu_token,
      baidu_site: form.baidu_site.trim(),
      baidu_endpoint: form.baidu_endpoint.trim(),
      bing_api_key: form.clear_bing_api_key ? undefined : form.bing_api_key.trim() || undefined,
      clear_bing_api_key: form.clear_bing_api_key,
      bing_site_url: form.bing_site_url.trim(),
      google_service_account_json: form.clear_google_service_account ? undefined : form.google_service_account_json.trim() || undefined,
      clear_google_service_account: form.clear_google_service_account,
      google_site_url: form.google_site_url.trim(),
      timeout_secs: Math.round(form.timeout_secs),
    })
    config.value = updated
    fillForm(updated)
    message.success('SEO 推送配置已保存并立即生效，无需重启服务')
  } finally {
    saving.value = false
  }
}

async function loadConfig() {
  const current = await seoPushApi.config()
  config.value = current
  fillForm(current)
}

async function loadLogs() {
  loading.value = true
  try {
    logs.value = await seoPushApi.logs({
      page: filters.page,
      size: PAGE_SIZE,
      channel: filters.channel || undefined,
      status: filters.status || undefined,
    })
  } finally {
    loading.value = false
  }
}

async function loadIndexStatus() {
  indexLoading.value = true
  try {
    indexRows.value = await seoPushApi.indexStatus({
      page: indexFilters.page,
      size: INDEX_PAGE_SIZE,
      keyword: indexFilters.keyword.trim() || undefined,
    })
  } finally {
    indexLoading.value = false
  }
}

async function loadAll() {
  await Promise.all([loadConfig(), loadLogs(), loadIndexStatus()])
}

onMounted(loadAll)

function search() {
  filters.page = 1
  loadLogs()
}

function changePage(page: number) {
  filters.page = page
  loadLogs()
}

function searchIndex() {
  indexFilters.page = 1
  loadIndexStatus()
}

function changeIndexPage(page: number) {
  indexFilters.page = page
  loadIndexStatus()
}

async function checkIndex(row: ArticleIndexStatus) {
  checkingId.value = row.id
  try {
    const updated = await seoPushApi.checkIndex(row.id)
    const position = indexRows.value.items.findIndex((item) => item.id === row.id)
    if (position >= 0) indexRows.value.items[position] = updated
    message.success('收录状态检测完成')
  } finally {
    checkingId.value = null
  }
}

async function checkBatch() {
  batchChecking.value = true
  try {
    const result = await seoPushApi.checkIndexBatch({ limit: 20, stale_hours: 0 })
    if (result.checked === 0) message.info('没有可复检的文章：请先配置 Google 或 Bing 查询凭证')
    else message.success(`已完成 ${result.checked} 篇文章的收录复检`)
    await loadIndexStatus()
  } catch {
    // HTTP interceptor displays the error.
  } finally {
    batchChecking.value = false
  }
}

const indexStatusMeta: Record<string, { label: string; type: 'default' | 'success' | 'warning' | 'error' | 'info' }> = {
  indexed: { label: '已收录', type: 'success' },
  not_indexed: { label: '未收录', type: 'warning' },
  unknown: { label: '待确认', type: 'info' },
  error: { label: '检测异常', type: 'error' },
  unconfigured: { label: '未配置查询', type: 'default' },
  unsupported: { label: '需人工核实', type: 'info' },
  unchecked: { label: '未检测', type: 'default' },
}

function engineCell(engine: IndexEngineStatus) {
  const meta = indexStatusMeta[engine.status] || indexStatusMeta.unknown
  return h('div', { class: 'engine-status-cell' }, [
    h(NTag, { size: 'small', bordered: false, type: meta.type }, { default: () => meta.label }),
    engine.detail ? h('small', { title: engine.detail }, engine.detail) : null,
  ])
}

async function repush(row: SeoPushLogItem) {
  pushingId.value = row.article_id
  try {
    const result = await seoPushApi.push(row.article_id)
    message.success(`已提交到 ${result.channels.map((channel) => channelLabel[channel] || channel).join('、')}，稍后自动刷新结果`)
    window.setTimeout(() => {
      filters.page = 1
      loadLogs()
    }, 1400)
  } finally {
    pushingId.value = null
  }
}

const columns: DataTableColumns<SeoPushLogItem> = [
  {
    title: '时间',
    key: 'created_at',
    width: 155,
    render: (row) => h('span', { class: 'muted' }, formatDateTime(row.created_at)),
  },
  {
    title: '文章',
    key: 'article_title',
    minWidth: 220,
    render: (row) =>
      h('button', { type: 'button', class: 'article-link', title: '打开文章编辑器', onClick: () => router.push(`/admin/articles/${row.article_id}/edit`) }, row.article_title),
  },
  {
    title: '通道',
    key: 'channel',
    width: 105,
    render: (row) => h(NTag, { size: 'small', bordered: false, type: row.channel === 'baidu' ? 'info' : 'warning' }, { default: () => channelLabel[row.channel] || row.channel }),
  },
  {
    title: '状态',
    key: 'status',
    width: 115,
    render: (row) =>
      h(
        NTag,
        { size: 'small', bordered: false, type: row.status === 'success' ? 'success' : 'error' },
        { default: () => `${row.status === 'success' ? '成功' : '失败'}${row.http_status ? ` · ${row.http_status}` : ''}` },
      ),
  },
  {
    title: '提交地址',
    key: 'url',
    minWidth: 220,
    render: (row) => h('a', { href: row.url, target: '_blank', rel: 'noopener noreferrer', class: 'push-url' }, row.url),
  },
  {
    title: '引擎响应',
    key: 'message',
    minWidth: 220,
    render: (row) => h('span', { class: 'muted response-cell', title: row.message || '' }, row.message || '—'),
  },
  {
    title: '操作',
    key: 'actions',
    width: 108,
    fixed: 'right',
    render: (row) =>
      h(
        NButton,
        { size: 'small', secondary: true, type: 'primary', loading: pushingId.value === row.article_id, onClick: () => repush(row) },
        { default: () => '重新推送' },
      ),
  },
]

const indexColumns: DataTableColumns<ArticleIndexStatus> = [
  {
    title: '文章',
    key: 'title',
    minWidth: 250,
    render: (row) =>
      h('div', { class: 'index-article-cell' }, [
        h('a', { href: row.url, target: '_blank', rel: 'noopener noreferrer', class: 'index-article-link' }, row.title),
        h('small', row.url),
      ]),
  },
  {
    title: 'Google',
    key: 'google',
    minWidth: 230,
    render: (row) => engineCell(row.google),
  },
  {
    title: 'Bing',
    key: 'bing',
    minWidth: 230,
    render: (row) => engineCell(row.bing),
  },
  {
    title: '百度',
    key: 'baidu',
    minWidth: 220,
    render: (row) => engineCell(row.baidu),
  },
  {
    title: '最近检测',
    key: 'last_checked_at',
    width: 155,
    render: (row) => h('span', { class: 'muted' }, row.last_checked_at ? formatDateTime(row.last_checked_at) : '—'),
  },
  {
    title: '操作',
    key: 'actions',
    width: 112,
    fixed: 'right',
    render: (row) =>
      h(
        NButton,
        { size: 'small', secondary: true, type: 'primary', loading: checkingId.value === row.id, onClick: () => checkIndex(row) },
        { default: () => '检测收录' },
      ),
  },
]
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>SEO 收录推送</h1>
        <p>文章发布后自动推送搜索引擎，并可在本页查询文章的收录状态；通道配置保存到数据库并立即生效，无需重启服务。</p>
      </div>
      <n-button secondary :loading="loading" @click="loadAll">
        <template #icon><n-icon :component="RefreshOutline" /></template>
        刷新记录
      </n-button>
    </div>

    <div v-if="config" class="push-overview">
      <section class="admin-panel channel-card">
        <div class="channel-head">
          <span class="channel-icon amber"><n-icon :component="RocketOutline" /></span>
          <n-tag size="small" :bordered="false" :type="config.auto_submit ? 'success' : 'warning'">{{ config.auto_submit ? '自动推送已开启' : '自动推送已关闭' }}</n-tag>
        </div>
        <h2>发布触发</h2>
        <p>首次发布、定时到期、历史版本恢复为已发布，以及已发布文章的内容更新，都会异步推送到下方已启用的通道。</p>
        <div class="channel-meta">超时保护 {{ config.timeout_secs }}s · 当前通道：{{ config.active_channels.length ? config.active_channels.join(' / ') : '无' }}</div>
      </section>

      <section class="admin-panel channel-card">
        <div class="channel-head">
          <span class="channel-icon green"><n-icon :component="CloudDoneOutline" /></span>
          <n-tag size="small" :bordered="false" :type="config.indexnow_enabled ? 'success' : 'warning'">{{ config.indexnow_enabled ? '已启用' : '已关闭' }}</n-tag>
        </div>
        <h2>IndexNow</h2>
        <p>一次提交覆盖 Bing、Yandex、Seznam、Naver 等参与引擎；验证文件由站点根路径 <code>/indexnow-key.txt</code> 提供。</p>
        <div class="channel-meta endpoint">{{ config.indexnow_endpoint }}</div>
      </section>

      <section class="admin-panel channel-card">
        <div class="channel-head">
          <span class="channel-icon blue"><n-icon :component="CheckmarkCircleOutline" /></span>
          <n-tag size="small" :bordered="false" :type="config.baidu_configured ? 'success' : 'warning'">{{ config.baidu_configured ? '已配置' : '未配置 Token' }}</n-tag>
        </div>
        <h2>百度普通收录</h2>
        <p>在百度搜索资源平台「普通收录 → API 推送」获取 token，在下方通道配置中填写并保存即可启用主动推送。</p>
        <div class="channel-meta endpoint">{{ config.baidu_site || '站点地址未配置' }}</div>
      </section>

      <section class="admin-panel channel-card">
        <div class="channel-head">
          <span class="channel-icon purple"><n-icon :component="GlobeOutline" /></span>
          <n-tag size="small" :bordered="false" type="info">自动发现</n-tag>
        </div>
        <h2>Google</h2>
        <p>{{ config.google.note }}</p>
        <div class="channel-meta">已通过 sitemap.xml / RSS / 内链 / 规范链接持续提供发现入口</div>
      </section>
    </div>

    <section v-if="config" class="admin-panel config-guide">
      <div class="config-guide-head">
        <div>
          <p class="eyebrow">RUNTIME CONFIGURATION</p>
          <h2>通道配置</h2>
          <p>在页面中直接修改并保存，配置写入数据库并立即生效，无需重启 API 服务，也无需再编辑环境变量。</p>
        </div>
        <n-button type="primary" :loading="saving" @click="saveConfig">
          <template #icon><n-icon :component="SaveOutline" /></template>
          保存配置
        </n-button>
      </div>
      <div class="config-form-grid">
        <div class="config-group">
          <div class="config-group-title">发布与超时</div>
          <div class="switch-line">
            <div>
              <strong>发布文章时自动推送</strong>
              <small>首次发布、草稿转发布、定时到期、版本恢复都会触发；关闭后仍可手动重推</small>
            </div>
            <n-switch v-model:value="form.auto_submit" />
          </div>
          <div class="form-field">
            <label>单次推送超时（秒）</label>
            <div class="inline-field">
              <n-input-number :value="form.timeout_secs" :min="2" :max="30" :precision="0" style="width: 140px" @update:value="setTimeoutValue" />
              <small>范围 2–30 秒</small>
            </div>
          </div>
          <p class="form-note">保存后下一条发布任务立即读取新配置；<code>PUBLIC_URL</code> 仍由服务端环境变量管理（当前：<code>{{ config.public_url }}</code>）。</p>
        </div>

        <div class="config-group">
          <div class="config-group-title">
            <span>IndexNow</span>
            <n-switch v-model:value="form.indexnow_enabled" size="small" />
          </div>
          <div class="form-field">
            <label>IndexNow 密钥 <small>8–128 位字母、数字或短横线；留空恢复自动派生</small></label>
            <div class="inline-field">
              <n-input v-model:value="form.indexnow_key" placeholder="留空自动派生" maxlength="128" />
              <n-button secondary @click="generateIndexNowKey">随机生成</n-button>
            </div>
          </div>
          <div class="form-field">
            <label>提交地址</label>
            <n-input v-model:value="form.indexnow_endpoint" placeholder="https://api.indexnow.org/indexnow" />
          </div>
          <div class="form-field">
            <label>验证文件地址 keyLocation <small>必须位于当前站点域名下；留空恢复默认 /indexnow-key.txt</small></label>
            <n-input v-model:value="form.indexnow_key_location" :placeholder="`${config.public_url}/indexnow-key.txt`" />
          </div>
          <p class="form-note">覆盖 Bing、Yandex、Seznam、Naver 等参与引擎；保存后公网验证文件 <code>/indexnow-key.txt</code> 同步返回新密钥。</p>
        </div>

        <div class="config-group">
          <div class="config-group-title">
            <span>百度普通收录</span>
            <n-tag size="small" :bordered="false" :type="config.baidu_configured ? 'success' : 'warning'">{{ config.baidu_configured ? 'Token 已配置' : '未配置 Token' }}</n-tag>
          </div>
          <div class="form-field">
            <label>API 推送 Token <small>来自百度搜索资源平台「普通收录 → API 推送」，保存后不回显</small></label>
            <n-input
              v-model:value="form.baidu_token"
              type="password"
              show-password-on="click"
              :disabled="form.clear_baidu_token"
              :placeholder="config.baidu_configured ? '已配置，留空保持不变' : '粘贴百度推送 token 后保存即可启用'"
              maxlength="255"
            />
          </div>
          <n-checkbox v-if="config.baidu_configured" v-model:checked="form.clear_baidu_token">清除已保存的百度 Token（停用百度推送）</n-checkbox>
          <div class="form-field">
            <label>百度站点地址 <small>需以 http:// 或 https:// 开头，默认当前站点地址</small></label>
            <n-input v-model:value="form.baidu_site" :placeholder="config.public_url" />
          </div>
          <div class="form-field">
            <label>推送接口地址 <small>留空恢复默认，也支持填写自定义代理地址</small></label>
            <n-input v-model:value="form.baidu_endpoint" placeholder="http://data.zz.baidu.com/urls" />
          </div>
          <p class="form-note">未填写 Token 时自动跳过百度通道；Token 仅保存于数据库，接口不会返回明文。</p>
        </div>

        <div class="config-group">
          <div class="config-group-title">
            <span>Bing 收录查询</span>
            <n-tag size="small" :bordered="false" :type="config.bing_configured ? 'success' : 'warning'">{{ config.bing_configured ? 'API Key 已配置' : '未配置 API Key' }}</n-tag>
          </div>
          <div class="form-field">
            <label>Bing Webmaster API Key <small>在 Bing Webmaster Tools → Settings → API access 获取，仅保存数据库且不回显</small></label>
            <n-input
              v-model:value="form.bing_api_key"
              type="password"
              show-password-on="click"
              :disabled="form.clear_bing_api_key"
              :placeholder="config.bing_configured ? '已配置，留空保持不变' : '粘贴 Bing Webmaster API Key 后保存即可启用查询'"
              maxlength="255"
            />
          </div>
          <n-checkbox v-if="config.bing_configured" v-model:checked="form.clear_bing_api_key">清除已保存的 Bing API Key（停用 Bing 查询）</n-checkbox>
          <div class="form-field">
            <label>Bing 验证站点地址 <small>需与 Bing Webmaster Tools 中已验证的站点一致</small></label>
            <n-input v-model:value="form.bing_site_url" :placeholder="config.public_url" />
          </div>
          <p class="form-note">查询调用 Bing Webmaster Tools 官方 GetUrlInfo 接口；未配置 Key 时文章收录状态显示「未配置查询」，不影响 IndexNow 推送。</p>
        </div>

        <div class="config-group wide">
          <div class="config-group-title">
            <span>Google 收录查询</span>
            <n-tag size="small" :bordered="false" :type="config.google_configured ? 'success' : 'warning'">{{ config.google_configured ? '服务账号已配置' : '未配置服务账号' }}</n-tag>
          </div>
          <div class="google-config-grid">
            <div class="form-field">
              <label>Search Console 资源 <small>必须与已验证资源完全一致，例如 sc-domain:example.com 或 https://example.com/</small></label>
              <n-input v-model:value="form.google_site_url" :placeholder="config.google_site_url" />
            </div>
            <div class="form-field">
              <label>服务账号 JSON <small>在 Google Cloud 创建服务账号并生成 JSON 密钥，再把该服务账号邮箱以「受限用户」添加到 Search Console 属性</small></label>
              <n-input
                v-model:value="form.google_service_account_json"
                type="textarea"
                :autosize="{ minRows: 3, maxRows: 6 }"
                :disabled="form.clear_google_service_account"
                :placeholder="config.google_configured ? '已配置，留空保持不变（出于安全不回显）' : '粘贴服务账号 JSON（含 type、client_email、private_key）'"
              />
            </div>
            <n-checkbox v-if="config.google_configured" class="google-clear" v-model:checked="form.clear_google_service_account">清除已保存的 Google 服务账号（停用 Google 查询）</n-checkbox>
          </div>
          <p class="form-note">收录检测使用 Search Console URL Inspection API 只读权限，不走 Indexing API（Google 不允许普通文章提交）；服务账号 JSON 只保存到数据库、不会回显。</p>
        </div>
      </div>
      <div class="config-footer-note">
        <strong>说明：</strong>上述推送与收录查询配置保存到数据库后立即生效，环境变量仅在首次初始化时作为默认值导入。固定站点域名 <code>PUBLIC_URL</code>、数据库与 <code>JWT_SECRET</code> 仍由 <code>api/.env</code> 管理。
      </div>
    </section>

    <section class="admin-panel index-panel">
      <div class="index-head">
        <div>
          <p class="eyebrow">INDEX STATUS</p>
          <h2>文章收录状态</h2>
          <p>点击「检测收录」实时查询：Google 通过 Search Console URL Inspection API，Bing 通过 Webmaster Tools GetUrlInfo API；百度未提供公开收录状态查询 API，会显示最近推送结果并提示人工核实。</p>
        </div>
        <div class="index-tools">
          <n-input v-model:value="indexFilters.keyword" placeholder="搜索文章标题或 slug" clearable style="width: 220px" @keyup.enter="searchIndex">
            <template #prefix><n-icon :component="SearchOutline" /></template>
          </n-input>
          <n-button secondary @click="searchIndex">搜索</n-button>
          <n-button secondary type="primary" :loading="batchChecking" @click="checkBatch">批量复检</n-button>
        </div>
      </div>
      <n-data-table
        remote
        :loading="indexLoading"
        :columns="indexColumns"
        :data="indexRows.items"
        :pagination="indexPagination"
        :row-key="(row: ArticleIndexStatus) => row.id"
        :scroll-x="1220"
        :bordered="false"
        :single-line="false"
        @update:page="changeIndexPage"
      />
      <div v-if="!indexLoading && !indexRows.items.length" class="push-empty">
        还没有已发布文章。发布文章后即可在这里检测各搜索引擎的收录状态。
      </div>
    </section>

    <section class="admin-panel logs-panel">
      <div class="logs-head">
        <p class="eyebrow">PUSH HISTORY</p>
        <h2>推送记录</h2>
      </div>
      <div class="toolbar-row filters-row">
        <n-select v-model:value="filters.channel" :options="channelOptions" style="width: 140px" @update:value="search" />
        <n-select v-model:value="filters.status" :options="statusOptions" style="width: 130px" @update:value="search" />
        <n-button type="primary" secondary @click="search">筛选</n-button>
        <span class="log-total">共 {{ logs.total }} 条推送记录</span>
      </div>
      <n-data-table
        remote
        :loading="loading"
        :columns="columns"
        :data="logs.items"
        :pagination="pagination"
        :row-key="(row: SeoPushLogItem) => row.id"
        :scroll-x="1180"
        :bordered="false"
        :single-line="false"
        @update:page="changePage"
      />
      <div v-if="!loading && !logs.items.length" class="push-empty">
        还没有推送记录。发布一篇文章后，系统会把 IndexNow 与百度的提交结果记录在这里。
      </div>
    </section>
  </div>
</template>

<style scoped>
.push-overview {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 16px;
  margin-bottom: 20px;
}

.channel-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 18px;
}

.channel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.channel-icon {
  display: inline-grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  font-size: 18px;
}

.channel-icon.amber { color: #9a6b00; background: #fff1ca; }
.channel-icon.green { color: #2f7c55; background: #e3f2e9; }
.channel-icon.blue { color: #2867a3; background: #e4f0fb; }
.channel-icon.purple { color: #6c4bb5; background: #eee8fb; }

.channel-card h2 {
  margin: 2px 0 0;
  font-family: var(--font-serif);
  font-size: 19px;
}

.channel-card p {
  flex: 1;
  margin: 0;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.7;
}

.channel-card code {
  padding: 1px 4px;
  border-radius: 4px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
  font-size: 11px;
}

.channel-meta {
  padding-top: 8px;
  border-top: 1px dashed var(--line);
  color: var(--muted);
  font-size: 11px;
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.channel-meta.endpoint {
  font-family: var(--font-mono);
}

.config-guide {
  padding: 20px 22px;
  margin-bottom: 20px;
}

.config-guide-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 18px;
  margin-bottom: 14px;
}

.config-guide-head h2 {
  margin: 3px 0 6px;
  font-family: var(--font-serif);
  font-size: 21px;
  line-height: 1.3;
}

.config-guide-head p:not(.eyebrow) {
  margin: 0;
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.7;
}

.config-guide p code,
.form-note code,
.config-footer-note code {
  padding: 1px 5px;
  border-radius: 5px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
  font-size: 11.5px;
}

.config-form-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 16px;
  align-items: stretch;
}

.config-group {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--surface-soft);
}

.config-group-title {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  min-height: 24px;
  color: var(--text);
  font-size: 14px;
  font-weight: 800;
}

.config-group-title > span {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.config-group.wide {
  grid-column: span 2;
}

.google-config-grid {
  display: grid;
  grid-template-columns: minmax(0, 0.8fr) minmax(0, 1.2fr);
  gap: 14px;
  align-items: start;
}

.google-config-grid .google-clear {
  grid-column: 1 / -1;
}

.switch-line {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--surface);
}

.switch-line > div {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.switch-line strong {
  font-size: 13px;
}

.switch-line small {
  color: var(--muted);
  font-size: 11px;
  line-height: 1.55;
}

.form-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.form-field > label {
  color: var(--text-soft);
  font-size: 12px;
  font-weight: 700;
}

.form-field > label small {
  display: block;
  margin-top: 2px;
  color: var(--muted);
  font-size: 10.5px;
  font-weight: 400;
  line-height: 1.5;
}

.inline-field {
  display: flex;
  align-items: center;
  gap: 8px;
}

.inline-field :deep(.n-input) {
  flex: 1;
  min-width: 0;
}

.inline-field > small {
  color: var(--muted);
  font-size: 11px;
  white-space: nowrap;
}

.form-note {
  margin: auto 0 0;
  padding-top: 8px;
  border-top: 1px dashed var(--line);
  color: var(--muted);
  font-size: 11px;
  line-height: 1.65;
}

.config-footer-note {
  margin-top: 14px;
  padding: 10px 12px;
  border-radius: 10px;
  color: var(--muted);
  background: var(--surface-soft);
  font-size: 11.5px;
  line-height: 1.7;
}

.config-footer-note strong {
  color: var(--text-soft);
}

.index-panel {
  padding-bottom: 12px;
  margin-bottom: 20px;
}

.index-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 18px;
  margin-bottom: 16px;
}

.index-head h2,
.logs-head h2 {
  margin: 3px 0 6px;
  font-family: var(--font-serif);
  font-size: 21px;
  line-height: 1.3;
}

.index-head p:not(.eyebrow) {
  max-width: 760px;
  margin: 0;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.7;
}

.index-tools {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 0 0 auto;
}

.logs-head {
  margin-bottom: 14px;
}

:deep(.engine-status-cell) {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
  min-width: 0;
}

:deep(.engine-status-cell small) {
  display: -webkit-box;
  overflow: hidden;
  max-width: 270px;
  color: var(--muted);
  font-size: 11px;
  line-height: 1.45;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

:deep(.index-article-cell) {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

:deep(.index-article-link) {
  overflow: hidden;
  color: var(--text);
  font-weight: 650;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.index-article-link:hover) {
  color: var(--accent-strong);
}

:deep(.index-article-cell small) {
  overflow: hidden;
  color: var(--muted);
  font-family: var(--font-mono);
  font-size: 10.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.logs-panel {
  padding-bottom: 10px;
}

.filters-row {
  margin-bottom: 18px;
}

.log-total {
  margin-left: auto;
  color: var(--muted);
  font-size: 12.5px;
}

:deep(.article-link) {
  max-width: 100%;
  padding: 0;
  border: 0;
  color: var(--text);
  background: transparent;
  cursor: pointer;
  font-weight: 650;
  text-align: left;
}

:deep(.article-link:hover) {
  color: var(--accent-strong);
}

:deep(.push-url) {
  display: block;
  overflow: hidden;
  max-width: 280px;
  color: var(--accent-strong);
  font-family: var(--font-mono);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.response-cell) {
  display: block;
  overflow: hidden;
  max-width: 280px;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.push-empty {
  padding: 10px 0 22px;
  color: var(--muted);
  font-size: 13px;
  text-align: center;
}

@media (max-width: 1200px) {
  .push-overview {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .config-form-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .config-group:last-child {
    grid-column: 1 / -1;
  }
}

@media (max-width: 720px) {
  .push-overview {
    grid-template-columns: 1fr;
  }

  .log-total {
    width: 100%;
    margin-left: 0;
  }

  .config-guide-head {
    flex-direction: column;
  }

  .config-form-grid {
    grid-template-columns: 1fr;
  }

  .config-group:last-child {
    grid-column: auto;
  }

  .config-group.wide {
    grid-column: auto;
  }

  .google-config-grid {
    grid-template-columns: 1fr;
  }

  .index-head {
    align-items: flex-start;
    flex-direction: column;
  }

  .index-tools {
    width: 100%;
    flex-wrap: wrap;
  }
}
</style>
