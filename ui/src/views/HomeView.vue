<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowForwardOutline, CloseOutline } from '@vicons/ionicons5'
import ArticleCard from '@/components/ArticleCard.vue'
import UserAvatar from '@/components/UserAvatar.vue'
import { articleApi, categoryApi, tagApi, timelineApi } from '@/api'
import { useAppStore } from '@/stores/app'
import type { ArticleCard as ArticleCardType, CategoryItem, PageData, TagItem, TimelineItem } from '@/types'
import { safeHttpUrl } from '@/utils/format'
import { applySeo } from '@/utils/seo'
import catLeft from '@/assets/img/cat-left.png'
import catRight from '@/assets/img/cat-right.png'

const PAGE_SIZE = 5
const route = useRoute()
const router = useRouter()
const appStore = useAppStore()

const loading = ref(true)
const loadError = ref(false)
const pageData = ref<PageData<ArticleCardType>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const categories = ref<CategoryItem[]>([])
const tags = ref<TagItem[]>([])
const timeline = ref<TimelineItem[]>([])

const page = computed(() => Math.max(1, Math.floor(Number(route.query.page)) || 1))
const keyword = computed(() => (typeof route.query.q === 'string' ? route.query.q.trim() : ''))
const sort = computed(() => (typeof route.query.sort === 'string' ? route.query.sort : 'latest'))
const sortOptions = [
  { label: '最新发布', value: 'latest' },
  { label: '最多浏览', value: 'hot' },
  { label: '最多喜欢', value: 'liked' },
]
const totalPages = computed(() => Math.max(1, Math.ceil(pageData.value.total / PAGE_SIZE)))
const quoteLines = computed(() => appStore.settings.hero_quote.split('\n').map((line) => line.trim()).filter(Boolean))
const heroBackground = computed(() => safeHttpUrl(appStore.settings.hero_background_image))
const heroLeftImage = computed(() => safeHttpUrl(appStore.settings.hero_left_image) || catLeft)
const heroRightImage = computed(() => safeHttpUrl(appStore.settings.hero_right_image) || catRight)
const heroButtonText = computed(() => appStore.settings.hero_button_text.trim() || '开始阅读')
const heroTitleWeight = computed(() =>
  Array.from(appStore.settings.hero_title || 'Hello world').reduce(
    (total, character) => total + (/[\u2E80-\u9FFF\uF900-\uFAFF\uFF00-\uFFEF]/.test(character) ? 2 : 1),
    0,
  ),
)
let loadGeneration = 0

async function loadArticles() {
  const generation = ++loadGeneration
  const requestedPage = page.value
  const requestedKeyword = keyword.value
  const requestedSort = sort.value
  loading.value = true
  loadError.value = false
  try {
    const result = await articleApi.list({
      page: requestedPage,
      size: PAGE_SIZE,
      keyword: requestedKeyword || undefined,
      sort: requestedKeyword ? undefined : requestedSort,
    })
    if (generation !== loadGeneration) return
    pageData.value = result
    const lastPage = Math.max(1, Math.ceil(result.total / PAGE_SIZE))
    if (requestedPage > lastPage) {
      void Promise.resolve(
        router.replace({ name: 'home', query: buildHomeQuery(lastPage) }),
      ).catch(() => undefined)
    }
  } catch {
    if (generation !== loadGeneration) return
    pageData.value = { items: [], total: 0, page: requestedPage, size: PAGE_SIZE }
    loadError.value = true
  } finally {
    if (generation === loadGeneration) loading.value = false
  }
}

watch(() => [route.query.page, route.query.q, route.query.sort], loadArticles, { immediate: true })

function updateHomeSeo(settings = appStore.settings) {
  applySeo({
    title: settings.site_name,
    description: settings.site_description,
    image: safeHttpUrl(settings.hero_background_image) || safeHttpUrl(settings.author_avatar),
    url: window.location.origin + '/',
    type: 'website',
    siteName: settings.site_name,
    noindex: Boolean(keyword.value),
    jsonLd: {
      '@context': 'https://schema.org',
      '@type': 'WebSite',
      name: settings.site_name,
      description: settings.site_description,
      url: window.location.origin + '/',
    },
  })
}

watch(keyword, () => updateHomeSeo())

