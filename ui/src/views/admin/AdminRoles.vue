<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { AddOutline, KeyOutline, PeopleOutline, ShieldCheckmarkOutline } from '@vicons/ionicons5'
import { rbacApi } from '@/api'
import type { PermissionItem, RoleItem } from '@/types'
import { dialog, message } from '@/utils/feedback'

const loading = ref(true)
const saving = ref(false)
const permissions = ref<PermissionItem[]>([])
const roles = ref<RoleItem[]>([])
const selectedId = ref<number | null>(null)
const createOpen = ref(false)

const editModel = reactive({
  name: '',
  description: '',
  permissionIds: [] as number[],
})

const createModel = reactive({
  name: '',
  description: '',
  permissionIds: [] as number[],
})

const selectedRole = computed(() => roles.value.find((role) => role.id === selectedId.value) || null)
const assignablePermissions = computed(() => permissions.value.filter((permission) => permission.code !== '*'))

watch(selectedRole, (role) => {
  if (!role) return
  editModel.name = role.name
  editModel.description = role.description || ''
  editModel.permissionIds = [...role.permission_ids]
})

async function loadData(preferId?: number | null) {
  loading.value = true
  try {
    const [roleList, permissionList] = await Promise.all([rbacApi.roles(), rbacApi.permissions()])
    roles.value = roleList
    permissions.value = permissionList
    const targetId = preferId ?? selectedId.value
    selectedId.value = roleList.some((role) => role.id === targetId) ? (targetId as number) : (roleList[0]?.id ?? null)
  } finally {
    loading.value = false
  }
}

onMounted(() => loadData())

function openCreate() {
  createModel.name = ''
  createModel.description = ''
  createModel.permissionIds = []
  createOpen.value = true
}

async function createRole() {
  if (!createModel.name.trim()) {
    message.warning('请填写角色名称')
    return
  }
  if (!createModel.permissionIds.length) {
    message.warning('请至少选择一项权限')
    return
  }
  saving.value = true
  try {
    const created = await rbacApi.createRole({
      name: createModel.name.trim(),
      description: createModel.description.trim() || null,
      permission_ids: [...createModel.permissionIds],
    })
    message.success('角色已创建')
    createOpen.value = false
    await loadData(created.id)
  } finally {
    saving.value = false
  }
}

async function saveRole() {
  const role = selectedRole.value
  if (!role || role.is_system) return
  if (!editModel.name.trim()) {
    message.warning('请填写角色名称')
    return
  }
  if (!editModel.permissionIds.length) {
    message.warning('请至少选择一项权限')
    return
  }
  saving.value = true
  try {
    await rbacApi.updateRole(role.id, {
      name: editModel.name.trim(),
      description: editModel.description.trim() || null,
      permission_ids: [...editModel.permissionIds],
    })
    message.success('角色权限已更新')
    await loadData(role.id)
  } finally {
    saving.value = false
  }
}

function confirmDeleteRole() {
  const role = selectedRole.value
  if (!role || role.is_system) return
  dialog.warning({
    title: '删除角色',
    content: `确定删除角色「${role.name}」吗？如果还有用户使用这个角色，需要先调整用户角色。`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await rbacApi.removeRole(role.id)
        message.success('角色已删除')
        await loadData(null)
      } catch {
        // Interceptor handles e.g. role still in use.
      }
    },
  })
}
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>角色与权限</h1>
        <p>权限按功能码校验，不再依赖 URL 前缀。系统内置角色只读，你可以创建自定义角色并组合权限。</p>
      </div>
      <n-button type="primary" @click="openCreate">
        <template #icon><n-icon :component="AddOutline" /></template>
        新建角色
      </n-button>
    </div>

    <n-spin :show="loading">
      <div class="roles-layout">
        <section class="admin-panel role-list-panel">
          <div class="admin-panel-title">
            <h2>全部角色</h2>
            <span class="muted">{{ roles.length }} 个</span>
          </div>
          <div class="role-list">
            <button
              v-for="role in roles"
              :key="role.id"
              type="button"
              class="role-card"
              :class="{ active: role.id === selectedId }"
              @click="selectedId = role.id"
            >
              <span class="role-icon">
                <n-icon :size="20" :component="role.is_system ? ShieldCheckmarkOutline : KeyOutline" />
              </span>
              <span class="role-info">
                <strong>{{ role.name }}</strong>
                <small>{{ role.description || '暂无描述' }}</small>
                <span class="role-meta">
                  <n-icon :component="PeopleOutline" /> {{ role.user_count }} 位用户
                  <em v-if="role.is_system">系统</em>
                </span>
              </span>
            </button>
          </div>
        </section>

        <section class="admin-panel role-detail" v-if="selectedRole">
          <div class="detail-head">
            <div>
              <h2>{{ selectedRole.name }}</h2>
              <p v-if="selectedRole.is_system" class="system-note">系统内置角色，权限已固定，无法修改或删除。</p>
              <p v-else>自定义角色，修改后对该角色下所有用户立即生效。</p>
            </div>
            <div class="detail-actions" v-if="!selectedRole.is_system">
              <n-button quaternary type="error" @click="confirmDeleteRole">删除角色</n-button>
              <n-button type="primary" :loading="saving" @click="saveRole">保存修改</n-button>
            </div>
          </div>

          <div class="role-fields">
            <div>
              <label class="field-label">角色名称</label>
              <n-input v-model:value="editModel.name" :disabled="selectedRole.is_system" maxlength="30" />
            </div>
            <div>
              <label class="field-label">角色描述</label>
              <n-input v-model:value="editModel.description" :disabled="selectedRole.is_system" maxlength="100" />
            </div>
          </div>

          <div class="permissions-head">
            <h3>权限配置</h3>
            <span class="muted">已选 {{ editModel.permissionIds.length }} 项</span>
          </div>

          <n-checkbox-group v-model:value="editModel.permissionIds">
            <div class="permission-grid">
              <label
                v-for="permission in permissions"
                :key="permission.id"
                class="permission-item"
                :class="{ checked: editModel.permissionIds.includes(permission.id), locked: selectedRole.is_system || permission.code === '*' }"
              >
                <n-checkbox
                  :value="permission.id"
                  :disabled="selectedRole.is_system || permission.code === '*'"
                />
                <span>
                  <strong>{{ permission.name }}</strong>
                  <code>{{ permission.code }}</code>
                </span>
              </label>
            </div>
          </n-checkbox-group>
        </section>
        <section v-else class="admin-panel role-detail">
          <div class="empty-state">
            <strong>请选择一个角色</strong>
            <span>从左侧选择角色以查看和编辑权限。</span>
          </div>
        </section>
      </div>
    </n-spin>

    <n-modal v-model:show="createOpen" preset="card" :bordered="false" :style="{ width: 'min(640px, 94vw)' }" title="新建角色">
      <div class="modal-form">
        <div class="field-grid">
          <div>
            <label class="field-label">角色名称</label>
            <n-input v-model:value="createModel.name" placeholder="例如：内容编辑" maxlength="30" />
          </div>
          <div>
            <label class="field-label">角色描述（选填）</label>
            <n-input v-model:value="createModel.description" placeholder="这个角色负责什么" maxlength="100" />
          </div>
        </div>
        <div>
          <label class="field-label">选择权限</label>
          <n-checkbox-group v-model:value="createModel.permissionIds">
            <div class="permission-grid compact">
              <label v-for="permission in assignablePermissions" :key="permission.id" class="permission-item" :class="{ checked: createModel.permissionIds.includes(permission.id) }">
                <n-checkbox :value="permission.id" />
                <span>
                  <strong>{{ permission.name }}</strong>
                  <code>{{ permission.code }}</code>
                </span>
              </label>
            </div>
          </n-checkbox-group>
        </div>
      </div>
      <template #footer>
        <div class="modal-footer">
          <n-button @click="createOpen = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="createRole">创建角色</n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
