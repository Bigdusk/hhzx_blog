<script setup lang="ts">
import { h, onMounted, reactive, ref } from 'vue'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import { AddOutline, CreateOutline } from '@vicons/ionicons5'
import { tagApi } from '@/api'
import type { TagItem } from '@/types'
import { dialog, message } from '@/utils/feedback'

const loading = ref(false)
const saving = ref(false)
const tags = ref<TagItem[]>([])
const modalOpen = ref(false)
const editingId = ref<number | null>(null)
const form = reactive({ name: '' })

async function loadTags() {
  loading.value = true
  try {
    tags.value = await tagApi.list()
  } finally {
    loading.value = false
  }
}

onMounted(loadTags)

function openCreate() {
  editingId.value = null
  form.name = ''
  modalOpen.value = true
}

function openEdit(row: TagItem) {
  editingId.value = row.id
  form.name = row.name
  modalOpen.value = true
}

async function saveTag() {
  const name = form.name.trim().replace(/^#/, '')
  if (!name) {
    message.warning('请填写标签名称')
    return
  }
  saving.value = true
  try {
    if (editingId.value) {
      await tagApi.update(editingId.value, { name })
      message.success('标签已更新')
    } else {
      await tagApi.create({ name })
      message.success('标签已创建')
    }
    modalOpen.value = false
    await loadTags()
  } finally {
    saving.value = false
  }
}

function confirmDelete(row: TagItem) {
  dialog.warning({
    title: '删除标签',
    content: `确定删除标签「${row.name}」吗？它会从所有关联文章中移除，文章本身不会被删除。`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await tagApi.remove(row.id)
        message.success('标签已删除')
        await loadTags()
      } catch {
        // Interceptor handles errors.
      }
    },
  })
}

const columns: DataTableColumns<TagItem> = [
  {
    title: '标签',
    key: 'name',
    render(row) {
      return h(NTag, { type: 'warning', bordered: false }, { default: () => `# ${row.name}` })
    },
  },
  {
    title: '公开文章数',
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
            h(NButton, { size: 'small', secondary: true, type: 'primary', onClick: () => openEdit(row) }, { default: () => '重命名' }),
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
        <h1>标签管理</h1>
        <p>标签用于跨分类串联文章。重命名或删除标签会同步更新文章中的标签展示。</p>
      </div>
      <n-button type="primary" @click="openCreate">
        <template #icon><n-icon :component="AddOutline" /></template>
        新建标签
      </n-button>
    </div>

    <section class="admin-panel">
      <n-data-table
        :loading="loading"
        :columns="columns"
        :data="tags"
        :row-key="(row: TagItem) => row.id"
        :bordered="false"
        :single-line="false"
      />
    </section>

    <n-modal v-model:show="modalOpen" preset="card" :bordered="false" :style="{ width: 'min(460px, 92vw)' }" :title="editingId ? '重命名标签' : '新建标签'">
      <label class="field-label">标签名称</label>
      <n-input v-model:value="form.name" placeholder="例如：Rust" maxlength="20" show-count @keyup.enter="saveTag" />
      <template #footer>
        <div class="modal-footer">
          <n-button @click="modalOpen = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="saveTag">
            <template #icon><n-icon :component="editingId ? CreateOutline : AddOutline" /></template>
            保存
          </n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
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
