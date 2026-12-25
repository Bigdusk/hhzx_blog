<script setup lang="ts">
import { h, onMounted, reactive, ref } from 'vue'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import { AddOutline, CreateOutline } from '@vicons/ionicons5'
import { timelineApi } from '@/api'
import type { TimelineItem, TimelinePayload } from '@/types'
import { formatDateTime, localInputToIso, toLocalDateTimeInput } from '@/utils/format'
import { dialog, message } from '@/utils/feedback'

const loading = ref(false)
const saving = ref(false)
const timeline = ref<TimelineItem[]>([])
const modalOpen = ref(false)
const editingId = ref<number | null>(null)
const form = reactive({
  type: 'info' as TimelineItem['type'],
  title: '',
  content: '',
  time: '',
})

const typeOptions = [
  { label: '信息（蓝色）', value: 'info' },
  { label: '成功（绿色）', value: 'success' },
  { label: '提醒（黄色）', value: 'warning' },
  { label: '重要（红色）', value: 'error' },
]

const typeLabels: Record<string, string> = { info: '信息', success: '成功', warning: '提醒', error: '重要' }

async function loadTimeline() {
  loading.value = true
  try {
    timeline.value = await timelineApi.list()
  } finally {
    loading.value = false
  }
}

onMounted(loadTimeline)

function openCreate() {
  editingId.value = null
  form.type = 'info'
  form.title = ''
  form.content = ''
  form.time = toLocalDateTimeInput(new Date().toISOString())
  modalOpen.value = true
}

function openEdit(row: TimelineItem) {
  editingId.value = row.id
  form.type = row.type
  form.title = row.title
  form.content = row.content || ''
  form.time = toLocalDateTimeInput(row.time)
  modalOpen.value = true
}

async function saveTimeline() {
  if (!form.title.trim()) {
    message.warning('请填写标题')
    return
  }
  const payload: TimelinePayload = {
    type: form.type,
    title: form.title.trim(),
    content: form.content.trim() || null,
    time: localInputToIso(form.time),
  }
  saving.value = true
  try {
    if (editingId.value) {
      await timelineApi.update(editingId.value, payload)
      message.success('时间线记录已更新')
    } else {
      await timelineApi.create(payload)
      message.success('时间线记录已添加')
    }
    modalOpen.value = false
    await loadTimeline()
  } finally {
    saving.value = false
  }
}

function confirmDelete(row: TimelineItem) {
  dialog.warning({
    title: '删除时间线记录',
    content: `确定删除「${row.title}」吗？`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await timelineApi.remove(row.id)
        message.success('记录已删除')
        await loadTimeline()
      } catch {
        // Interceptor displays the error.
      }
    },
  })
}

const columns: DataTableColumns<TimelineItem> = [
  {
    title: '类型',
    key: 'type',
    width: 88,
    render(row) {
      return h(NTag, { size: 'small', bordered: false, type: row.type }, { default: () => typeLabels[row.type] || row.type })
    },
  },
  {
    title: '标题与内容',
    key: 'title',
    minWidth: 280,
    render(row) {
      return h('div', { class: 'timeline-cell' }, [
        h('strong', row.title),
        row.content ? h('small', row.content) : null,
      ])
    },
  },
  {
    title: '时间',
    key: 'time',
    width: 170,
    render(row) {
      return h('span', { class: 'muted' }, formatDateTime(row.time))
    },
  },
  {
    title: '操作',
    key: 'actions',
    width: 150,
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
        <h1>时间线管理</h1>
        <p>记录项目与生活中的重要节点，公开时间线页面和首页侧栏都会展示这里的内容。</p>
      </div>
      <n-button type="primary" @click="openCreate">
        <template #icon><n-icon :component="AddOutline" /></template>
        添加记录
      </n-button>
    </div>

    <section class="admin-panel">
      <n-data-table
        :loading="loading"
        :columns="columns"
        :data="timeline"
        :row-key="(row: TimelineItem) => row.id"
        :scroll-x="760"
        :bordered="false"
        :single-line="false"
      />
    </section>

    <n-modal v-model:show="modalOpen" preset="card" :bordered="false" :style="{ width: 'min(560px, 94vw)' }" :title="editingId ? '编辑时间线记录' : '添加时间线记录'">
      <div class="modal-form">
        <div>
          <label class="field-label">节点类型</label>
          <n-select v-model:value="form.type" :options="typeOptions" />
        </div>
        <div>
          <label class="field-label">标题</label>
          <n-input v-model:value="form.title" placeholder="发生了什么？" maxlength="80" show-count />
        </div>
        <div>
          <label class="field-label">补充内容（选填）</label>
          <n-input v-model:value="form.content" type="textarea" :autosize="{ minRows: 2, maxRows: 4 }" maxlength="300" show-count placeholder="写一点细节…" />
        </div>
        <div>
          <label class="field-label">时间</label>
          <n-date-picker
            v-model:formatted-value="form.time"
            type="datetime"
            value-format="yyyy-MM-dd'T'HH:mm:ss"
            clearable
            style="width: 100%"
          />
        </div>
      </div>
      <template #footer>
        <div class="modal-footer">
          <n-button @click="modalOpen = false">取消</n-button>
          <n-button type="primary" :loading="saving" @click="saveTimeline">
            <template #icon><n-icon :component="editingId ? CreateOutline : AddOutline" /></template>
            保存
          </n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
:deep(.timeline-cell) {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

:deep(.timeline-cell strong) {
  font-size: 14px;
}

:deep(.timeline-cell small) {
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.5;
}

.modal-form {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.field-label {
  display: block;
  margin-bottom: 6px;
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
