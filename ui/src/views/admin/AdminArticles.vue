<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui'
import { AddOutline, SearchOutline } from '@vicons/ionicons5'
import { articleApi } from '@/api'
import type { ArticleCard, PageData } from '@/types'
import { formatCount, formatDateTime } from '@/utils/format'
import { dialog, message } from '@/utils/feedback'

const PAGE_SIZE = 10
const router = useRouter()
const loading = ref(false)
const viewMode = ref<'active' | 'trash'>('active')
const data = ref<PageData<ArticleCard>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const filters = reactive({ keyword: '', status: -1, page: 1 })
let loadGeneration = 0

const statusOptions = [
  { label: '全部状态', value: -1 },
  { label: '已发布', value: 1 },
  { label: '草稿', value: 0 },
  { label: '定时发布', value: 2 },
]

const statusMeta: Record<number, { label: string; type: 'success' | 'warning' | 'info' }> = {
  0: { label: '草稿', type: 'warning' },
  1: { label: '已发布', type: 'success' },
  2: { label: '定时发布', type: 'info' },
}

const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: data.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

async function loadArticles() {
  const generation = ++loadGeneration
  loading.value = true
  const params = {
    page: filters.page,
    size: PAGE_SIZE,
    keyword: filters.keyword.trim() || undefined,
  }
  const mode = viewMode.value
  const status = filters.status === -1 ? undefined : filters.status
  try {
    const result =
      mode === 'trash'
        ? await articleApi.trash(params)
        : await articleApi.adminList({ ...params, status })
    if (generation !== loadGeneration) return
    data.value = result
  } catch {
    // The HTTP interceptor displays the error; stale rejections are ignored by generation.
  } finally {
    if (generation === loadGeneration) loading.value = false
  }
}

onMounted(loadArticles)
watch(viewMode, () => {
  filters.page = 1
  filters.keyword = ''
  loadArticles()
})

function search() {
  filters.page = 1
  loadArticles()
}

function changePage(page: number) {
  filters.page = page
  loadArticles()
}

function confirmDelete(row: ArticleCard) {
  dialog.warning({
    title: '移入回收站',
    content: `确定将《${row.title}》移入回收站吗？文章会从博客隐藏，之后可在回收站恢复或彻底删除。`,
    positiveText: '移入回收站',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await articleApi.remove(row.id)
        message.success('已移入回收站')
        if (data.value.items.length === 1 && filters.page > 1) filters.page -= 1
        await loadArticles()
      } catch {
        // HTTP interceptor displays the error.
      }
    },
  })
}

function restoreArticle(row: ArticleCard) {
  dialog.info({
    title: '恢复文章',
    content: `恢复《${row.title}》？恢复后会作为草稿出现在文章列表中，确认内容后再发布。`,
    positiveText: '恢复',
    negativeText: '取消',
    onPositiveClick: async () => {
      await articleApi.restore(row.id)
      message.success('文章已恢复为草稿')
      await loadArticles()
    },
  })
}

function purgeArticle(row: ArticleCard) {
  dialog.error({
    title: '彻底删除',
    content: `确定彻底删除《${row.title}》吗？文章、评论、点赞和版本历史都会永久删除，此操作不可恢复。`,
    positiveText: '彻底删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      await articleApi.purge(row.id)
      message.success('文章已彻底删除')
      if (data.value.items.length === 1 && filters.page > 1) filters.page -= 1
      await loadArticles()
    },
  })
}

