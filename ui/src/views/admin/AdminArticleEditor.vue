<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { MdEditor, type ToolbarNames, type UploadImgEvent } from 'md-editor-v3'
import 'md-editor-v3/lib/style.css'
import {
  ArrowBackOutline,
  CloudUploadOutline,
  CopyOutline,
  EyeOutline,
  ImageOutline,
  SaveOutline,
  TimeOutline,
} from '@vicons/ionicons5'
import { articleApi, categoryApi, fileApi } from '@/api'
import { useAppStore } from '@/stores/app'
import type { ArticleDetail, ArticlePayload, CategoryItem, RevisionDetail, RevisionMeta } from '@/types'
import { estimateReadingMinutes, formatDateTime, localInputToIso, safeHttpUrl, stripMarkdown, toLocalDateTimeInput } from '@/utils/format'
import { dialog, message } from '@/utils/feedback'

const route = useRoute()
const router = useRouter()
const appStore = useAppStore()

const isEdit = computed(() => Boolean(route.params.id))
const loading = ref(true)
const saving = ref(false)
const coverUploading = ref(false)
const ogUploading = ref(false)
const categories = ref<CategoryItem[]>([])
const coverInput = ref<HTMLInputElement | null>(null)
const ogInput = ref<HTMLInputElement | null>(null)
const previewToken = ref('')
const autosaveAt = ref('')
const restoredFromLocal = ref(false)
const historyOpen = ref(false)
const historyLoading = ref(false)
const revisions = ref<RevisionMeta[]>([])
const viewingRevision = ref<RevisionDetail | null>(null)
const restoringRevision = ref(false)
let autosaveTimer: number | undefined
let loadGeneration = 0
let autosavedInThisLoad = false
let restoredSavedAt = ''

const form = reactive({
  title: '',
  slug: '',
  category_id: null as number | null,
  markdown: '',
  cover: null as string | null,
  tags: [] as string[],
  status: 0,
  scheduled_time: '',
  seo_title: '',
  seo_description: '',
  seo_keywords: '',
  og_image: '',
  canonical_url: '',
})

function formSnapshot(): string {
  return JSON.stringify({ ...form, tags: [...form.tags] })
}

const cleanSnapshot = ref(formSnapshot())
const isDirty = computed(() => formSnapshot() !== cleanSnapshot.value)
const autosaveKey = computed(() => `hhzx_blog_autosave_${isEdit.value ? route.params.id : 'new'}`)

function clearAutosaveTimer() {
  if (autosaveTimer !== undefined) {
    window.clearTimeout(autosaveTimer)
    autosaveTimer = undefined
  }
}

function markClean() {
  clearAutosaveTimer()
  cleanSnapshot.value = formSnapshot()
}

function writeLocalDraft(key: string, snapshot: string, savedAt: string) {
  localStorage.setItem(key, JSON.stringify({ savedAt, form: JSON.parse(snapshot) }))
}

const toolbars: ToolbarNames[] = [
  'bold', 'underline', 'italic', '-', 'title', 'strikeThrough', 'quote', 'unorderedList', 'orderedList', 'task', '-',
  'codeRow', 'code', 'link', 'image', 'table', 'mermaid', 'katex', '=', 'preview', 'htmlPreview', 'catalog', 'fullscreen',
]

const wordCount = computed(() => stripMarkdown(form.markdown).length)
const readingMinutes = computed(() => estimateReadingMinutes(form.markdown))
const coverPreview = computed(() => safeHttpUrl(form.cover))
const ogPreview = computed(() => safeHttpUrl(form.og_image))
const previewUrl = computed(() => (previewToken.value ? `${window.location.origin}/preview/${previewToken.value}` : ''))
const publicUrlPreview = computed(() => `${window.location.origin}/article/${form.slug.trim() || '自动生成'}`)
const saveLabel = computed(() => (form.status === 1 ? '保存并发布' : form.status === 2 ? '保存定时发布' : '保存草稿'))

