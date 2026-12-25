<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  ArrowBackOutline,
  ArrowForwardOutline,
  CalendarOutline,
  CopyOutline,
  EyeOutline,
  HeartOutline,
  TimeOutline,
} from '@vicons/ionicons5'
import { MdCatalog, MdPreview } from 'md-editor-v3'
import 'md-editor-v3/lib/preview.css'
import ArticleCard from '@/components/ArticleCard.vue'
import CommentSection from '@/components/CommentSection.vue'
import UserAvatar from '@/components/UserAvatar.vue'
import { articleApi } from '@/api'
import { useAppStore } from '@/stores/app'
import type { ArticleCard as RelatedArticle, ArticleDetail } from '@/types'
import { formatDateTime, formatCount, safeHttpUrl } from '@/utils/format'
import { srcsetFor } from '@/utils/image'
import { sanitizeRenderedHtml } from '@/utils/sanitize'
import { applySeo } from '@/utils/seo'
import { message } from '@/utils/feedback'

const route = useRoute()
const router = useRouter()
const appStore = useAppStore()

const article = ref<ArticleDetail | null>(null)
const loading = ref(true)
const liking = ref(false)
const liked = ref(false)
const progress = ref(0)
const related = ref<RelatedArticle[]>([])
const scrollElement = document.documentElement
let loadGeneration = 0
let relatedGeneration = 0
let activeRequestGeneration: number | null = null

type ArticleTarget =
  | { mode: 'preview'; token: string }
  | { mode: 'article'; value: string }

type LoadedArticle =
  | { mode: 'preview'; token: string }
  | { mode: 'article'; id: number; slug: string }

let loadedArticle: LoadedArticle | null = null

const previewMode = computed(() => route.name === 'preview')
const articleId = computed(() => Number(route.params.id))
const editorId = computed(() => `article-preview-${previewMode.value ? route.params.token : route.params.id}`)
const coverUrl = computed(() => safeHttpUrl(article.value?.cover))
const coverResponsive = ref(true)
const coverSrcset = computed(() => (coverResponsive.value ? srcsetFor(coverUrl.value) : undefined))
function fallbackCover() {
  if (coverSrcset.value) coverResponsive.value = false
}
const canonicalUrl = computed(() => {
  if (!article.value) return ''
  return article.value.canonical_url || `${window.location.origin}/article/${article.value.slug || article.value.id}`
})

function routeTarget(): ArticleTarget | null {
  if (route.name === 'preview') {
    return {
      mode: 'preview',
      token: typeof route.params.token === 'string' ? route.params.token : '',
    }
  }
  const value = typeof route.params.id === 'string' ? route.params.id : ''
  return value ? { mode: 'article', value } : null
}

function isCurrentArticleLoaded(target: ArticleTarget | null): boolean {
  if (!target || !loadedArticle) return false
  if (target.mode === 'preview') {
    return loadedArticle.mode === 'preview' && loadedArticle.token === target.token
  }
  if (loadedArticle.mode !== 'article') return false
  return (
    target.value === String(loadedArticle.id) ||
    (Boolean(loadedArticle.slug) && target.value === loadedArticle.slug)
  )
}

function applyArticleSeo(current: ArticleDetail, preview: boolean) {
  const primaryImage = current.og_image || current.cover
  applySeo({
    title: current.seo_title || current.title,
    description: current.seo_description || current.summary,
    keywords: current.seo_keywords,
    image: safeHttpUrl(primaryImage),
    url: canonicalUrl.value,
    type: 'article',
    siteName: appStore.settings.site_name,
    publishedTime: current.publish_time,
    modifiedTime: current.update_time,
    authorName: current.author_name,
    noindex: preview,
    jsonLd: {
      '@context': 'https://schema.org',
      '@type': 'BlogPosting',
      headline: current.seo_title || current.title,
      description: current.seo_description || current.summary,
      datePublished: current.publish_time,
      dateModified: current.update_time,
      author: { '@type': 'Person', name: current.author_name },
      image: primaryImage ? new URL(safeHttpUrl(primaryImage) || '', window.location.origin).toString() : undefined,
    },
  })
}

