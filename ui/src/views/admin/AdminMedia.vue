<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { CloudUploadOutline, CopyOutline, RefreshOutline, SearchOutline, TrashOutline } from '@vicons/ionicons5'
import { fileApi, mediaApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import type { MediaItem, PageData } from '@/types'
import { formatDateTime, safeHttpUrl } from '@/utils/format'
import { dialog, message } from '@/utils/feedback'

const PAGE_SIZE = 24
const auth = useAuthStore()
const loading = ref(false)
const uploading = ref(false)
const cleaning = ref(false)
const fileInput = ref<HTMLInputElement | null>(null)
const data = ref<PageData<MediaItem>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const filters = reactive({ keyword: '', page: 1 })
const canManageOrphans = computed(() => auth.hasPermission('media:manage'))

const pagination = computed(() => ({
  page: filters.page,
  pageSize: PAGE_SIZE,
  itemCount: data.value.total,
  showSizePicker: false,
  pageSlot: 5,
}))

async function loadMedia() {
  loading.value = true
  try {
    data.value = await mediaApi.list({ page: filters.page, size: PAGE_SIZE, keyword: filters.keyword.trim() || undefined })
  } finally {
    loading.value = false
  }
}

onMounted(loadMedia)

function search() {
  filters.page = 1
  loadMedia()
}

function changePage(page: number) {
  filters.page = page
  loadMedia()
}

async function onFilesSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const files = Array.from(input.files || [])
  if (!files.length) return
  uploading.value = true
  try {
    for (const file of files) {
      const result = await fileApi.upload(file)
      message.success(`${result.name} 已压缩为 ${result.width}×${result.height}，${(result.size / 1024).toFixed(0)} KB`)
    }
    filters.page = 1
    await loadMedia()
  } finally {
    uploading.value = false
    input.value = ''
  }
}

async function copyUrl(item: MediaItem) {
  try {
    await navigator.clipboard.writeText(item.url)
    message.success('图片地址已复制')
  } catch {
    message.warning(`复制失败：${item.url}`)
  }
}

function removeMedia(item: MediaItem) {
  dialog.warning({
    title: '删除图片',
    content: `确定删除「${item.original_name}」吗？仍被文章或站点设置引用的图片会被拒绝删除。`,
    positiveText: '删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      await mediaApi.remove(item.id)
      message.success('图片已删除')
      if (data.value.items.length === 1 && filters.page > 1) filters.page -= 1
      await loadMedia()
    },
  })
}

async function scanAndCleanup() {
  if (!canManageOrphans.value || cleaning.value) return
  cleaning.value = true
  try {
    const orphans = await mediaApi.orphans()
    if (!orphans.count) {
      message.success('没有发现未被引用的图片，媒体库很干净')
      return
    }
    dialog.warning({
      title: '清理孤立图片',
      content: `发现 ${orphans.count} 张未被任何文章、头像或站点设置引用的图片，共占用 ${(orphans.total_bytes / 1024).toFixed(1)} KB。确定永久删除它们吗？`,
      positiveText: '清理',
      negativeText: '取消',
      onPositiveClick: async () => {
        const result = await mediaApi.cleanup()
        message.success(`已清理 ${result.deleted_count} 张图片，释放 ${(result.freed_bytes / 1024).toFixed(1)} KB`)
        await loadMedia()
      },
    })
  } finally {
    cleaning.value = false
  }
}

function sizeLabel(bytes: number): string {
  return bytes >= 1024 * 1024 ? `${(bytes / 1024 / 1024).toFixed(2)} MB` : `${(bytes / 1024).toFixed(0)} KB`
}
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>媒体库</h1>
        <p>共 {{ data.total }} 张图片。上传时自动校验、压缩（最长边 2560px）并生成 480px 缩略图。</p>
      </div>
      <div class="head-actions">
        <input ref="fileInput" type="file" accept="image/jpeg,image/png,image/gif,image/webp" multiple hidden @change="onFilesSelected" />
        <n-button v-if="canManageOrphans" secondary :loading="cleaning" @click="scanAndCleanup">
          <template #icon><n-icon :component="RefreshOutline" /></template>
          清理孤立图片
        </n-button>
        <n-button type="primary" :loading="uploading" @click="fileInput?.click()">
          <template #icon><n-icon :component="CloudUploadOutline" /></template>
          上传图片
        </n-button>
      </div>
    </div>

    <section class="admin-panel">
      <div class="toolbar-row filters-row">
        <n-input v-model:value="filters.keyword" placeholder="按文件名搜索" clearable style="width: 280px" @keyup.enter="search">
          <template #prefix><n-icon :component="SearchOutline" /></template>
        </n-input>
        <n-button type="primary" secondary @click="search">搜索</n-button>
      </div>

      <n-spin :show="loading">
        <div v-if="data.items.length" class="media-grid">
          <article v-for="item in data.items" :key="item.id" class="media-card">
            <div class="media-preview">
              <img :src="safeHttpUrl(item.thumbnail_url) || item.url" :alt="item.original_name" loading="lazy" />
            </div>
            <div class="media-info">
              <strong :title="item.original_name">{{ item.original_name }}</strong>
              <span>{{ item.width }} × {{ item.height }} · {{ sizeLabel(item.size_bytes) }}</span>
              <small>{{ formatDateTime(item.created_at) }}</small>
            </div>
            <div class="media-actions">
              <n-button size="tiny" secondary @click="copyUrl(item)">
                <template #icon><n-icon :component="CopyOutline" /></template>复制地址
              </n-button>
              <n-button size="tiny" secondary type="error" @click="removeMedia(item)">
                <template #icon><n-icon :component="TrashOutline" /></template>删除
              </n-button>
            </div>
          </article>
        </div>
        <div v-else-if="!loading" class="empty-state">
          <strong>媒体库还是空的</strong>
          <span>{{ canManageOrphans ? '上传图片后可以在这里复制地址、复用或清理未被引用的文件。' : '上传图片后可以在这里复制地址或复用。' }}</span>
        </div>
      </n-spin>

      <div v-if="data.total > PAGE_SIZE" class="pagination-row">
        <n-pagination :page="filters.page" :page-count="Math.ceil(data.total / PAGE_SIZE)" round @update:page="changePage" />
      </div>
    </section>
  </div>
</template>

<style scoped>
.head-actions { display: flex; align-items: center; gap: 9px; flex-wrap: wrap; }
.filters-row { margin-bottom: 18px; }
.media-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 15px; }
.media-card { overflow: hidden; border: 1px solid var(--line); border-radius: 14px; background: var(--surface-soft); transition: transform 0.2s ease, border-color 0.2s ease; }
.media-card:hover { border-color: var(--accent); transform: translateY(-2px); }
.media-preview { display: grid; place-items: center; aspect-ratio: 16 / 9; overflow: hidden; background: var(--bg-deep); }
.media-preview img { width: 100%; height: 100%; object-fit: cover; }
.media-info { display: flex; flex-direction: column; gap: 2px; padding: 10px 11px 7px; }
.media-info strong { overflow: hidden; font-size: 13px; text-overflow: ellipsis; white-space: nowrap; }
.media-info span { color: var(--muted); font-size: 11.5px; }
.media-info small { color: var(--muted); font-size: 10.5px; }
.media-actions { display: flex; gap: 6px; padding: 4px 10px 11px; }
</style>