onMounted(async () => {
  const loadedSettings = await appStore.fetchSettings()
  updateHomeSeo(loadedSettings)
  const [categoryResult, tagResult, timelineResult] = await Promise.allSettled([
    categoryApi.list(),
    tagApi.list(),
    timelineApi.list(),
  ])
  if (categoryResult.status === 'fulfilled') categories.value = categoryResult.value
  if (tagResult.status === 'fulfilled') tags.value = tagResult.value
  if (timelineResult.status === 'fulfilled') timeline.value = timelineResult.value.slice(0, 3)
})

function buildHomeQuery(nextPage: number): Record<string, string> {
  const query: Record<string, string> = {}
  if (keyword.value) query.q = keyword.value
  else if (sort.value !== 'latest') query.sort = sort.value
  if (nextPage > 1) query.page = String(nextPage)
  return query
}

function changePage(nextPage: number) {
  router.push({ name: 'home', query: buildHomeQuery(nextPage) })
}

function clearSearch() {
  router.push({ name: 'home', query: {} })
}

function changeSort(value: string) {
  if (keyword.value) return
  router.push({
    name: 'home',
    query: value !== 'latest' ? { sort: value } : {},
  })
}

function goCategory(id: number) {
  router.push({ name: 'category', params: { id } })
}

function goTag(id: number) {
  router.push({ name: 'tag', params: { id } })
}
</script>

<template>
  <div class="home-view">
    <section class="hero" :class="{ 'has-background': heroBackground }">
      <div
        v-if="heroBackground"
        class="hero-background"
        :style="{ backgroundImage: `url('${heroBackground}')` }"
        aria-hidden="true"
      ></div>
      <div class="hero-inner page-container">
        <div class="hero-art left" aria-hidden="true">
          <img :src="heroLeftImage" alt="" />
        </div>

        <div class="hero-copy fade-up">
          <p v-if="appStore.settings.hero_badge" class="eyebrow">{{ appStore.settings.hero_badge }}</p>
          <h1
            :class="{
              'title-compact': heroTitleWeight > 11,
              'title-small': heroTitleWeight > 16,
              'title-tiny': heroTitleWeight > 24,
            }"
          >
            {{ appStore.settings.hero_title }}
          </h1>
          <div v-if="quoteLines.length" class="hero-quote">
            <p v-for="(line, index) in quoteLines" :key="index">{{ line }}</p>
          </div>
          <p v-if="appStore.settings.hero_description" class="hero-description">{{ appStore.settings.hero_description }}</p>
          <div class="hero-actions">
            <a href="#latest-articles" class="hero-primary">
              {{ heroButtonText }} <n-icon :component="ArrowForwardOutline" />
            </a>
            <a href="#about-author" class="hero-secondary">关于博主</a>
          </div>
        </div>

        <div class="hero-art right" aria-hidden="true">
          <img :src="heroRightImage" alt="" />
        </div>
      </div>
      <span class="hero-dot dot-one" aria-hidden="true"></span>
      <span class="hero-dot dot-two" aria-hidden="true"></span>
    </section>

    <section id="latest-articles" class="home-content page-container">
      <div class="home-layout">
        <div class="article-column">
          <div class="section-head">
            <div>
              <p class="eyebrow">{{ keyword ? 'SEARCH RESULT' : 'LATEST POSTS' }}</p>
              <h2 class="section-title">{{ keyword ? `“${keyword}” 的搜索结果` : '最新文章' }}</h2>
              <p class="section-subtitle">共 {{ pageData.total }} 篇{{ keyword ? '匹配的' : '' }}文章，慢慢读，不着急。</p>
            </div>
            <div class="head-actions">
              <n-select
                v-if="!keyword"
                :value="sort"
                :options="sortOptions"
                size="small"
                style="width: 124px"
                @update:value="changeSort"
              />
              <button v-if="keyword" type="button" class="clear-search" @click="clearSearch">
                <n-icon :component="CloseOutline" /> 清除搜索
              </button>
            </div>
          </div>

          <n-spin :show="loading">
            <div v-if="loadError && !loading" class="empty-state">
              <strong>{{ keyword ? '搜索失败' : '文章加载失败' }}</strong>
              <span>{{ keyword ? '暂时无法获取搜索结果，请稍后重试。' : '暂时无法获取文章列表，请稍后重试。' }}</span>
              <n-button style="margin-top: 16px" @click="loadArticles">重新加载</n-button>
            </div>
            <div v-else-if="pageData.items.length" class="article-list">
              <ArticleCard v-for="article in pageData.items" :key="article.id" :article="article" />
            </div>
            <div v-else-if="!loading" class="empty-state">
              <strong>{{ keyword ? '没有找到相关文章' : '还没有发布文章' }}</strong>
              <span>{{ keyword ? '换一个关键字试试，或者回到首页看看全部文章。' : '登录后台，写下第一篇文章吧。' }}</span>
              <n-button v-if="keyword" style="margin-top: 16px" @click="clearSearch">返回全部文章</n-button>
            </div>
            <div v-else class="loading-placeholder"></div>
          </n-spin>

          <div v-if="pageData.total > PAGE_SIZE" class="pagination-row">
            <n-pagination
              :page="page"
              :page-count="totalPages"
              :page-slot="5"
              round
              @update:page="changePage"
            />
          </div>
        </div>

        <aside class="sidebar">
          <section id="about-author" class="sidebar-card glass-card author-card">
            <div class="author-top">
              <UserAvatar
                :src="appStore.settings.author_avatar"
                :name="appStore.settings.author_name"
                :size="74"
              />
              <span class="author-status">正在认真生活</span>
            </div>
            <h3>{{ appStore.settings.author_name }}</h3>
            <p>{{ appStore.settings.author_bio }}</p>
            <div class="author-tags">
              <span>代码</span><span>生活</span><span>记录</span>
            </div>
          </section>

          <section class="sidebar-card glass-card">
            <div class="sidebar-title">
              <h3>文章分类</h3>
              <span>{{ categories.length }}</span>
            </div>
            <div class="category-list">
              <button
                v-for="category in categories"
                :key="category.id"
                type="button"
                class="category-item"
                @click="goCategory(category.id)"
              >
                <span class="category-icon">{{ category.icon || '◇' }}</span>
                <span class="category-name">{{ category.name }}</span>
                <small>{{ category.article_count }}</small>
              </button>
              <p v-if="!categories.length" class="muted sidebar-empty">暂无分类</p>
            </div>
          </section>

          <section class="sidebar-card glass-card">
            <div class="sidebar-title">
              <h3>标签云</h3>
              <span>{{ tags.length }}</span>
            </div>
            <div class="tag-cloud">
              <button
                v-for="tag in tags"
                :key="tag.id"
                type="button"
                class="cloud-tag"
                @click="goTag(tag.id)"
              >
                #{{ tag.name }} <small>{{ tag.article_count }}</small>
              </button>
              <p v-if="!tags.length" class="muted sidebar-empty">暂无标签</p>
            </div>
          </section>

          <section class="sidebar-card glass-card timeline-preview">
            <div class="sidebar-title">
              <h3>最近动态</h3>
              <RouterLink to="/timeline">全部</RouterLink>
            </div>
            <div class="mini-timeline">
              <div v-for="item in timeline" :key="item.id" class="mini-timeline-item" :class="item.type">
                <span class="mini-dot"></span>
                <div>
                  <strong>{{ item.title }}</strong>
                  <small>{{ item.time?.slice(0, 10) }}</small>
                </div>
              </div>
              <p v-if="!timeline.length" class="muted sidebar-empty">暂无动态</p>
            </div>
          </section>
        </aside>
      </div>
    </section>
  </div>
