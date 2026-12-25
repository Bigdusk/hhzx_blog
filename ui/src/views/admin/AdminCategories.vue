<script setup lang="ts">
import { h, onMounted, reactive, ref } from 'vue'
import { NButton, NSpace, type DataTableColumns } from 'naive-ui'
import { AddOutline, CreateOutline, TrashOutline } from '@vicons/ionicons5'
import { categoryApi } from '@/api'
import type { CategoryItem } from '@/types'
import { dialog, message } from '@/utils/feedback'

const loading = ref(false)
const saving = ref(false)
const categories = ref<CategoryItem[]>([])
const modalOpen = ref(false)
const editingId = ref<number | null>(null)
const form = reactive({ name: '', icon: '' })

async function loadCategories() {
  loading.value = true
  try {
    categories.value = await categoryApi.list()
  } finally {
    loading.value = false
  }
}

onMounted(loadCategories)

function openCreate() {
  editingId.value = null
  form.name = ''
  form.icon = ''
  modalOpen.value = true
}

function openEdit(row: CategoryItem) {
  editingId.value = row.id
  form.name = row.name
  form.icon = row.icon || ''
  modalOpen.value = true
}

async function saveCategory() {
  if (!form.name.trim()) {
    message.warning('请填写分类名称')
    return
  }
  saving.value = true
  try {
    const payload = { name: form.name.trim(), icon: form.icon.trim() || null }
    if (editingId.value) {
      await categoryApi.update(editingId.value, payload)
      message.success('分类已更新')
    } else {
      await categoryApi.create(payload)
      message.success('分类已创建')
    }
    modalOpen.value = false
    await loadCategories()
  } finally {
    saving.value = false
  }
}

function confirmDelete(row: CategoryItem) {
  dialog.warning({
    title: '删除分类',
    content: `确定删除分类「${row.name}」吗？如果分类下仍有文章，需要先移动或删除这些文章。`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await categoryApi.remove(row.id)
        message.success('分类已删除')
        await loadCategories()
      } catch {
        // Interceptor already shows the reason.
      }
    },
  })
}

const columns: DataTableColumns<CategoryItem> = [
  {
    title: '图标',
    key: 'icon',
    width: 86,
    render(row) {
      return h('span', { class: 'category-icon-cell' }, row.icon || '◇')
    },
  },
  { title: '分类名称', key: 'name' },
  {
    title: '公开文章',
    key: 'article_count',
    render(row) {
      return h('span', { class: 'muted' }, `${row.article_count} 篇`)
    },
  },
  {
    title: '操作',
    key: 'actions',
    width: 160,
    render(row) {
      return h(
        NSpace,
        { size: 6 },
        {
          default: () => [
            h(NButton, { size: 'small', secondary: true, type: 'primary', onClick: () => openEdit(row) }, { default: () => '编辑' }),
            h(NButton, { size: 'small', secondary: true, type: 'error', onClick: () => confirmDelete(row) }, { default: () => '删除' }),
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
        <h1>分类管理</h1>
        <p>用清晰的主题给文章分组。分类图标可以填写一个 emoji 或短字符。</p>
      </div>
      <n-button type="primary" @click="openCreate">
        <template #icon><n-icon :component="AddOutline" /></template>
        新建分类
      </n-button>
    </div>

    <section class="admin-panel">
      <n-data-table
        :loading="loading"
        :columns="columns"
        :data="categories"
        :row-key="(row: CategoryItem) => row.id"
        :bordered="false"
        :single-line="false"
      />
    </section>

    <n-modal v-model:show="modalOpen" preset="card" :bordered="false" :style="{ width: 'min(520px, 92vw)' }" :title="editingId ? '编辑分类' : '新建分类'">
      <div class="modal-form">
        <div>
          <label class="field-label">分类名称</label>
          <n-input v-model:value="form.name" placeholder="例如：技术笔记" maxlength="30" show-count @keyup.enter="saveCategory" />
        </div>
        <div>
          <label class="field-label">分类图标（选填）</label>
          <n-input v-model:value="form.icon" placeholder="例如：⌨️ 或 🌱" maxlength="40" />
        </div>
      </div>
      <template #footer>
        <div class="modal-footer">
          <n-button @click="modalOpen = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="saveCategory">
            <template #icon><n-icon :component="editingId ? CreateOutline : AddOutline" /></template>
            保存
          </n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
.category-icon-cell {
  display: inline-grid;
  place-items: center;
  width: 36px;
  height: 36px;
  border-radius: 10px;
  background: var(--surface-soft);
  font-size: 18px;
}

.modal-form {
  display: flex;
  flex-direction: column;
  gap: 17px;
}

.field-label {
  display: block;
  margin-bottom: 7px;
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 700;
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 9px;
}
</style>