function applyArticle(article: ArticleDetail) {
  form.title = article.title
  form.slug = article.slug
  form.category_id = article.category_id ?? (categories.value[0]?.id ?? null)
  form.markdown = article.markdown
  form.cover = article.cover
  form.tags = article.tags.map((tag) => tag.name)
  form.status = article.status
  form.scheduled_time = article.status === 2 ? toLocalDateTimeInput(article.publish_time) : ''
  form.seo_title = article.seo_title || ''
  form.seo_description = article.seo_description || ''
  form.seo_keywords = article.seo_keywords || ''
  form.og_image = article.og_image || ''
  form.canonical_url = article.canonical_url || ''
  previewToken.value = article.preview_token || ''
}

function resetNewForm() {
  form.title = ''
  form.slug = ''
  form.category_id = categories.value[0]?.id ?? null
  form.markdown = ''
  form.cover = null
  form.tags = []
  form.status = 0
  form.scheduled_time = ''
  form.seo_title = ''
  form.seo_description = ''
  form.seo_keywords = ''
  form.og_image = ''
  form.canonical_url = ''
  previewToken.value = ''
}

async function loadFromServer(allowLocalRestore = true) {
  const generation = ++loadGeneration
  const targetId = isEdit.value ? Number(route.params.id) : null
  const key = autosaveKey.value
  clearAutosaveTimer()
  autosavedInThisLoad = false
  restoredSavedAt = ''
  loading.value = true
  restoredFromLocal.value = false
  autosaveAt.value = ''
  historyOpen.value = false
  viewingRevision.value = null
  if (!targetId) resetNewForm()
  try {
    const categoryList = await categoryApi.list()
    if (generation !== loadGeneration) return
    categories.value = categoryList
    let serverUpdatedAt = 0
    if (targetId) {
      const article = await articleApi.adminGet(targetId)
      if (generation !== loadGeneration) return
      applyArticle(article)
      serverUpdatedAt = article.update_time ? Date.parse(article.update_time) : 0
    } else {
      resetNewForm()
    }
    const serverSnapshot = formSnapshot()
    if (allowLocalRestore) {
      const raw = localStorage.getItem(key)
      if (raw) {
        try {
          const local = JSON.parse(raw) as { savedAt?: string; form?: Partial<typeof form> }
          const savedAt = local.savedAt ? Date.parse(local.savedAt) : 0
          if (local.form && savedAt > serverUpdatedAt) {
            const localForm = local.form
            Object.assign(form, {
              ...localForm,
              tags: Array.isArray(localForm.tags) ? [...localForm.tags] : form.tags,
            })
            if (formSnapshot() !== serverSnapshot) {
              restoredFromLocal.value = true
              autosaveAt.value = formatDateTime(local.savedAt)
              restoredSavedAt = local.savedAt || ''
            } else {
              // Old versions could persist an untouched form; never prompt to restore a no-op draft.
              localStorage.removeItem(key)
            }
          }
        } catch {
          localStorage.removeItem(key)
        }
      }
    }
    markClean()
  } catch {
    if (generation !== loadGeneration) return
    if (targetId) {
      void Promise.resolve(router.replace('/admin/articles')).catch(() => undefined)
    } else {
      markClean()
    }
  } finally {
    if (generation === loadGeneration) loading.value = false
  }
}

onMounted(() => {
  void loadFromServer()
})
onBeforeUnmount(() => {
  clearAutosaveTimer()
  loadGeneration += 1
})
watch(
  () => route.params.id,
  (value, previous) => {
    if (value === previous) return
    clearAutosaveTimer()
    if (!value) {
      // The editor can be reused across routes in hosts that do not key RouterView.
      // Clear immediately even before categories/local drafts finish loading.
      loadGeneration += 1
      resetNewForm()
      restoredFromLocal.value = false
      autosaveAt.value = ''
      restoredSavedAt = ''
      autosavedInThisLoad = false
      historyOpen.value = false
      viewingRevision.value = null
      revisions.value = []
      markClean()
      void loadFromServer(true)
      return
    }
    void loadFromServer(false)
  },
)