</template>

<style scoped>
.home-view {
  overflow: hidden;
}

.hero {
  position: relative;
  padding: 54px 0 30px;
}

.hero-background {
  position: absolute;
  inset: 0;
  z-index: 0;
  background-color: transparent;
  background-position: center;
  background-size: cover;
  opacity: 0.2;
  pointer-events: none;
  -webkit-mask-image: linear-gradient(to bottom, #000 0%, rgba(0, 0, 0, 0.78) 58%, transparent 100%);
  mask-image: linear-gradient(to bottom, #000 0%, rgba(0, 0, 0, 0.78) 58%, transparent 100%);
}

:global([data-theme='dark']) .hero-background {
  opacity: 0.26;
}

.hero-inner {
  position: relative;
  display: grid;
  grid-template-columns: minmax(180px, 0.85fr) minmax(320px, 1.1fr) minmax(180px, 0.85fr);
  align-items: center;
  gap: 18px;
  min-height: 500px;
}

.hero-art {
  display: flex;
  justify-content: center;
  align-items: end;
  height: 440px;
}

.hero-art img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  filter: drop-shadow(0 22px 26px rgba(72, 58, 20, 0.12));
  transition: transform 0.6s cubic-bezier(0.2, 0.75, 0.25, 1);
}

.hero-art.left img {
  transform: rotate(-2deg);
}

.hero-art.right img {
  transform: rotate(2deg);
}

.hero-inner:hover .hero-art.left img {
  transform: rotate(0deg) translateY(-6px);
}

.hero-inner:hover .hero-art.right img {
  transform: rotate(0deg) translateY(-6px);
}

.hero-copy {
  position: relative;
  z-index: 1;
  text-align: center;
}

.hero-copy h1 {
  margin: 14px 0 16px;
  font-family: var(--font-serif);
  font-size: clamp(48px, 6.5vw, 86px);
  font-weight: 900;
  line-height: 1.02;
  letter-spacing: -0.055em;
  overflow-wrap: anywhere;
  text-wrap: balance;
}

.hero-copy h1.title-compact {
  font-size: clamp(36px, 4.2vw, 56px);
  line-height: 1.2;
  letter-spacing: -0.035em;
}

.hero-copy h1.title-small {
  font-size: clamp(29px, 3.3vw, 44px);
  line-height: 1.25;
  letter-spacing: -0.025em;
}

.hero-copy h1.title-tiny {
  font-size: clamp(23px, 2.6vw, 34px);
  line-height: 1.32;
  letter-spacing: -0.015em;
}

.hero-copy h1::after {
  content: '';
  display: block;
  width: 58px;
  height: 5px;
  margin: 20px auto 0;
  border-radius: 99px;
  background: linear-gradient(90deg, var(--accent), var(--accent-bright));
}

.hero-quote {
  margin-top: 20px;
  color: var(--text-soft);
  font-family: var(--font-serif);
  font-size: clamp(16px, 1.9vw, 21px);
  line-height: 1.85;
  letter-spacing: 0.05em;
}

.hero-quote p {
  margin: 0;
}

.hero-description {
  max-width: 440px;
  margin: 18px auto 0;
  color: var(--muted);
  font-size: 14.5px;
}

.hero-actions {
  display: flex;
  justify-content: center;
  gap: 12px;
  margin-top: 26px;
}

.hero-primary,
.hero-secondary {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 11px 22px;
  border-radius: 99px;
  font-size: 14px;
  font-weight: 750;
  transition: transform 0.2s ease, box-shadow 0.2s ease, background 0.2s ease;
}

.hero-primary {
  color: var(--accent-contrast);
  background: var(--accent);
  box-shadow: var(--shadow-accent);
}

.hero-secondary {
  border: 1px solid var(--line-strong);
  background: var(--surface);
}

.hero-primary:hover,
.hero-secondary:hover {
  transform: translateY(-2px);
}

.hero-secondary:hover {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.hero-dot {
  position: absolute;
  border-radius: 50%;
  pointer-events: none;
}

.dot-one {
  top: 60px;
  left: 9%;
  width: 12px;
  height: 12px;
  background: var(--accent);
  opacity: 0.75;
}

.dot-two {
  right: 8%;
  bottom: 40px;
  width: 7px;
  height: 7px;
  background: var(--success);
  opacity: 0.6;
}

.home-content {
  padding-top: 14px;
  padding-bottom: 20px;
}

.home-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 316px;
  gap: 34px;
  align-items: start;
}

.article-list {
  display: flex;
  flex-direction: column;
  gap: 24px;
}

.loading-placeholder {
  min-height: 360px;
  border-radius: var(--radius-lg);
  background: var(--surface-soft);
  animation: soft-pulse 1.4s ease infinite;
}

.clear-search {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 8px 13px;
  border: 1px solid var(--line);
  border-radius: 99px;
  color: var(--muted);
  background: var(--surface);
  font-size: 13px;
  cursor: pointer;
}

.head-actions {
  display: flex;
  align-items: center;
  gap: 9px;
  flex-wrap: wrap;
}

.clear-search:hover {
  color: var(--accent-strong);
  border-color: var(--accent);
}

.sidebar {
  display: flex;
  flex-direction: column;
  gap: 20px;
  position: sticky;
  top: calc(var(--header-height) + 22px);
}

.sidebar-card {
  padding: 22px;
}

.author-card {
  text-align: center;
}

.author-top {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  margin-bottom: 13px;
}

.author-status {
  padding: 3px 11px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 11.5px;
  font-weight: 650;
  letter-spacing: 0.03em;
}

.author-card h3 {
  margin: 0 0 8px;
  font-family: var(--font-serif);
  font-size: 21px;
}

.author-card p {
  margin: 0;
  color: var(--muted);
  font-size: 13.5px;
  line-height: 1.75;
}

.author-tags {
  display: flex;
  justify-content: center;
  gap: 7px;
  margin-top: 15px;
}

.author-tags span {
  padding: 4px 10px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 12px;
  font-weight: 650;
}

.sidebar-title {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 14px;
}

.sidebar-title h3 {
  margin: 0;
  font-size: 16px;
  font-weight: 800;
}

.sidebar-title > span {
  display: inline-grid;
  place-items: center;
  min-width: 25px;
  height: 23px;
  padding: 0 7px;
  border-radius: 99px;
  color: var(--muted);
  background: var(--surface-soft);
  font-size: 12px;
}

.sidebar-title a {
  color: var(--accent-strong);
  font-size: 12.5px;
  font-weight: 650;
}

.category-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.category-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 9px 10px;
  border: 0;
  border-radius: 10px;
  color: var(--text);
  background: transparent;
  cursor: pointer;
  text-align: left;
  transition: background 0.2s ease, transform 0.2s ease;
}