async function loadArticle() {
  const target = routeTarget()
  if (isCurrentArticleLoaded(target)) {
    // The URL was normalized (numeric id or historical slug -> current slug).
    // The accepted response is already rendered; only invalidate a different in-flight request.
    if (activeRequestGeneration !== null) {
      loadGeneration += 1
      relatedGeneration += 1
      activeRequestGeneration = null
      loading.value = false
    }
    return
  }

  const generation = ++loadGeneration
  relatedGeneration += 1
  activeRequestGeneration = generation
  loading.value = true
  related.value = []
  const preview = target?.mode === 'preview'
  try {
    let current: ArticleDetail
    if (preview) {
      const token = target?.mode === 'preview' ? target.token : ''
      if (!token) throw new Error('missing preview token')
      current = await articleApi.getPreview(token)
    } else {
      const idOrSlug = target?.mode === 'article' ? target.value : ''
      if (!idOrSlug) throw new Error('missing article id')
      current = await articleApi.get(idOrSlug)
    }
    if (generation !== loadGeneration) return
    article.value = current
    liked.value = current.liked
    activeRequestGeneration = null
    loadedArticle = preview
      ? { mode: 'preview', token: target?.mode === 'preview' ? target.token : '' }
      : { mode: 'article', id: current.id, slug: current.slug || '' }
    applyArticleSeo(current, preview)

    if (!preview) {
      const relatedRequest = relatedGeneration
      const expectedId = current.id
      articleApi
        .related(current.slug || current.id, 3)
        .then((items) => {
          if (generation !== loadGeneration || relatedRequest !== relatedGeneration) return
          if (article.value?.id !== expectedId) return
          related.value = items
        })
        .catch(() => undefined)
    }

    if (!preview && target?.mode === 'article' && current.slug && target.value !== current.slug) {
      // Render the accepted response first, then align a numeric id or historical slug.
      // The route watcher recognizes the loaded article and skips the duplicate GET.
      void Promise.resolve(router.replace({ name: 'article', params: { id: current.slug } })).catch(() => undefined)
    }
  } catch {
    if (generation !== loadGeneration) return
    article.value = null
    loadedArticle = null
    related.value = []
  } finally {
    if (generation === loadGeneration) {
      loading.value = false
      if (activeRequestGeneration === generation) activeRequestGeneration = null
    }
  }
}

watch(() => route.fullPath, loadArticle, { immediate: true })
onMounted(() => {
  appStore.fetchSettings()
  window.addEventListener('scroll', updateProgress, { passive: true })
})
onUnmounted(() => {
  loadGeneration += 1
  relatedGeneration += 1
  activeRequestGeneration = null
  window.removeEventListener('scroll', updateProgress)
})

function updateProgress() {
  const max = document.documentElement.scrollHeight - window.innerHeight
  progress.value = max > 0 ? Math.min(100, Math.max(0, (window.scrollY / max) * 100)) : 0
}

async function likeArticle() {
  if (!article.value || liking.value) return
  liking.value = true
  try {
    const result = liked.value
      ? await articleApi.unlike(article.value.slug || article.value.id)
      : await articleApi.like(article.value.slug || article.value.id)
    article.value.likes = result.likes
    liked.value = result.liked
    message.success(result.liked ? '感谢你的喜欢' : '已取消喜欢')
  } finally {
    liking.value = false
  }
}

async function copyLink() {
  try {
    await navigator.clipboard.writeText(window.location.href)
    message.success('文章链接已复制')
  } catch {
    message.warning('复制失败，请手动复制地址栏链接')
  }
}

function goAuthor() {
  if (article.value?.author_id) {
    router.push({ name: 'author', params: { id: article.value.author_id } })
  }
}
</script>