watch(
  form,
  () => {
    if (loading.value) return
    clearAutosaveTimer()
    const snapshot = formSnapshot()
    const key = autosaveKey.value
    if (snapshot === cleanSnapshot.value) {
      if (autosavedInThisLoad) {
        if (restoredFromLocal.value) {
          // Keep the restored local baseline instead of leaving a more recent edited draft behind.
          writeLocalDraft(key, snapshot, restoredSavedAt || new Date().toISOString())
        } else {
          localStorage.removeItem(key)
          autosaveAt.value = ''
        }
        autosavedInThisLoad = false
      }
      return
    }
    autosaveTimer = window.setTimeout(() => {
      autosaveTimer = undefined
      if (loading.value || key !== autosaveKey.value) return
      const currentSnapshot = formSnapshot()
      if (currentSnapshot === cleanSnapshot.value) return
      const savedAt = new Date().toISOString()
      writeLocalDraft(key, currentSnapshot, savedAt)
      autosavedInThisLoad = true
      autosaveAt.value = formatDateTime(savedAt)
    }, 700)
  },
  { deep: true },
)

async function discardLocalDraft() {
  if (loading.value) return
  clearAutosaveTimer()
  localStorage.removeItem(autosaveKey.value)
  restoredFromLocal.value = false
  autosaveAt.value = ''
  restoredSavedAt = ''
  autosavedInThisLoad = false
  await loadFromServer(false)
}

const onUploadImg: UploadImgEvent = (files, callback) => {
  void (async () => {
    try {
      const results = await Promise.all(files.map((file) => fileApi.upload(file)))
      callback(results.map((item) => item.url))
      message.success('图片已压缩并上传')
    } catch {
      callback([])
    }
  })()
}

async function onCoverSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  coverUploading.value = true
  try {
    const result = await fileApi.upload(file)
    form.cover = result.url
    message.success('封面上传成功')
  } finally {
    coverUploading.value = false
    input.value = ''
  }
}

async function onOgSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  ogUploading.value = true
  try {
    const result = await fileApi.upload(file)
    form.og_image = result.url
    message.success('分享图上传成功')
  } finally {
    ogUploading.value = false
    input.value = ''
  }
}

function chooseCover() {
  coverInput.value?.click()
}

async function copyPreviewLink() {
  if (!previewUrl.value) {
    message.info('请先保存草稿，系统会生成预览链接')
    return
  }
  try {
    await navigator.clipboard.writeText(previewUrl.value)
    message.success('草稿预览链接已复制')
  } catch {
    message.warning('复制失败，请手动复制：' + previewUrl.value)
  }
}

async function openHistory() {
  if (!isEdit.value) {
    message.info('保存文章后才能查看历史版本')
    return
  }
  historyOpen.value = true
  viewingRevision.value = null
  historyLoading.value = true
  try {
    revisions.value = await articleApi.revisions(Number(route.params.id))
  } finally {
    historyLoading.value = false
  }
}

async function viewRevision(id: number) {
  historyLoading.value = true
  try {
    viewingRevision.value = await articleApi.revision(Number(route.params.id), id)
  } finally {
    historyLoading.value = false
  }
}

function restoreRevision(revision: RevisionDetail) {
  if (!isEdit.value || restoringRevision.value) return
  const articleId = Number(route.params.id)
  const key = autosaveKey.value
  const hasUnsavedChanges = isDirty.value || restoredFromLocal.value
  dialog.warning({
    title: '恢复到历史版本',
    content: hasUnsavedChanges
      ? `当前有尚未保存的修改。恢复「${revision.title}」后，这些修改和本地自动保存草稿都会丢失，且无法撤销。确定继续吗？`
      : `确定恢复「${revision.title}」这个版本吗？当前服务器内容会先保存为一个新的历史版本，不会丢失。`,
    positiveText: '确认恢复',
    negativeText: '取消',
    onPositiveClick: async () => {
      if (restoringRevision.value) return
      restoringRevision.value = true
      try {
        const restored = await articleApi.restoreRevision(articleId, revision.id)
        localStorage.removeItem(key)
        if (Number(route.params.id) !== articleId) return
        clearAutosaveTimer()
        applyArticle(restored)
        historyOpen.value = false
        viewingRevision.value = null
        restoredFromLocal.value = false
        autosaveAt.value = ''
        restoredSavedAt = ''
        autosavedInThisLoad = false
        markClean()
        message.success('已恢复到所选历史版本')
      } finally {
        restoringRevision.value = false
      }
    },
  })
}

