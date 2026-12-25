<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowBackOutline, EyeOutline, HeartOutline, ReaderOutline } from '@vicons/ionicons5'
import ArticleCard from '@/components/ArticleCard.vue'
import UserAvatar from '@/components/UserAvatar.vue'
import { articleApi, authorApi } from '@/api'
import type { ArticleCard as ArticleCardType, AuthorProfile, PageData } from '@/types'
import { formatCount, formatDate } from '@/utils/format'

const PAGE_SIZE = 6
const route = useRoute()
const router = useRouter()
const loading = ref(true)
const author = ref<AuthorProfile | null>(null)
const articles = ref<PageData<ArticleCardType>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const authorId = computed(() => Number(route.params.id))
const page = computed(() => Math.max(1, Number(route.query.page) || 1))
const totalPages = computed(() => Math.max(1, Math.ceil(articles.value.total / PAGE_SIZE)))

async function load() {
  loading.value = true
  try {
    const [profileResult, listResult] = await Promise.all([
      authorApi.get(authorId.value),
      articleApi.list({ author_id: authorId.value, page: page.value, size: PAGE_SIZE }),
    ])
    author.value = profileResult
    articles.value = listResult
  } catch {
    author.value = null
  } finally {
    loading.value = false
  }
}

watch(() => [route.params.id, route.query.page], load, { immediate: true })

function changePage(nextPage: number) {
  router.push({ name: 'author', params: { id: authorId.value }, query: nextPage > 1 ? { page: String(nextPage) } : {} })
}
</script>

<template>
  <div class="author-view page-container">
    <n-spin :show="loading">
      <template v-if="author">
        <header class="author-hero glass-card fade-up">
          <RouterLink to="/" class="back-link"><n-icon :component="ArrowBackOutline" /> 返回首页</RouterLink>
          <div class="author-main">
            <UserAvatar :src="author.avatar" :name="author.nickname || author.username" :size="86" />
            <div class="author-copy">
              <p class="eyebrow">AUTHOR</p>
              <h1>{{ author.nickname || author.username }}</h1>
              <p class="author-handle">@{{ author.username }} · {{ formatDate(author.joined_at) }} 加入</p>
            </div>
            <div class="author-stats">
              <div><n-icon :component="ReaderOutline" /><strong>{{ author.article_count }}</strong><span>公开文章</span></div>
              <div><n-icon :component="EyeOutline" /><strong>{{ formatCount(author.total_views) }}</strong><span>累计浏览</span></div>
              <div><n-icon :component="HeartOutline" /><strong>{{ formatCount(author.total_likes) }}</strong><span>收获喜欢</span></div>
            </div>
          </div>
        </header>

        <div class="section-head" style="margin-top: 30px">
          <div>
            <p class="eyebrow">ARTICLES</p>
            <h2 class="section-title">{{ author.nickname || author.username }} 的文章</h2>
            <p class="section-subtitle">共 {{ articles.total }} 篇公开文章。</p>
          </div>
        </div>

        <div v-if="articles.items.length" class="author-grid">
          <ArticleCard v-for="item in articles.items" :key="item.id" :article="item" />
        </div>
        <div v-else class="empty-state">
          <strong>还没有公开文章</strong>
          <span>这个作者正在酝酿第一篇作品。</span>
        </div>
        <div v-if="articles.total > PAGE_SIZE" class="pagination-row">
          <n-pagination :page="page" :page-count="totalPages" round @update:page="changePage" />
        </div>
      </template>
      <div v-else-if="!loading" class="empty-state author-missing">
        <strong>作者不存在</strong>
        <span>这个账号可能已经被删除。</span>
        <n-button style="margin-top: 14px" @click="router.push('/')">回到首页</n-button>
      </div>
    </n-spin>
  </div>
</template>

<style scoped>
.author-view { padding-top: 32px; padding-bottom: 20px; }
.author-hero { padding: 26px 32px 30px; margin-bottom: 26px; }
.back-link { display: inline-flex; align-items: center; gap: 5px; margin-bottom: 18px; color: var(--muted); font-size: 13px; }
.back-link:hover { color: var(--accent-strong); }
.author-main { display: flex; align-items: center; gap: 20px; flex-wrap: wrap; }
.author-copy { flex: 1; min-width: 180px; }
.author-copy h1 { margin: 4px 0 2px; font-family: var(--font-serif); font-size: clamp(28px, 4vw, 40px); line-height: 1.2; }
.author-handle { margin: 0; color: var(--muted); font-size: 13px; }
.author-stats { display: flex; gap: 11px; flex-wrap: wrap; }
.author-stats div { display: grid; grid-template-columns: auto auto; align-items: center; gap: 0 6px; min-width: 102px; padding: 11px 14px; border-radius: 13px; background: var(--surface-soft); }
.author-stats div :deep(svg) { grid-row: span 2; color: var(--accent-strong); }
.author-stats strong { font-family: var(--font-serif); font-size: 19px; line-height: 1.1; }
.author-stats span { color: var(--muted); font-size: 11px; }
.author-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 24px; }
.author-missing { margin-top: 30px; }
@media (max-width: 760px) { .author-grid { grid-template-columns: 1fr; } .author-hero { padding: 21px 19px; } }
</style>