<template>
  <div class="article-view">
    <div class="reading-progress" :style="{ width: `${progress}%` }"></div>

    <div class="article-layout page-container">
      <main class="article-main">
        <div class="article-breadcrumb">
          <RouterLink to="/"><n-icon :component="ArrowBackOutline" /> 返回首页</RouterLink>
          <span>/</span>
          <button
            v-if="article?.category_id"
            type="button"
            @click="router.push({ name: 'category', params: { id: article.category_id } })"
          >
            {{ article.category_name }}
          </button>
        </div>

        <div v-if="previewMode" class="preview-banner glass-card">
          <strong>草稿预览</strong>
          <span>这是通过预览令牌打开的文章，尚未公开发布，访客无法在首页或归档中看到它。</span>
        </div>

        <n-spin :show="loading">
          <template v-if="article">
            <header class="article-header fade-up">
              <button
                v-if="article.category_id"
                type="button"
                class="article-category"
                @click="router.push({ name: 'category', params: { id: article.category_id } })"
              >
                {{ article.category_name }}
              </button>
              <h1>{{ article.title }}</h1>
              <div class="article-meta-row">
                <button type="button" class="meta-author" @click="goAuthor">
                  <UserAvatar :src="article.author_avatar" :name="article.author_name" :size="32" />
                  {{ article.author_name }}
                </button>
                <span><n-icon :component="CalendarOutline" /> {{ formatDateTime(article.publish_time || article.update_time) }}</span>
                <span><n-icon :component="TimeOutline" /> {{ article.reading_minutes }} 分钟阅读</span>
                <span><n-icon :component="EyeOutline" /> {{ formatCount(article.views) }} 次浏览</span>
              </div>
            </header>

            <div v-if="coverUrl" class="article-cover glass-card">
              <img :src="coverUrl" :srcset="coverSrcset" sizes="(max-width: 900px) 100vw, 900px" :alt="article.title" decoding="async" @error="fallbackCover" />
            </div>

            <article class="article-content glass-card">
              <div class="article-markdown">
                <MdPreview
                  :model-value="article.markdown"
                  :theme="appStore.theme"
                  :editor-id="editorId"
                  :sanitize="sanitizeRenderedHtml"
                  :show-code-row="false"
                  :no-echarts="true"
                />
              </div>
            </article>

            <div class="article-tags" v-if="article.tags.length">
              <button
                v-for="tag in article.tags"
                :key="tag.id"
                type="button"
                @click="router.push({ name: 'tag', params: { id: tag.id } })"
              >
                # {{ tag.name }}
              </button>
            </div>

            <div class="article-actions glass-card">
              <button type="button" class="like-button" :class="{ liked }" :disabled="liking" @click="likeArticle">
                <n-icon :size="21" :component="HeartOutline" />
                <span>{{ liked ? '已喜欢 · 点击取消' : '喜欢这篇文章' }}</span>
                <strong>{{ formatCount(article.likes) }}</strong>
              </button>
              <button type="button" class="action-button" @click="copyLink">
                <n-icon :component="CopyOutline" /> 复制链接
              </button>
              <span class="copyright">未经作者授权，禁止转载</span>
            </div>

            <div v-if="related.length" class="related-section">
              <div class="section-head">
                <div>
                  <p class="eyebrow">KEEP READING</p>
                  <h2 class="section-title">相关文章</h2>
                </div>
              </div>
              <div class="related-grid">
                <ArticleCard v-for="item in related" :key="item.id" :article="item" />
              </div>
            </div>

            <nav v-if="article.prev || article.next" class="article-nav" aria-label="上下篇">
              <button v-if="article.prev" type="button" class="nav-card glass-card" @click="router.push({ name: 'article', params: { id: article.prev.slug } })">
                <small><n-icon :component="ArrowBackOutline" /> 上一篇</small>
                <strong>{{ article.prev.title }}</strong>
              </button>
              <span v-else></span>
              <button v-if="article.next" type="button" class="nav-card next glass-card" @click="router.push({ name: 'article', params: { id: article.next.slug } })">
                <small>下一篇 <n-icon :component="ArrowForwardOutline" /></small>
                <strong>{{ article.next.title }}</strong>
              </button>
            </nav>

            <CommentSection v-if="!previewMode" :article-id="article.id" />
            <div v-else class="preview-note glass-card">预览模式下不展示评论区，文章正式发布后读者即可留言。</div>
          </template>

          <div v-else-if="!loading" class="empty-state article-missing">
            <strong>文章不存在或尚未发布</strong>
            <span>它可能还在草稿箱里，或者已经被作者移除了。</span>
            <n-button style="margin-top: 16px" @click="router.push('/')">回到首页</n-button>
          </div>
        </n-spin>
      </main>

      <aside v-if="article" class="article-aside">
        <div class="aside-card glass-card toc-card">
          <p class="aside-title">文章目录</p>
          <MdCatalog :editor-id="editorId" :scroll-element="scrollElement" />
        </div>

        <div class="aside-card glass-card author-mini">
          <p class="aside-title">关于作者</p>
          <button type="button" class="author-row" @click="goAuthor">
            <UserAvatar :src="appStore.settings.author_avatar || article.author_avatar" :name="article.author_name" :size="44" />
            <div>
              <strong>{{ article.author_name }}</strong>
              <span>查看作者主页与全部文章</span>
            </div>
          </button>
          <p class="author-bio">{{ appStore.settings.author_bio }}</p>
        </div>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.article-view {
  position: relative;
  padding-top: 24px;
}

