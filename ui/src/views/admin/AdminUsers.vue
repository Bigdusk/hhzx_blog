<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, watch } from 'vue'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import { SearchOutline } from '@vicons/ionicons5'
import UserAvatar from '@/components/UserAvatar.vue'
import { rbacApi, userApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import type { AdminUser, PageData, RoleItem, UpdateUserPayload } from '@/types'
import { formatDate } from '@/utils/format'
import { dialog, message } from '@/utils/feedback'

const PAGE_SIZE = 10
const auth = useAuthStore()
const loading = ref(false)
const saving = ref(false)
const data = ref<PageData<AdminUser>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const roles = ref<RoleItem[]>([])
const filters = reactive({ keyword: '', page: 1 })
const modalOpen = ref(false)
const editingUser = ref<AdminUser | null>(null)
const form = reactive({
  nickname: '',
  email: '',
  avatar: '',
  role_id: null as number | null,
  email_verified: false,
  new_password: '',
})

const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: data.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

const isEditingSelf = computed(() => editingUser.value?.id === auth.user?.id)
const canManageRoles = computed(() => auth.hasPermission('role:manage'))
const roleOptions = computed(() => {
  const options = roles.value.map((role) => ({
    label: `${role.name}${role.is_system ? '（系统）' : ''}`,
    value: role.id,
  }))
  if (!options.length && editingUser.value?.role_id != null) {
    options.push({ label: editingUser.value.role_name || '当前角色', value: editingUser.value.role_id })
  }
  return options
})

watch(
  () => form.email,
  (value) => {
    if (!editingUser.value) return
    const nextEmail = value.trim().toLowerCase()
    const originalEmail = (editingUser.value.email || '').trim().toLowerCase()
    // 管理员修改邮箱后默认重置验证状态；仍可在下方手动勾选为已验证。
    if (nextEmail !== originalEmail && form.email_verified) form.email_verified = false
  },
  { flush: 'sync' },
)

async function loadUsers() {
  loading.value = true
  try {
    data.value = await userApi.list({
      page: filters.page,
      size: PAGE_SIZE,
      keyword: filters.keyword.trim() || undefined,
    })
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  const tasks: Promise<unknown>[] = [loadUsers()]
  if (canManageRoles.value) {
    tasks.push(rbacApi.roles().then((list) => (roles.value = list)).catch(() => undefined))
  }
  await Promise.all(tasks)
})

function search() {
  filters.page = 1
  loadUsers()
}

function changePage(page: number) {
  filters.page = page
  loadUsers()
}

function openEdit(row: AdminUser) {
  editingUser.value = row
  form.nickname = row.nickname
  form.email = row.email || ''
  form.avatar = row.avatar || ''
  form.role_id = row.role_id
  form.email_verified = row.email_verified
  form.new_password = ''
  modalOpen.value = true
}

async function saveUser() {
  if (!editingUser.value || saving.value) return
  if (!form.nickname.trim()) {
    message.warning('请填写昵称')
    return
  }
  const email = form.email.trim().toLowerCase()
  if (email && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
    message.warning('请填写正确的联系邮箱')
    return
  }
  if (form.new_password && form.new_password.length < 8) {
    message.warning('新密码至少需要 8 个字符')
    return
  }
  const payload: UpdateUserPayload = {
    nickname: form.nickname.trim(),
    email: email || null,
    avatar: form.avatar.trim() || null,
    role_id: canManageRoles.value && !isEditingSelf.value ? form.role_id : undefined,
    email_verified: form.email_verified,
    new_password: form.new_password || null,
  }
  saving.value = true
  try {
    await userApi.update(editingUser.value.id, payload)
    message.success('用户信息已更新')
    modalOpen.value = false
    if (editingUser.value.id === auth.user?.id) await auth.fetchMe(true)
    await loadUsers()
  } finally {
    saving.value = false
  }
}

function confirmDelete(row: AdminUser) {
  dialog.warning({
    title: '删除用户',
    content: `确定删除账号「${row.username}」吗？该用户的文章与评论会保留，但作者会显示为已注销用户。`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await userApi.remove(row.id)
        message.success('用户已删除')
        if (data.value.items.length === 1 && filters.page > 1) filters.page -= 1
        await loadUsers()
      } catch {
        // Interceptor displays errors such as deleting the last admin.
      }
    },
  })
}