.category-item:hover {
  background: var(--surface-soft);
  transform: translateX(2px);
}

.category-icon {
  display: inline-grid;
  place-items: center;
  width: 29px;
  height: 29px;
  border-radius: 9px;
  background: var(--surface-soft);
  font-size: 15px;
}

.category-item:hover .category-icon {
  background: var(--accent-soft);
}

.category-name {
  flex: 1;
  font-size: 14px;
  font-weight: 650;
}

.category-item small {
  color: var(--muted);
  font-size: 12px;
}

.tag-cloud {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.cloud-tag {
  padding: 5px 10px;
  border: 1px solid var(--line);
  border-radius: 8px;
  color: var(--text-soft);
  background: transparent;
  font-size: 12.5px;
  cursor: pointer;
  transition: all 0.2s ease;
}

.cloud-tag:hover {
  color: var(--accent-strong);
  border-color: var(--accent);
  background: var(--accent-soft);
}

.cloud-tag small {
  color: var(--muted);
  font-size: 10px;
}

.sidebar-empty {
  margin: 0;
  font-size: 13px;
}

.mini-timeline {
  display: flex;
  flex-direction: column;
  gap: 15px;
}

.mini-timeline-item {
  display: flex;
  gap: 11px;
  align-items: flex-start;
}

.mini-dot {
  flex: 0 0 auto;
  width: 8px;
  height: 8px;
  margin-top: 6px;
  border-radius: 50%;
  background: #6d9db6;
  box-shadow: 0 0 0 4px color-mix(in srgb, #6d9db6 16%, transparent);
}

.mini-timeline-item.success .mini-dot {
  background: var(--success);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--success) 16%, transparent);
}