const columns = computed<DataTableColumns<ArticleCard>>(() => [
  {
    title: '文章',
    key: 'title',
    minWidth: 260,
    render(row) {
      return h('div', { class: 'article-title-cell' }, [
        h('strong', row.title),
        h('span', { class: 'article-subline' }, `${row.category_name} · ${row.author_name} · /${row.slug}`),
      ])
    },
  },
  {
    title: '标签',
    key: 'tags',
    minWidth: 150,
    render(row) {
      if (!row.tags.length) return h('span', { class: 'muted' }, '—')
      return h(
        NSpace,
        { size: 5, wrap: true },
        { default: () => row.tags.map((tag) => h(NTag, { size: 'small', bordered: false, type: 'warning' }, { default: () => `#${tag.name}` })) },
      )
    },
  },
  {
    title: viewMode.value === 'trash' ? '删除时间' : '状态',
    key: 'status',
    width: 150,
    render(row) {
      if (viewMode.value === 'trash') return h('span', { class: 'muted' }, formatDateTime(row.deleted_at))
      if (row.status === 2 && row.publish_time) {
        return h('div', { class: 'status-cell' }, [
          h(NTag, { size: 'small', bordered: false, type: 'info' }, { default: () => '定时发布' }),
          h('small', formatDateTime(row.publish_time)),
        ])
      }
      const meta = statusMeta[row.status] || statusMeta[0]
      return h(NTag, { size: 'small', bordered: false, type: meta.type }, { default: () => meta.label })
    },
  },
  {
    title: '数据',
    key: 'stats',
    width: 130,
    render(row) {
      return h('span', { class: 'muted stat-cell' }, `${formatCount(row.views)} 浏览 · ${formatCount(row.likes)} 喜欢`)
    },
  },
  {
    title: '最近更新',
    key: 'update_time',
    width: 158,
    render(row) {
      return h('span', { class: 'muted' }, formatDateTime(row.update_time))
    },
  },
  {
    title: '操作',
    key: 'actions',
    width: viewMode.value === 'trash' ? 175 : 140,
    fixed: 'right',
    render(row) {
      if (viewMode.value === 'trash') {
        return h(
          NSpace,
          { size: 6, wrap: false },
          {
            default: () => [
              h(NButton, { size: 'small', secondary: true, type: 'primary', onClick: () => restoreArticle(row) }, { default: () => '恢复' }),
              h(NButton, { size: 'small', secondary: true, type: 'error', onClick: () => purgeArticle(row) }, { default: () => '彻底删除' }),
            ],
          },
        )
      }
      return h(
        NSpace,
        { size: 6, wrap: false },
        {
          default: () => [
            h(NButton, { size: 'small', secondary: true, type: 'primary', onClick: () => router.push(`/admin/articles/${row.id}/edit`) }, { default: () => '编辑' }),
            h(NButton, { size: 'small', secondary: true, type: 'error', onClick: () => confirmDelete(row) }, { default: () => '删除' }),
          ],
        },
      )
    },
  },
])
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>文章管理</h1>
        <p>{{ viewMode === 'trash' ? '回收站中的文章不会公开展示，可随时恢复或彻底删除。' : `共 ${data.total} 篇文章。草稿仅自己和管理员可见，定时文章会到点自动发布。` }}</p>
      </div>
      <n-button type="primary" size="large" @click="router.push('/admin/articles/new')">
        <template #icon><n-icon :component="AddOutline" /></template>
        写新文章
      </n-button>
    </div>

    <section class="admin-panel">
      <n-tabs v-model:value="viewMode" type="segment" style="max-width: 280px; margin-bottom: 18px">
        <n-tab name="active">全部文章</n-tab>
        <n-tab name="trash">回收站</n-tab>
      </n-tabs>

      <div class="toolbar-row filters-row">
        <n-input
          v-model:value="filters.keyword"
          :placeholder="viewMode === 'trash' ? '在回收站按标题搜索' : '按标题或 slug 搜索'"
          clearable
          style="width: 260px"
          @keyup.enter="search"
        >
          <template #prefix><n-icon :component="SearchOutline" /></template>
        </n-input>
        <n-select v-if="viewMode === 'active'" v-model:value="filters.status" :options="statusOptions" style="width: 145px" />
        <n-button type="primary" secondary @click="search">筛选</n-button>
      </div>

      <n-data-table
        remote
        :loading="loading"
        :columns="columns"
        :data="data.items"
        :pagination="pagination"
        :row-key="(row: ArticleCard) => row.id"
        :scroll-x="1000"
        :bordered="false"
        :single-line="false"
        @update:page="changePage"
      />
    </section>
  </div>
</template>

<style scoped>
.filters-row { margin-bottom: 18px; }
:deep(.article-title-cell) { display: flex; flex-direction: column; gap: 3px; }
:deep(.article-title-cell strong) { font-size: 14px; line-height: 1.5; }
:deep(.article-subline) { color: var(--muted); font-size: 12px; }
:deep(.stat-cell) { font-size: 12px; }
:deep(.status-cell) { display: flex; flex-direction: column; gap: 3px; align-items: flex-start; }
:deep(.status-cell small) { color: var(--muted); font-size: 10.5px; }
</style>
