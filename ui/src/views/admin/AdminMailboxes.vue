<script setup lang="ts">
import { computed, h, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { NButton, NSpace, NTag, type DataTableColumns, type SelectOption } from 'naive-ui'
import {
  AddOutline,
  CheckmarkCircleOutline,
  MailOutline,
  PeopleOutline,
  PersonAddOutline,
  RefreshOutline,
  SearchOutline,
} from '@vicons/ionicons5'
import { mailboxApi } from '@/api'
import { dialog, message } from '@/utils/feedback'
import { formatDateTime } from '@/utils/format'
import type {
  MailboxCreatePayload,
  MailboxItem,
  MailboxPolicy,
  MailboxStats,
  MailboxUpdatePayload,
  MailboxUserOption,
  PageData,
} from '@/types'

type MailboxStatus = 'active' | 'disabled'

const PAGE_SIZE = 10
const router = useRouter()
const loading = ref(false)
const saving = ref(false)
const savingConfig = ref(false)
const togglingId = ref<number | null>(null)
const data = ref<PageData<MailboxItem>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const stats = ref<MailboxStats>({ total: 0, active: 0, disabled: 0, bound: 0, unbound: 0, auto_assigned: 0 })
const policy = reactive<MailboxPolicy>({ domain: 'hhzx.local', auto_assign: true })
const configForm = reactive<MailboxPolicy>({ domain: '', auto_assign: true })
const filters = reactive({ page: 1, keyword: '', status: '', binding: '' })

const showEditor = ref(false)
const editingId = ref<number | null>(null)
const userOptions = ref<MailboxUserOption[]>([])
const userOptionsLoading = ref(false)
let userSearchTimer: ReturnType<typeof setTimeout> | undefined
const form = reactive({
  address: '',
  user_id: null as number | null,
  display_name: '',
  status: 'active' as MailboxStatus,
  notes: '',
})

const statusFilterOptions = [
  { label: '全部状态', value: '' },
  { label: '正常', value: 'active' },
  { label: '已停用', value: 'disabled' },
]
const bindingFilterOptions = [
  { label: '全部绑定情况', value: '' },
  { label: '已绑定用户', value: 'bound' },
  { label: '未绑定用户', value: 'unbound' },
]
const editStatusOptions = [
  { label: '正常（可用于登录）', value: 'active' },
  { label: '停用（暂停邮箱地址登录）', value: 'disabled' },
]

const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: data.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

const userSelectOptions = computed<SelectOption[]>(() =>
  userOptions.value.map((item) => {
    const takenByOther = Boolean(item.mailbox_id && item.mailbox_id !== editingId.value)
    const suffix = takenByOther ? ` · 已绑定 ${item.mailbox_address || '其他邮箱'}` : ''
    return {
      label: `${item.nickname || item.username} (@${item.username})${item.email ? ` · ${item.email}` : ''}${suffix}`,
      value: item.id,
      disabled: takenByOther,
    }
  }),
)

async function loadList() {
  loading.value = true
  try {
    data.value = await mailboxApi.adminList({
      page: filters.page,
      size: PAGE_SIZE,
      keyword: filters.keyword.trim() || undefined,
      status: filters.status || undefined,
      binding: filters.binding || undefined,
    })
  } finally {
    loading.value = false
  }
}

async function loadStats() {
  stats.value = await mailboxApi.stats()
}

async function loadConfig() {
  const current = await mailboxApi.config()
  Object.assign(policy, current)
  Object.assign(configForm, current)
}

async function loadAll() {
  try {
    await Promise.all([loadList(), loadStats(), loadConfig()])
  } catch {
    // The HTTP interceptor displays the error.
  }
}

onMounted(loadAll)
onBeforeUnmount(() => {
  if (userSearchTimer) clearTimeout(userSearchTimer)
})

function search() {
  filters.page = 1
  loadList().catch(() => undefined)
}

function resetFilters() {
  filters.keyword = ''
  filters.status = ''
  filters.binding = ''
  filters.page = 1
  loadList().catch(() => undefined)
}

function changePage(page: number) {
  filters.page = page
  loadList().catch(() => undefined)
}

async function saveConfig() {
  const domain = configForm.domain.trim()
  if (!domain) {
    message.warning('请填写默认邮箱域名')
    return
  }
  savingConfig.value = true
  try {
    const updated = await mailboxApi.updateConfig({ domain, auto_assign: configForm.auto_assign })
    Object.assign(policy, updated)
    Object.assign(configForm, updated)
    message.success('邮箱分配设置已保存，后续注册和管理员创建邮箱将使用新设置')
    await Promise.all([loadStats(), loadList()])
  } catch {
    // The HTTP interceptor displays validation errors such as an invalid domain.
  } finally {
    savingConfig.value = false
  }
}

async function loadUserOptions(keyword = '') {
  userOptionsLoading.value = true
  try {
    const list = await mailboxApi.userOptions(keyword)
    const selectedId = form.user_id
    if (selectedId) {
      const selected = userOptions.value.find((item) => item.id === selectedId)
      if (selected && !list.some((item) => item.id === selected.id)) list.unshift(selected)
    }
    userOptions.value = list
  } catch {
    // The HTTP interceptor displays the error; keep the current selection usable.
  } finally {
    userOptionsLoading.value = false
  }
}

function searchUsers(keyword: string) {
  if (userSearchTimer) clearTimeout(userSearchTimer)
  userSearchTimer = setTimeout(() => {
    loadUserOptions(keyword.trim())
  }, 250)
}

function openCreate() {
  editingId.value = null
  Object.assign(form, { address: '', user_id: null, display_name: '', status: 'active', notes: '' })
  userOptions.value = []
  showEditor.value = true
  loadUserOptions('')
}

function openEdit(row: MailboxItem) {
  editingId.value = row.id
  Object.assign(form, {
    address: row.address,
    user_id: row.user_id,
    display_name: row.display_name || '',
    status: row.status === 'disabled' ? 'disabled' : 'active',
    notes: row.notes || '',
  })
  userOptions.value = row.user_id
    ? [{
        id: row.user_id,
        username: row.owner_username || '',
        nickname: row.owner_nickname || row.owner_username || '',
        email: null,
        mailbox_id: row.id,
        mailbox_address: row.address,
      }]
    : []
  showEditor.value = true
  loadUserOptions('')
}

async function saveMailbox() {
  const address = form.address.trim()
  if (editingId.value && !address) {
    message.warning('请填写邮箱地址')
    return
  }
  if (editingId.value && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(address)) {
    message.warning('请输入完整的邮箱地址，例如 alice@example.com')
    return
  }
  if (!editingId.value && address && address.includes('@') && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(address)) {
    message.warning('请输入正确的邮箱地址，例如 alice@example.com')
    return
  }
  saving.value = true
  try {
    const common = {
      display_name: form.display_name.trim() || null,
      user_id: form.user_id ?? null,
      status: form.status,
      notes: form.notes.trim() || null,
    }
    if (editingId.value) {
      const payload: MailboxUpdatePayload = { ...common, address }
      const updated = await mailboxApi.update(editingId.value, payload)
      message.success(`邮箱 ${updated.address} 已更新`)
    } else {
      const payload: MailboxCreatePayload = { ...common, address: address || null }
      const created = await mailboxApi.create(payload)
      message.success(`邮箱 ${created.address} 已创建`)
    }
    showEditor.value = false
    await Promise.all([loadList(), loadStats()])
  } catch {
    // The HTTP interceptor displays errors such as duplicate addresses or double bindings.
  } finally {
    saving.value = false
  }
}

async function toggleStatus(row: MailboxItem) {
  const nextStatus: MailboxStatus = row.status === 'active' ? 'disabled' : 'active'
  togglingId.value = row.id
  try {
    await mailboxApi.update(row.id, { status: nextStatus })
    message.success(nextStatus === 'active' ? `已启用 ${row.address}` : `已停用 ${row.address}，该地址暂时不能用于登录`)
    await Promise.all([loadList(), loadStats()])
  } catch {
    // The HTTP interceptor displays the error.
  } finally {
    togglingId.value = null
  }
}

function removeMailbox(row: MailboxItem) {
  const owner = row.owner_nickname || row.owner_username || `用户 #${row.user_id}`
  const content = row.user_id
    ? `确定删除邮箱「${row.address}」吗？它会从 ${owner} 的账号解绑并永久删除；若该用户未填写联系邮箱，将无法解绑其唯一邮箱。此操作不可恢复。`
    : `确定删除未绑定的邮箱「${row.address}」吗？此操作不可恢复。`
  dialog.warning({
    title: '删除邮箱地址',
    content,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await mailboxApi.remove(row.id)
        message.success('邮箱地址已删除')
        if (data.value.items.length === 1 && filters.page > 1) filters.page -= 1
        await Promise.all([loadList(), loadStats()])
      } catch {
        // The HTTP interceptor displays the error.
      }
    },
  })
}