.mini-timeline-item.warning .mini-dot {
  background: var(--accent);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 16%, transparent);
}

.mini-timeline-item.error .mini-dot {
  background: var(--danger);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--danger) 16%, transparent);
}

.mini-timeline-item div {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.mini-timeline-item strong {
  font-size: 13.5px;
  font-weight: 650;
  line-height: 1.45;
}

.mini-timeline-item small {
  color: var(--muted);
  font-size: 11.5px;
}

@media (max-width: 1040px) {
  .home-layout {
    grid-template-columns: minmax(0, 1fr) 280px;
    gap: 24px;
  }

  .hero-inner {
    grid-template-columns: 0.7fr 1.1fr 0.7fr;
  }

  .hero-art {
    height: 370px;
  }
}

@media (max-width: 860px) {
  .hero {
    padding-top: 34px;
  }

  .hero-inner {
    grid-template-columns: 1fr;
    min-height: auto;
    gap: 0;
  }

  .hero-art {
    display: none;
  }

  .hero-copy {
    padding: 24px 0 12px;
  }

  .hero-actions {
    margin-top: 22px;
  }

  .home-layout {
    grid-template-columns: 1fr;
  }

  .sidebar {
    position: static;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    order: 2;
  }

  .author-card {
    grid-column: 1 / -1;
  }
}

@media (max-width: 600px) {
  .hero-copy h1 {
    font-size: 48px;
  }

  .hero-quote {
    font-size: 16px;
  }

  .sidebar {
    grid-template-columns: 1fr;
  }

  .author-card {
    grid-column: auto;
  }
}
</style>