async function saveArticle() {
  if (saving.value) return
  if (!form.title.trim()) {
    message.warning('请填写文章标题')
    return
  }
  if (!form.category_id) {
    message.warning('请选择文章分类')
    return
  }
  if (!form.markdown.trim()) {
    message.warning('文章内容不能为空')
    return
  }
  if (form.tags.length > 8) {
    message.warning('一篇文章最多添加 8 个标签')
    return
  }
  if (form.status === 2 && !form.scheduled_time) {
    message.warning('请选择定时发布时间')
    return
  }
  const status = form.status === 1 ? 1 : form.status === 2 ? 2 : 0
  const payload: ArticlePayload = {
    title: form.title.trim(),
    slug: form.slug.trim() || null,
    category_id: form.category_id,
    markdown: form.markdown,
    cover: form.cover || null,
    tags: form.tags.map((tag) => tag.trim()).filter(Boolean),
    status,
    scheduled_time: status === 2 ? localInputToIso(form.scheduled_time) : null,
    seo_title: form.seo_title.trim() || null,
    seo_description: form.seo_description.trim() || null,
    seo_keywords: form.seo_keywords.trim() || null,
    og_image: form.og_image.trim() || null,
    canonical_url: form.canonical_url.trim() || null,
  }
  saving.value = true
  const key = autosaveKey.value
  try {
    if (isEdit.value) {
      await articleApi.update(Number(route.params.id), payload)
      clearAutosaveTimer()
      localStorage.removeItem(key)
      autosaveAt.value = ''
      restoredFromLocal.value = false
      restoredSavedAt = ''
      autosavedInThisLoad = false
      markClean()
      message.success('文章已更新')
      router.push('/admin/articles')
    } else {
      const created = await articleApi.create(payload)
      clearAutosaveTimer()
      localStorage.removeItem(key)
      autosaveAt.value = ''
      restoredFromLocal.value = false
      restoredSavedAt = ''
      autosavedInThisLoad = false
      markClean()
      message.success(status === 1 ? '文章已发布' : status === 2 ? '文章已加入定时发布' : '草稿已保存，可以复制预览链接了')
      if (status === 0) {
        router.replace(`/admin/articles/${created.id}/edit`)
      } else {
        router.push('/admin/articles')
      }
    }
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="admin-page editor-page">
    <div class="page-head">
      <div class="editor-heading">
        <n-button quaternary size="small" @click="router.push('/admin/articles')">
          <template #icon><n-icon :component="ArrowBackOutline" /></template>
          返回文章列表
        </n-button>
        <h1>{{ isEdit ? '编辑文章' : '写新文章' }}</h1>
      </div>
      <div class="head-actions">
        <span v-if="autosaveAt" class="autosave-hint">本地已自动保存 {{ autosaveAt }}</span>
        <n-button v-if="isEdit" secondary @click="openHistory">历史版本</n-button>
        <n-button secondary :disabled="!previewUrl" @click="copyPreviewLink">
          <template #icon><n-icon :component="CopyOutline" /></template>
          复制预览链接
        </n-button>
        <n-button v-if="previewUrl" secondary tag="a" :href="previewUrl" target="_blank">
          <template #icon><n-icon :component="EyeOutline" /></template>
          打开预览
        </n-button>
        <n-button type="primary" size="large" :loading="saving" :disabled="loading" @click="saveArticle">
          <template #icon><n-icon :component="SaveOutline" /></template>
          {{ saveLabel }}
        </n-button>
      </div>
    </div>

    <div v-if="restoredFromLocal && !loading" class="local-draft-banner">
      <span>发现并恢复了本地自动保存的内容（{{ autosaveAt }}），保存文章后即可同步到服务器。</span>
      <n-button size="small" quaternary type="warning" @click="discardLocalDraft">丢弃本地草稿，载入服务器版本</n-button>
    </div>

    <n-spin :show="loading">
      <div class="editor-layout">
        <section class="editor-main">
          <div class="admin-panel meta-panel">
            <n-input v-model:value="form.title" class="title-input" size="large" placeholder="输入文章标题…" maxlength="120" show-count />
            <div class="meta-row">
              <div class="meta-field">
                <label>文章分类</label>
                <n-select v-model:value="form.category_id" :options="categories.map((item) => ({ label: `${item.icon || '◇'} ${item.name}`, value: item.id }))" placeholder="请选择分类" />
              </div>
              <div class="meta-field tags-field">
                <label>文章标签 <small>回车添加，最多 8 个</small></label>
                <n-dynamic-tags v-model:value="form.tags" :max="8" :disabled="form.tags.length >= 8" />
              </div>
            </div>
          </div>

          <div class="editor-shell">
            <MdEditor
              v-model="form.markdown"
              :theme="appStore.theme"
              :toolbars="toolbars"
              :preview="true"
              :on-upload-img="onUploadImg"
              :on-save="() => saveArticle()"
              style="height: 68vh; min-height: 520px"
              placeholder="从这里开始写作… 支持 Markdown、代码块、表格、KaTeX 与 Mermaid"
            />
          </div>
        </section>

        <aside class="editor-side">
          <section class="admin-panel side-card">
            <div class="side-title">发布设置</div>
            <n-radio-group v-model:value="form.status" class="status-group">
              <n-radio :value="0"><span class="radio-copy"><strong>草稿</strong><small>仅后台可见，可生成预览链接</small></span></n-radio>
              <n-radio :value="1"><span class="radio-copy"><strong>立即发布</strong><small>保存后公开展示并通知订阅者</small></span></n-radio>
              <n-radio :value="2"><span class="radio-copy"><strong>定时发布</strong><small>到达指定时间自动公开</small></span></n-radio>
            </n-radio-group>
            <div v-if="form.status === 2" class="schedule-box">
              <label class="side-label">定时发布时间</label>
              <n-date-picker
                v-model:formatted-value="form.scheduled_time"
                type="datetime"
                value-format="yyyy-MM-dd'T'HH:mm:ss"
                clearable
                style="width: 100%"
              />
            </div>
          </section>

          <section class="admin-panel side-card">
            <div class="side-title">文章封面 <span>可选</span></div>
            <div v-if="coverPreview" class="cover-preview"><img :src="coverPreview" alt="文章封面预览" /></div>
            <div v-else class="cover-empty"><n-icon :size="28" :component="ImageOutline" /><span>上传一张 16:9 左右的封面图</span></div>
            <input ref="coverInput" type="file" accept="image/jpeg,image/png,image/gif,image/webp" hidden @change="onCoverSelected" />
            <div class="cover-actions">
              <n-button secondary :loading="coverUploading" @click="chooseCover">
                <template #icon><n-icon :component="CloudUploadOutline" /></template>
                {{ coverPreview ? '更换封面' : '上传封面' }}
              </n-button>
              <n-button v-if="coverPreview" quaternary type="error" @click="form.cover = null">移除</n-button>
            </div>
          </section>

          <section class="admin-panel side-card">
            <div class="side-title">Slug 与 SEO <span>分发信息</span></div>
            <label class="side-label">文章 slug</label>
            <n-input v-model:value="form.slug" placeholder="留空则按标题自动生成" maxlength="120" />
            <p class="side-note">公开地址：{{ publicUrlPreview }}</p>
            <div class="seo-field">
              <label class="side-label">SEO 标题</label>
              <n-input v-model:value="form.seo_title" placeholder="默认使用文章标题" maxlength="120" />
            </div>
            <div class="seo-field">
              <label class="side-label">SEO 描述</label>
              <n-input v-model:value="form.seo_description" type="textarea" :autosize="{ minRows: 2, maxRows: 4 }" placeholder="搜索和分享卡片中的描述" maxlength="300" />
            </div>
            <div class="seo-field">
              <label class="side-label">SEO 关键词</label>
              <n-input v-model:value="form.seo_keywords" placeholder="用逗号分隔" maxlength="200" />
            </div>
            <div class="seo-field">
              <label class="side-label">分享图 OG Image</label>
              <div v-if="ogPreview" class="og-preview"><img :src="ogPreview" alt="分享图预览" /></div>
              <div class="inline-input">
                <n-input v-model:value="form.og_image" placeholder="/uploads/… 或 https://…" size="small" clearable />
                <n-button size="small" secondary :loading="ogUploading" @click="ogInput?.click()">上传</n-button>
              </div>
              <input ref="ogInput" type="file" accept="image/jpeg,image/png,image/gif,image/webp" hidden @change="onOgSelected" />
            </div>
            <div class="seo-field">
              <label class="side-label">Canonical 地址（选填）</label>
              <n-input v-model:value="form.canonical_url" placeholder="https://…，留空使用本站文章地址" size="small" />
            </div>
          </section>

          <section class="admin-panel side-card">
            <div class="side-title">草稿预览</div>
            <p class="side-note" v-if="previewUrl">任何人拿到该链接都能查看未发布草稿；重新保存不会改变链接。</p>
            <p class="side-note" v-else>保存草稿后自动生成预览链接，可发给朋友或编辑校对。</p>
            <n-button v-if="previewUrl" size="small" secondary style="margin-top: 9px" @click="copyPreviewLink">
              <template #icon><n-icon :component="CopyOutline" /></template>复制预览链接
            </n-button>
          </section>

          <section class="admin-panel side-card stats-card">
            <div class="side-title">写作统计</div>
            <div class="side-stat"><span>正文字符</span><strong>{{ wordCount }}</strong></div>
            <div class="side-stat"><span>预计阅读</span><strong><n-icon :component="TimeOutline" /> {{ readingMinutes }} 分钟</strong></div>
            <p class="side-note">每 0.7 秒自动保存到浏览器本地；每次服务器更新都会保留历史版本（最多 30 个）。</p>
          </section>
        </aside>
      </div>
    </n-spin>

    <n-drawer v-model:show="historyOpen" :width="480" placement="right">
      <n-drawer-content :title="viewingRevision ? '历史版本详情' : '历史版本'">
        <template #header>
          <n-button v-if="viewingRevision" quaternary size="small" @click="viewingRevision = null">← 返回列表</n-button>
          <span v-else>历史版本（最近 30 个）</span>
        </template>
        <n-spin :show="historyLoading">
          <template v-if="viewingRevision">
            <div class="revision-detail">
              <div class="revision-meta">{{ viewingRevision.title }} · {{ formatDateTime(viewingRevision.created_at) }}</div>
              <div class="revision-tags">
                <n-tag v-for="tag in viewingRevision.tags" :key="tag" size="small" :bordered="false" type="warning">#{{ tag }}</n-tag>
              </div>
              <pre class="revision-markdown">{{ viewingRevision.markdown }}</pre>
              <n-button type="primary" :loading="restoringRevision" @click="restoreRevision(viewingRevision)">恢复到这个版本</n-button>
            </div>
          </template>
          <template v-else>
            <div v-if="revisions.length" class="revision-list">
              <div v-for="item in revisions" :key="item.id" class="revision-item">
                <div>
                  <strong>{{ item.title }}</strong>
                  <span>{{ item.editor_name || '未知编辑者' }} · {{ formatDateTime(item.created_at) }}</span>
                </div>
                <div class="revision-actions">
                  <n-button size="small" secondary @click="viewRevision(item.id)">查看</n-button>
                  <n-button size="small" secondary type="primary" @click="viewRevision(item.id)">恢复</n-button>
                </div>
              </div>
            </div>
            <div v-else class="empty-state revision-empty">
              <strong>还没有历史版本</strong>
              <span>再次保存文章时，系统会先记录当前版本。</span>
            </div>
          </template>
        </n-spin>
      </n-drawer-content>
    </n-drawer>
  </div>
</template>

<style scoped>
.editor-heading { display: flex; flex-direction: column; align-items: flex-start; gap: 3px; }
.head-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; justify-content: flex-end; }
.autosave-hint { color: var(--muted); font-size: 12px; }
.local-draft-banner { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; padding: 11px 15px; margin-bottom: 15px; border: 1px solid color-mix(in srgb, var(--accent) 50%, var(--line)); border-radius: 12px; background: var(--accent-soft); color: var(--text-soft); font-size: 13px; }
.editor-layout { display: grid; grid-template-columns: minmax(0, 1fr) 290px; gap: 20px; align-items: start; }
.editor-main { display: flex; flex-direction: column; gap: 17px; min-width: 0; }
.meta-panel { display: flex; flex-direction: column; gap: 17px; padding: 20px; }
.title-input :deep(.n-input__input-el) { font-family: var(--font-serif); font-size: 22px; font-weight: 750; }
.meta-row { display: grid; grid-template-columns: 200px minmax(0, 1fr); gap: 18px; align-items: start; }
.meta-field label, .side-label { display: block; margin-bottom: 6px; color: var(--text-soft); font-size: 12.5px; font-weight: 700; }
.meta-field label small { margin-left: 5px; color: var(--muted); font-weight: 400; }
.editor-side { position: sticky; top: 96px; display: flex; flex-direction: column; gap: 14px; max-height: calc(100vh - 112px); overflow-y: auto; padding-right: 3px; }
.side-card { padding: 17px; }
.side-title { display: flex; justify-content: space-between; margin-bottom: 12px; font-size: 14px; font-weight: 800; }
.side-title span { color: var(--muted); font-size: 11.5px; font-weight: 400; }
.status-group { display: flex; flex-direction: column; gap: 12px; }
.radio-copy { display: inline-flex; flex-direction: column; gap: 1px; margin-left: 3px; }
.radio-copy strong { font-size: 13.5px; }
.radio-copy small { color: var(--muted); font-size: 11.5px; }
.schedule-box { margin-top: 13px; padding-top: 12px; border-top: 1px solid var(--line); }
.cover-preview, .og-preview { overflow: hidden; margin-bottom: 9px; border-radius: 11px; background: var(--surface-soft); }
.cover-preview { aspect-ratio: 16 / 9; }
.og-preview { aspect-ratio: 1.91 / 1; }
.cover-preview img, .og-preview img { width: 100%; height: 100%; object-fit: cover; }
.cover-empty { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; aspect-ratio: 16 / 11; padding: 12px; margin-bottom: 9px; border: 1px dashed var(--line-strong); border-radius: 11px; color: var(--muted); background: var(--surface-soft); font-size: 12px; text-align: center; }
.cover-actions { display: flex; align-items: center; gap: 5px; }
.seo-field { margin-top: 13px; }
.inline-input { display: flex; gap: 7px; }
.inline-input :deep(.n-input) { flex: 1; }
.side-stat { display: flex; align-items: center; justify-content: space-between; padding: 8px 0; border-bottom: 1px solid var(--line); color: var(--muted); font-size: 12.5px; }
.side-stat strong { display: inline-flex; align-items: center; gap: 4px; color: var(--text); font-size: 14px; }
.side-note { margin: 8px 0 0; color: var(--muted); font-size: 11.5px; line-height: 1.65; overflow-wrap: anywhere; }
.revision-list { display: flex; flex-direction: column; gap: 10px; }
.revision-item { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 12px; border: 1px solid var(--line); border-radius: 12px; background: var(--surface-soft); }
.revision-item > div:first-child { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
.revision-item strong { overflow: hidden; font-size: 13.5px; text-overflow: ellipsis; white-space: nowrap; }
.revision-item span { color: var(--muted); font-size: 11.5px; }
.revision-actions { display: flex; flex: 0 0 auto; gap: 5px; }
.revision-detail { display: flex; flex-direction: column; gap: 12px; }
.revision-meta { color: var(--muted); font-size: 12.5px; }
.revision-tags { display: flex; gap: 6px; flex-wrap: wrap; }
.revision-markdown { max-height: 55vh; overflow: auto; padding: 15px; border-radius: 12px; background: var(--surface-soft); color: var(--text); font-family: var(--font-mono); font-size: 12.5px; line-height: 1.7; white-space: pre-wrap; }
.revision-empty { min-height: 180px; }
@media (max-width: 1100px) { .editor-layout { grid-template-columns: 1fr; } .editor-side { position: static; max-height: none; display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); overflow: visible; } }
@media (max-width: 700px) { .meta-row, .editor-side { grid-template-columns: 1fr; } .head-actions { justify-content: flex-start; } }
</style>