const columns: DataTableColumns<AdminUser> = [
  {
    title: '用户',
    key: 'username',
    minWidth: 190,
    render(row) {
      return h('div', { class: 'user-cell' }, [
        h(UserAvatar, { src: row.avatar, name: row.nickname || row.username, size: 36 }),
        h('div', [h('strong', row.nickname || row.username), h('small', `@${row.username}`)]),
      ])
    },
  },
  {
    title: '邮箱',
    key: 'email',
    minWidth: 190,
    render(row) {
      if (!row.email) {
        return h('span', { class: 'muted' }, '未填写联系邮箱')
      }
      return h('div', { class: 'email-cell' }, [
        h('span', row.email),
        h(NTag, { size: 'tiny', bordered: false, type: row.email_verified ? 'success' : 'warning' }, { default: () => (row.email_verified ? '已验证' : '未验证') }),
      ])
    },
  },
  {
    title: '角色',
    key: 'role_name',
    width: 120,
    render(row) {
      return h(
        NTag,
        { size: 'small', bordered: false, type: row.role_name === '管理员' ? 'warning' : 'info' },
        { default: () => row.role_name },
      )
    },
  },
  {
    title: '注册时间',
    key: 'created_at',
    width: 120,
    render(row) {
      return h('span', { class: 'muted' }, formatDate(row.created_at))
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
        { size: 6 },
        {
          default: () => [
            h(NButton, { size: 'small', secondary: true, type: 'primary', onClick: () => openEdit(row) }, { default: () => '编辑' }),
            h(
              NButton,
              {
                size: 'small',
                secondary: true,
                type: 'error',
                disabled: row.id === auth.user?.id,
                title: row.id === auth.user?.id ? '不能删除当前登录账号' : undefined,
                onClick: () => confirmDelete(row),
              },
              { default: () => '删除' },
            ),
          ],
        },
      )
    },
  },
]
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>用户管理</h1>
        <p>共 {{ data.total }} 位用户。可以调整角色、基本资料，或为忘记密码的用户重置密码。</p>
      </div>
    </div>

    <section class="admin-panel">
      <div class="toolbar-row filters-row">
        <n-input
          v-model:value="filters.keyword"
          placeholder="搜索用户名、昵称或邮箱"
          clearable
          style="width: 300px"
          @keyup.enter="search"
        >
          <template #prefix><n-icon :component="SearchOutline" /></template>
        </n-input>
        <n-button type="primary" secondary @click="search">搜索</n-button>
      </div>

      <n-data-table
        remote
        :loading="loading"
        :columns="columns"
        :data="data.items"
        :pagination="pagination"
        :row-key="(row: AdminUser) => row.id"
        :scroll-x="880"
        :bordered="false"
        :single-line="false"
        @update:page="changePage"
      />
    </section>

    <n-modal v-model:show="modalOpen" preset="card" :bordered="false" :style="{ width: 'min(560px, 94vw)' }" title="编辑用户">
      <div class="user-modal-head" v-if="editingUser">
        <UserAvatar :src="form.avatar" :name="form.nickname || editingUser.username" :size="50" />
        <div>
          <strong>{{ editingUser.username }}</strong>
          <span>注册于 {{ formatDate(editingUser.created_at) }}</span>
        </div>
      </div>

      <div class="modal-form">
        <div class="field-grid">
          <div>
            <label class="field-label">昵称</label>
            <n-input v-model:value="form.nickname" maxlength="30" placeholder="展示昵称" />
          </div>
          <div>
            <label class="field-label">联系邮箱（选填）</label>
            <n-input v-model:value="form.email" placeholder="name@example.com；已分配邮箱时可留空" />
          </div>
        </div>

        <div>
          <label class="field-label">头像地址（选填）</label>
          <n-input v-model:value="form.avatar" placeholder="https://… 或 /uploads/…" clearable />
        </div>

        <div>
          <label class="field-label">角色</label>
          <n-select
            v-model:value="form.role_id"
            :disabled="isEditingSelf || !canManageRoles"
            :options="roleOptions"
            :placeholder="canManageRoles ? '选择角色' : '无权限修改角色'"
          />
          <p v-if="isEditingSelf" class="field-hint">为了避免把自己锁在后台外，不能修改当前登录账号的角色。</p>
          <p v-else-if="!canManageRoles" class="field-hint">当前账号没有角色管理权限，不能查看或修改用户角色。</p>
        </div>

        <div>
          <label class="field-label">邮箱验证状态</label>
          <n-space align="center">
            <n-switch v-model:value="form.email_verified" />
            <span class="muted">{{ form.email_verified ? '已验证，可接收通知' : '未验证' }}</span>
          </n-space>
          <p class="field-hint">修改邮箱后会自动变为未验证，除非在这里手动标记为已验证。</p>
        </div>

        <div>
          <label class="field-label">重置密码（选填）</label>
          <n-input
            v-model:value="form.new_password"
            type="password"
            show-password-on="click"
            placeholder="留空表示不修改密码"
            autocomplete="new-password"
          />
          <p class="field-hint">填写后将直接重置该用户密码，至少 8 位并包含字母和数字。</p>
        </div>
      </div>

      <template #footer>
        <div class="modal-footer">
          <n-button @click="modalOpen = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="saveUser">保存修改</n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
.filters-row {
  margin-bottom: 18px;
}

:deep(.user-cell) {
  display: flex;
  align-items: center;
  gap: 10px;
}

:deep(.user-cell > div) {
  display: flex;
  flex-direction: column;
  gap: 1px;
}

:deep(.user-cell strong) {
  font-size: 13.5px;
}

:deep(.user-cell small) {
  color: var(--muted);
  font-size: 11.5px;
}

:deep(.email-cell) {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  font-size: 12.5px;
}

.user-modal-head {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 14px;
  margin-bottom: 17px;
  border-radius: 12px;
  background: var(--surface-soft);
}

.user-modal-head > div {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.user-modal-head span {
  color: var(--muted);
  font-size: 12px;
}

.modal-form {
  display: flex;
  flex-direction: column;
  gap: 15px;
}

.field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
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
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 9px;
}

@media (max-width: 520px) {
  .field-grid {
    grid-template-columns: 1fr;
  }
}
</style>