async function copyAddress(address: string) {
  try {
    await navigator.clipboard.writeText(address)
    message.success('邮箱地址已复制')
  } catch {
    message.warning('复制失败，请手动选择地址复制')
  }
}

function openInbox(row: MailboxItem) {
  router.push({ path: '/admin/inbox', query: { mailbox_id: String(row.id) } })
}

const columns: DataTableColumns<MailboxItem> = [
  {
    title: '邮箱地址',
    key: 'address',
    minWidth: 240,
    render(row) {
      return h('div', { class: 'address-cell' }, [
        h('strong', { class: 'address-text' }, row.address),
        h('div', { class: 'address-meta' }, [
          h('span', { class: 'source-pill' }, row.source === 'auto' ? '注册自动分配' : '管理员创建'),
          row.notes ? h('span', { class: 'notes-text', title: row.notes }, row.notes) : null,
        ]),
      ])
    },
  },
  {
    title: '绑定用户',
    key: 'user_id',
    minWidth: 150,
    render(row) {
      if (!row.user_id) {
        return h('span', { class: 'unbound-pill' }, '未绑定用户')
      }
      return h('div', { class: 'owner-cell' }, [
        h('strong', row.owner_nickname || row.owner_username || `用户 #${row.user_id}`),
        h('small', `@${row.owner_username || row.user_id}`),
      ])
    },
  },
  {
    title: '显示名称',
    key: 'display_name',
    minWidth: 100,
    render(row) {
      return row.display_name || h('span', { class: 'muted' }, '—')
    },
  },
  {
    title: '状态',
    key: 'status',
    width: 78,
    render(row) {
      return h(
        NTag,
        { size: 'small', bordered: false, type: row.status === 'active' ? 'success' : 'default' },
        { default: () => (row.status === 'active' ? '正常' : '已停用') },
      )
    },
  },
  {
    title: '创建时间',
    key: 'created_at',
    width: 146,
    render(row) {
      return h('span', { class: 'muted' }, formatDateTime(row.created_at))
    },
  },
  {
    title: '操作',
    key: 'actions',
    width: 288,
    fixed: 'right',
    render(row) {
      return h(
        NSpace,
        { size: 6, wrap: false },
        {
          default: () => [
            h(NButton, { size: 'small', secondary: true, onClick: () => copyAddress(row.address) }, { default: () => '复制' }),
            h(NButton, { size: 'small', secondary: true, onClick: () => openInbox(row) }, { default: () => '收件' }),
            h(NButton, { size: 'small', secondary: true, type: 'primary', onClick: () => openEdit(row) }, { default: () => '编辑' }),
            h(
              NButton,
              {
                size: 'small',
                secondary: true,
                type: row.status === 'active' ? 'warning' : 'success',
                loading: togglingId.value === row.id,
                onClick: () => toggleStatus(row),
              },
              { default: () => (row.status === 'active' ? '停用' : '启用') },
            ),
            h(NButton, { size: 'small', secondary: true, type: 'error', onClick: () => removeMailbox(row) }, { default: () => '删除' }),
          ],
        },
      )
    },
  },
]
</script>

