<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, type VNode } from 'vue'
import { useRouter } from 'vue-router'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import { SearchOutline } from '@vicons/ionicons5'
import { commentApi } from '@/api'
import type { AdminComment, PageData } from '@/types'
import { formatDateTime } from '@/utils/format'
import { dialog, message } from '@/utils/feedback'

const PAGE_SIZE = 10
const router = useRouter()
const loading = ref(false)
const data = ref<PageData<AdminComment>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const filters = reactive({ keyword: '', status: -1, page: 1 })
let loadGeneration = 0
const statusOptions = [
  { label: '全部状态', value: -1 },
  { label: '待审核', value: 0 },
  { label: '已通过', value: 1 },
  { label: '已驳回', value: 2 },
]

const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: data.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

async function loadComments() {
  const generation = ++loadGeneration
  loading.value = true
  const params = {
    page: filters.page,
    size: PAGE_SIZE,
    keyword: filters.keyword.trim() || undefined,
    status: filters.status === -1 ? undefined : filters.status,
  }
  try {
    const result = await commentApi.adminList(params)
    if (generation !== loadGeneration) return
    data.value = result
  } catch {
    // The HTTP interceptor displays the error; stale rejections are ignored by generation.
  } finally {
    if (generation === loadGeneration) loading.value = false
  }
}

onMounted(loadComments)

function search() {
  filters.page = 1
  loadComments()
}

function changePage(page: number) {
  filters.page = page
  loadComments()
}

async function approve(row: AdminComment) {
  await commentApi.approve(row.id)
  message.success('评论已通过审核')
  await loadComments()
}

async function reject(row: AdminComment) {
  await commentApi.reject(row.id)
  message.success('评论已驳回')
  await loadComments()
}

function confirmDelete(row: AdminComment) {
  dialog.warning({
    title: '彻底删除评论',
    content: `确定删除 ${row.author_name} 的这条评论吗？它下面的回复也会一并删除。`,
    positiveText: '确认删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      await commentApi.remove(row.id)
      message.success('评论已删除')
      if (data.value.items.length === 1 && filters.page > 1) filters.page -= 1
      await loadComments()
    },
  })
}

const columns: DataTableColumns<AdminComment> = [
  {
    title: '留言者',
    key: 'author_name',
    width: 145,
    render(row) {
      return h('div', { class: 'comment-author-cell' }, [h('strong', row.author_name), h('small', `QQ ${row.qq}`)])
    },
  },
  {
    title: '留言内容',
    key: 'content',
    minWidth: 250,
    render(row) {
      return h('div', { class: 'comment-content-cell' }, [h('p', row.content), row.parent_id ? h('small', '这是一条回复') : null])
    },
  },
  {
    title: '所属文章',
    key: 'article_title',
    minWidth: 180,
    render(row) {
      return h(
        NButton,
        { text: true, type: 'primary', onClick: () => router.push({ name: 'article', params: { id: row.article_id } }) },
        { default: () => `《${row.article_title}》` },
      )
    },
  },
  {
    title: '状态',
    key: 'status',
    width: 88,
    render(row) {
      const meta = row.status === 1 ? { label: '已通过', type: 'success' as const } : row.status === 2 ? { label: '已驳回', type: 'error' as const } : { label: '待审核', type: 'warning' as const }
      return h(NTag, { size: 'small', bordered: false, type: meta.type }, { default: () => meta.label })
    },
  },
  {
    title: '时间',
    key: 'created_at',
    width: 150,
    render(row) {
      return h('span', { class: 'muted' }, formatDateTime(row.created_at))
    },
  },
  {
    title: '操作',
    key: 'actions',
    width: 190,
    fixed: 'right',
    render(row) {
      const buttons: VNode[] = []
      if (row.status !== 1) buttons.push(h(NButton, { size: 'small', secondary: true, type: 'success', onClick: () => approve(row) }, { default: () => '通过' }))
      if (row.status !== 2) buttons.push(h(NButton, { size: 'small', secondary: true, type: 'warning', onClick: () => reject(row) }, { default: () => '驳回' }))
      buttons.push(h(NButton, { size: 'small', secondary: true, type: 'error', onClick: () => confirmDelete(row) }, { default: () => '删除' }))
      return h(NSpace, { size: 5, wrap: false }, { default: () => buttons })
    },
  },
]
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>评论管理</h1>
        <p>共 {{ data.total }} 条留言。可在站点设置开启「留言先审后发」，待审核的留言不会出现在前台。</p>
      </div>
    </div>

    <section class="admin-panel">
      <div class="toolbar-row filters-row">
        <n-input v-model:value="filters.keyword" placeholder="搜索留言内容或 QQ 号" clearable style="width: 280px" @keyup.enter="search">
          <template #prefix><n-icon :component="SearchOutline" /></template>
        </n-input>
        <n-select v-model:value="filters.status" :options="statusOptions" style="width: 140px" />
        <n-button type="primary" secondary @click="search">筛选</n-button>
      </div>

      <n-data-table
        remote
        :loading="loading"
        :columns="columns"
        :data="data.items"
        :pagination="pagination"
        :row-key="(row: AdminComment) => row.id"
        :scroll-x="1020"
        :bordered="false"
        :single-line="false"
        @update:page="changePage"
      />
    </section>
  </div>
</template>

<style scoped>
.filters-row { margin-bottom: 18px; }
:deep(.comment-author-cell) { display: flex; flex-direction: column; gap: 2px; }
:deep(.comment-author-cell strong) { font-size: 13.5px; }
:deep(.comment-author-cell small), :deep(.comment-content-cell small) { color: var(--muted); font-size: 11.5px; }
:deep(.comment-content-cell p) { display: -webkit-box; overflow: hidden; margin: 0 0 3px; line-height: 1.55; -webkit-box-orient: vertical; -webkit-line-clamp: 2; }
</style>