.roles-layout {
  display: grid;
  grid-template-columns: 300px minmax(0, 1fr);
  gap: 20px;
  align-items: start;
}

.role-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.role-card {
  display: flex;
  align-items: flex-start;
  gap: 11px;
  width: 100%;
  padding: 12px;
  border: 1px solid transparent;
  border-radius: 13px;
  color: var(--text);
  background: transparent;
  cursor: pointer;
  text-align: left;
  transition: background 0.2s ease, border-color 0.2s ease;
}

.role-card:hover {
  background: var(--surface-soft);
}

.role-card.active {
  border-color: color-mix(in srgb, var(--accent) 55%, var(--line));
  background: var(--accent-soft);
}

.role-icon {
  display: inline-grid;
  flex: 0 0 auto;
  place-items: center;
  width: 37px;
  height: 37px;
  border-radius: 11px;
  color: var(--accent-strong);
  background: color-mix(in srgb, var(--accent) 18%, var(--surface));
}

.role-info {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  gap: 2px;
}

.role-info strong {
  font-size: 14px;
}

.role-info small {
  overflow: hidden;
  color: var(--muted);
  font-size: 11.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.role-meta {
  display: flex;
  align-items: center;
  gap: 4px;
  margin-top: 4px;
  color: var(--muted);
  font-size: 11px;
}

.role-meta em {
  padding: 1px 6px;
  margin-left: 4px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--surface);
  font-style: normal;
}

.detail-head {
  display: flex;
  justify-content: space-between;
  gap: 14px;
  flex-wrap: wrap;
  padding-bottom: 18px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--line);
}

.detail-head h2 {
  margin: 0 0 5px;
  font-family: var(--font-serif);
  font-size: 23px;
}

.detail-head p {
  margin: 0;
  color: var(--muted);
  font-size: 13px;
}

.detail-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.role-fields {
  display: grid;
  grid-template-columns: 1fr 1.5fr;
  gap: 14px;
  margin-bottom: 25px;
}

.field-label {
  display: block;
  margin-bottom: 6px;
  color: var(--text-soft);
  font-size: 12.5px;
  font-weight: 700;
}

.permissions-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 12px;
}

.permissions-head h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 800;
}

.permissions-head span {
  font-size: 12px;
}

.permission-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 9px;
}

.permission-grid.compact {
  max-height: 300px;
  overflow-y: auto;
  padding-right: 4px;
}

.permission-item {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--surface-soft);
  cursor: pointer;
  transition: border-color 0.2s ease, background 0.2s ease;
}

.permission-item.checked {
  border-color: color-mix(in srgb, var(--accent) 65%, var(--line));
  background: var(--accent-soft);
}

.permission-item.locked {
  cursor: default;
}

.permission-item > span {
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: 1px;
}

.permission-item strong {
  font-size: 13px;
  line-height: 1.45;
}

.permission-item code {
  color: var(--muted);
  font-family: var(--font-mono);
  font-size: 11px;
}

.modal-form {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 9px;
}

@media (max-width: 980px) {
  .roles-layout {
    grid-template-columns: 1fr;
  }

  .role-list {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 600px) {
  .role-list,
  .permission-grid,
  .role-fields,
  .field-grid {
    grid-template-columns: 1fr;
  }
}
</style>