<template>
  <div class="admin-page mailbox-page">
    <div class="page-head">
      <div>
        <h1>邮箱管理</h1>
        <p>管理邮箱地址、注册分配规则与收件范围；点击行内「收件」可查看该邮箱（含未绑定邮箱）收到的真实邮件。</p>
      </div>
      <div class="head-actions">
        <n-button secondary :loading="loading" @click="loadAll">
          <template #icon><n-icon :component="RefreshOutline" /></template>
          刷新
        </n-button>
        <n-button type="primary" @click="openCreate">
          <template #icon><n-icon :component="AddOutline" /></template>
          创建邮箱
        </n-button>
      </div>
    </div>

    <div class="mailbox-stats">
      <article class="stat-card">
        <span class="stat-icon"><n-icon :size="20" :component="MailOutline" /></span>
        <div><small>邮箱地址总数</small><strong>{{ stats.total }}</strong></div>
      </article>
      <article class="stat-card">
        <span class="stat-icon"><n-icon :size="20" :component="PeopleOutline" /></span>
        <div><small>已绑定用户</small><strong>{{ stats.bound }}</strong></div>
      </article>
      <article class="stat-card">
        <span class="stat-icon"><n-icon :size="20" :component="PersonAddOutline" /></span>
        <div><small>未绑定用户</small><strong>{{ stats.unbound }}</strong></div>
      </article>
      <article class="stat-card">
        <span class="stat-icon"><n-icon :size="20" :component="CheckmarkCircleOutline" /></span>
        <div><small>正常可用 / 已停用</small><strong>{{ stats.active }} <em>/ {{ stats.disabled }}</em></strong></div>
      </article>
    </div>

    <section class="admin-panel config-panel">
      <div class="config-copy">
        <p class="eyebrow">ASSIGNMENT POLICY</p>
        <h2>注册自动分配规则</h2>
        <p>开启自动分配后，新注册用户无需填写联系邮箱，系统会按「用户名@默认域名」分配地址；若地址已被占用会自动追加数字后缀。关闭后，新用户必须填写联系邮箱，邮箱地址只能由管理员创建和绑定。</p>
        <p class="config-note">修改默认域名只影响之后新分配的地址，不会改写已有邮箱。收信开关、MX 主机名、体积与会话限制都在「收信网关」中直接配置，由纯 Rust 内置 ESMTP 收信服务（端口 25，动态查询邮箱目录）应用；外发邮件由 Lettre 负责投递。</p>
      </div>
      <div class="config-form">
        <div class="config-field">
          <label for="mailbox-domain">默认邮箱域名</label>
          <n-input id="mailbox-domain" v-model:value="configForm.domain" placeholder="mail.example.com" :disabled="savingConfig" @keyup.enter="saveConfig" />
          <small>当前生效：@{{ policy.domain }}。请使用你实际拥有并完成邮件解析的域名。</small>
        </div>
        <div class="config-switch">
          <div>
            <strong>注册时自动分配邮箱</strong>
            <small>{{ configForm.auto_assign ? '新用户注册成功后立即获得一个邮箱地址' : '新用户不会自动获得邮箱，只能由管理员创建并绑定' }}</small>
          </div>
          <n-switch v-model:value="configForm.auto_assign" :disabled="savingConfig" />
        </div>
        <div class="config-actions">
          <n-button type="primary" :loading="savingConfig" @click="saveConfig">保存分配设置</n-button>
          <n-button secondary @click="router.push('/admin/mail-gateway')">前往收信网关设置</n-button>
        </div>
      </div>
    </section>

    <section class="admin-panel list-panel">
      <div class="list-heading">
        <div>
          <p class="eyebrow">MAILBOX DIRECTORY</p>
          <h2>全部邮箱</h2>
        </div>
        <span class="muted">搜索支持地址、显示名称、备注以及绑定用户的用户名 / 昵称</span>
      </div>

      <div class="toolbar-row filters-row">
        <n-input
          v-model:value="filters.keyword"
          placeholder="搜索邮箱地址、用户或备注"
          clearable
          style="width: 280px"
          @keyup.enter="search"
        >
          <template #prefix><n-icon :component="SearchOutline" /></template>
        </n-input>
        <n-select v-model:value="filters.status" :options="statusFilterOptions" style="width: 138px" @update:value="search" />
        <n-select v-model:value="filters.binding" :options="bindingFilterOptions" style="width: 168px" @update:value="search" />
        <n-button type="primary" secondary @click="search">筛选</n-button>
        <n-button quaternary @click="resetFilters">重置</n-button>
        <span class="filter-total">筛选结果 {{ data.total }} 条</span>
      </div>

      <n-data-table
        remote
        :loading="loading"
        :columns="columns"
        :data="data.items"
        :pagination="pagination"
        :row-key="(row: MailboxItem) => row.id"
        :scroll-x="1040"
        :bordered="false"
        :single-line="false"
        @update:page="changePage"
      >
        <template #empty>
          <div class="table-empty">
            <strong>{{ filters.keyword || filters.status || filters.binding ? '没有符合条件的邮箱' : '还没有邮箱地址' }}</strong>
            <span>可以调整筛选条件，或点击右上角「创建邮箱」；开启注册自动分配后，新用户会在这里出现。</span>
          </div>
        </template>
      </n-data-table>
    </section>

    <n-modal
      v-model:show="showEditor"
      preset="card"
      :bordered="false"
      :style="{ width: 'min(620px, 94vw)' }"
      :title="editingId ? '编辑邮箱地址' : '创建邮箱地址'"
    >
      <div class="mailbox-form">
        <div>
          <label class="field-label">邮箱地址</label>
          <n-input
            v-model:value="form.address"
            maxlength="254"
            :placeholder="editingId ? 'username@example.com' : `留空自动生成，或填写 alice / alice@${policy.domain}`"
            clearable
          />
          <p class="field-hint">
            {{ editingId ? '修改地址会同步更新邮箱前缀与域名，并立即影响该地址的登录。' : `只填写前缀时使用当前默认域名 @${policy.domain}；填写完整地址可使用其他域名；全部留空将自动生成唯一地址。` }}
          </p>
        </div>

        <div>
          <label class="field-label">绑定用户（选填）</label>
          <n-select
            v-model:value="form.user_id"
            filterable
            remote
            clearable
            :loading="userOptionsLoading"
            :options="userSelectOptions"
            placeholder="不绑定用户，或搜索并选择一个用户"
            @search="searchUsers"
          />
          <p class="field-hint">留空即创建不绑定用户的邮箱。一个用户只能绑定一个邮箱；若所选用户已有其他邮箱，需要先解绑原邮箱。</p>
        </div>

        <div class="field-grid">
          <div>
            <label class="field-label">显示名称（选填）</label>
            <n-input v-model:value="form.display_name" maxlength="60" placeholder="例如：客服邮箱、运维团队" clearable />
          </div>
          <div>
            <label class="field-label">状态</label>
            <n-select v-model:value="form.status" :options="editStatusOptions" />
          </div>
        </div>

        <div>
          <label class="field-label">管理员备注（选填）</label>
          <n-input
            v-model:value="form.notes"
            type="textarea"
            maxlength="500"
            show-count
            :autosize="{ minRows: 2, maxRows: 4 }"
            placeholder="仅管理员可见，用于记录用途或分配说明"
          />
        </div>

        <p v-if="form.status === 'disabled'" class="status-warning">停用后该邮箱地址不能用于登录，但绑定用户的用户名 / 联系邮箱登录不受影响；管理员仍可随时重新启用。</p>
      </div>
      <template #footer>
        <div class="modal-actions">
          <n-button @click="showEditor = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="saveMailbox">
            {{ editingId ? '保存修改' : '创建邮箱' }}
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