.reading-progress {
  position: fixed;
  top: var(--header-height);
  left: 0;
  z-index: 90;
  height: 3px;
  border-radius: 0 3px 3px 0;
  background: linear-gradient(90deg, var(--accent), var(--accent-bright));
  transition: width 0.1s linear;
}

.article-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 236px;
  gap: 28px;
  align-items: start;
}

.article-main {
  min-width: 0;
}

.article-breadcrumb {
  display: flex;
  align-items: center;
  gap: 9px;
  margin-bottom: 18px;
  color: var(--muted);
  font-size: 13px;
}

.article-breadcrumb a,
.article-breadcrumb button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0;
  border: 0;
  color: inherit;
  background: transparent;
  cursor: pointer;
}

.article-breadcrumb a:hover,
.article-breadcrumb button:hover {
  color: var(--accent-strong);
}

.article-header {
  padding: 22px 8px 24px;
}

.article-category {
  padding: 5px 12px;
  border: 0;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 12.5px;
  font-weight: 750;
  cursor: pointer;
}

.article-header h1 {
  margin: 14px 0 16px;
  font-family: var(--font-serif);
  font-size: clamp(32px, 4.8vw, 52px);
  font-weight: 900;
  line-height: 1.24;
  letter-spacing: -0.035em;
}

.article-meta-row {
  display: flex;
  align-items: center;
  gap: 18px;
  flex-wrap: wrap;
  color: var(--muted);
  font-size: 13px;
}

.article-meta-row > span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.meta-author {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 0;
  border: 0;
  color: var(--text-soft);
  background: transparent;
  font-weight: 650;
  cursor: pointer;
}

.meta-author:hover {
  color: var(--accent-strong);
}

.preview-banner {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  padding: 12px 16px;
  margin-bottom: 14px;
  border-color: color-mix(in srgb, var(--accent) 55%, var(--line));
  color: var(--text-soft);
  background: var(--accent-soft);
  font-size: 13px;
}

.preview-banner strong {
  color: var(--accent-strong);
}

.article-cover {
  overflow: hidden;
  margin-bottom: 22px;
  padding: 0;
}

.article-cover img {
  display: block;
  width: 100%;
  max-height: 460px;
  object-fit: cover;
}

.article-content {
  padding: 36px 44px;
}

.article-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 9px;
  margin-top: 20px;
}

.article-tags button {
  padding: 6px 13px;
  border: 1px solid var(--line);
  border-radius: 99px;
  color: var(--text-soft);
  background: var(--surface);
  font-size: 12.5px;
  cursor: pointer;
  transition: all 0.2s ease;
}