.mailbox-stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
}

.stat-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px 18px;
  border: 1px solid var(--line);
  border-radius: var(--radius-md);
  background: var(--surface);
  box-shadow: var(--shadow-sm);
}

.stat-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 42px;
  height: 42px;
  border-radius: 13px;
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.stat-card small {
  display: block;
  margin-bottom: 3px;
  color: var(--muted);
  font-size: 12px;
}

.stat-card strong {
  font-family: var(--font-serif);
  font-size: 24px;
  line-height: 1.1;
}

.stat-card em {
  color: var(--muted);
  font-family: var(--font-sans);
  font-size: 13px;
  font-style: normal;
  font-weight: 600;
}

.config-panel {
  display: grid;
  grid-template-columns: minmax(0, 1.1fr) minmax(300px, 0.9fr);
  gap: 28px;
  align-items: center;
  background:
    radial-gradient(circle at 100% 0%, color-mix(in srgb, var(--accent-soft) 85%, transparent), transparent 22rem),
    var(--surface);
}

.config-copy h2 {
  margin: 6px 0 10px;
  font-family: var(--font-serif);
  font-size: 22px;
}

.config-copy > p:not(.eyebrow) {
  margin: 0;
  color: var(--text-soft);
  font-size: 13px;
  line-height: 1.8;
}

.config-copy .config-note {
  margin-top: 8px;
  color: var(--muted);
  font-size: 12px;
}

.config-form {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  border: 1px solid var(--line);
  border-radius: 15px;
  background: color-mix(in srgb, var(--surface-soft) 72%, transparent);
}

.config-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.config-actions .n-button {
  flex: 1;
}

.config-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.config-field label {
  color: var(--text-soft);
  font-size: 12.5px;
  font-weight: 750;
}

.config-field small {
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.55;
}

.config-switch {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--surface);
}

.config-switch strong {
  display: block;
  font-size: 13px;
}

.config-switch small {
  display: block;
  margin-top: 2px;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.5;
}

.list-heading {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 14px;
  margin-bottom: 16px;
  flex-wrap: wrap;
}

.list-heading h2 {
  margin: 4px 0 0;
  font-family: var(--font-serif);
  font-size: 21px;
}

.list-heading > span {
  font-size: 12px;
}

.filters-row {
  margin-bottom: 16px;
}

.filter-total {
  margin-left: auto;
  color: var(--muted);
  font-size: 12.5px;
}

:deep(.address-cell) {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

:deep(.address-text) {
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 750;
  overflow-wrap: anywhere;
}

:deep(.address-meta) {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

:deep(.source-pill) {
  flex-shrink: 0;
  padding: 1px 7px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 10.5px;
  font-weight: 700;
}

:deep(.notes-text) {
  overflow: hidden;
  color: var(--muted);
  font-size: 11.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.unbound-pill) {
  display: inline-block;
  padding: 3px 9px;
  border: 1px dashed var(--line-strong);
  border-radius: 99px;
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 650;
}

:deep(.owner-cell) {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

:deep(.owner-cell strong) {
  overflow: hidden;
  font-size: 13px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.owner-cell small) {
  color: var(--muted);
  font-size: 11.5px;
}

:deep(.table-empty) {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 30px 16px;
  color: var(--muted);
  font-size: 12.5px;
  text-align: center;
  white-space: normal;
}

:deep(.table-empty strong) {
  color: var(--text);
  font-size: 15px;
}

.mailbox-form {
  display: flex;
  flex-direction: column;
  gap: 15px;
}

.field-label {
  display: block;
  margin-bottom: 6px;
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 700;
}

.field-hint {
  margin: 6px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.6;
}

.field-grid {
  display: grid;
  grid-template-columns: 1.1fr 0.9fr;
  gap: 12px;
}

.status-warning {
  margin: 0;
  padding: 9px 11px;
  border: 1px solid color-mix(in srgb, var(--accent) 28%, var(--line));
  border-radius: 10px;
  color: var(--text-soft);
  background: var(--accent-soft);
  font-size: 11.5px;
  line-height: 1.65;
}

.modal-actions {
  display: flex;
  justify-content: flex-end;
  gap: 9px;
}

@media (max-width: 960px) {
  .mailbox-stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .config-panel {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 560px) {
  .mailbox-stats {
    grid-template-columns: 1fr;
  }

  .filter-total {
    width: 100%;
    margin-left: 0;
  }

  .field-grid {
    grid-template-columns: 1fr;
  }
}
</style>