.article-tags button:hover {
  color: var(--accent-strong);
  border-color: var(--accent);
  background: var(--accent-soft);
}

.article-actions {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  padding: 15px 18px;
  margin-top: 20px;
}

.like-button,
.action-button {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 9px 15px;
  border: 1px solid var(--line);
  border-radius: 99px;
  color: var(--text-soft);
  background: var(--surface);
  font-size: 13px;
  font-weight: 650;
  cursor: pointer;
  transition: all 0.2s ease;
}

.like-button:hover:not(:disabled),
.action-button:hover {
  border-color: var(--accent);
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.like-button strong {
  padding-left: 6px;
  border-left: 1px solid var(--line);
  font-size: 12px;
}

.like-button.liked {
  border-color: color-mix(in srgb, var(--danger) 35%, var(--line));
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 9%, var(--surface));
  cursor: default;
}

.like-button.liked :deep(svg) {
  fill: currentColor;
}

.copyright {
  margin-left: auto;
  color: var(--muted);
  font-size: 12px;
}

.article-aside {
  position: sticky;
  top: calc(var(--header-height) + 22px);
  display: flex;
  flex-direction: column;
  gap: 18px;
  margin-top: 52px;
}

.aside-card {
  padding: 19px;
  border-radius: 17px;
}

.aside-title {
  margin: 0 0 12px;
  color: var(--text);
  font-size: 13px;
  font-weight: 800;
  letter-spacing: 0.04em;
}

.toc-card :deep(.md-catalog) {
  max-height: 48vh;
  overflow-y: auto;
  font-size: 13px;
}

.toc-card :deep(.md-catalog-item) {
  padding: 4px 0;
  line-height: 1.5;
}

.toc-card :deep(a) {
  color: var(--muted);
}

.toc-card :deep(a:hover),
.toc-card :deep(.md-catalog-item.active > a) {
  color: var(--accent-strong);
}

.author-row {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 0;
  border: 0;
  color: inherit;
  background: transparent;
  cursor: pointer;
  text-align: left;
}

.author-row div {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.author-row strong {
  font-size: 14px;
}

.author-row span {
  color: var(--muted);
  font-size: 12px;
}

.author-bio {
  margin: 12px 0 0;
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.7;
}

.article-missing {
  margin-top: 22px;
}

.related-section {
  margin-top: 34px;
}

.related-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 18px;
}

.article-nav {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  margin-top: 24px;
}

.nav-card {
  display: flex;
  flex-direction: column;
  gap: 5px;
  width: 100%;
  padding: 16px 18px;
  color: inherit;
  cursor: pointer;
  text-align: left;
  transition: transform 0.2s ease, border-color 0.2s ease;
}

.nav-card:hover {
  border-color: var(--accent);
  transform: translateY(-2px);
}

.nav-card.next {
  align-items: flex-end;
  text-align: right;
}

.nav-card small {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--accent-strong);
  font-size: 12px;
  font-weight: 650;
}

.nav-card strong {
  font-family: var(--font-serif);
  font-size: 15px;
  line-height: 1.5;
}

.preview-note {
  padding: 22px;
  margin-top: 24px;
  color: var(--muted);
  text-align: center;
  font-size: 13px;
}

@media (max-width: 1040px) {
  .article-layout {
    grid-template-columns: minmax(0, 1fr) 205px;
    gap: 20px;
  }

  .article-content {
    padding: 29px 29px;
  }
}

@media (max-width: 860px) {
  .article-layout {
    grid-template-columns: 1fr;
  }

  .article-aside {
    display: none;
  }
}

@media (max-width: 600px) {
  .article-header {
    padding: 14px 2px 18px;
  }

  .article-meta-row {
    gap: 10px 14px;
  }

  .article-content {
    padding: 22px 18px;
    border-radius: 16px;
  }

  .copyright {
    width: 100%;
    margin-left: 0;
  }

  .related-grid,
  .article-nav {
    grid-template-columns: 1fr;
  }
}
</style>
