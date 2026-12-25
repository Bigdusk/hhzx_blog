<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowBackOutline, FolderOpenOutline, PricetagsOutline } from '@vicons/ionicons5'
import ArticleCard from '@/components/ArticleCard.vue'
import { articleApi, categoryApi, tagApi } from '@/api'
import type { ArticleCard as ArticleCardType, CategoryItem, PageData, TagItem } from '@/types'

const PAGE_SIZE = 6
const route = useRoute()
const router = useRouter()

const meta = ref<CategoryItem | TagItem | null>(null)
const loading = ref(true)
const pageData = ref<PageData<ArticleCardType>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })

const mode = computed<'category' | 'tag'>(() => (route.name === 'category' ? 'category' : 'tag'))
const itemId = computed(() => Number(route.params.id))
const page = computed(() => Math.max(1, Number(route.query.page) || 1))
const totalPages = computed(() => Math.max(1, Math.ceil(pageData.value.total / PAGE_SIZE)))
const heading = computed(() => {
  if (!meta.value) return mode.value === 'category' ? '分类文章' : '标签文章'
  if (mode.value === 'category') return (meta.value as CategoryItem).name
  return `#${meta.value.name}`
})

async function loadMeta() {
  try {
    const list = mode.value === 'category' ? await categoryApi.list() : await tagApi.list()
    meta.value = list.find((item) => Number(item.id) === itemId.value) || null
  } catch {
    meta.value = null
  }
}

async function loadArticles() {
  loading.value = true
  try {
    pageData.value = await articleApi.list({
      page: page.value,
      size: PAGE_SIZE,
      ...(mode.value === 'category' ? { category_id: itemId.value } : { tag_id: itemId.value }),
    })
  } finally {
    loading.value = false
  }
}

watch(
  () => [route.fullPath],
  () => {
    loadMeta()
    loadArticles()
  },
  { immediate: true },
)

function changePage(nextPage: number) {
  router.push({ name: route.name as string, params: { id: itemId.value }, query: nextPage > 1 ? { page: String(nextPage) } : {} })
}
</script>

<template>
  <div class="catalog-view page-container">
    <header class="catalog-hero glass-card fade-up">
      <RouterLink to="/" class="back-link"><n-icon :component="ArrowBackOutline" /> 返回首页</RouterLink>
      <div class="catalog-title-row">
        <span class="catalog-icon">
          <n-icon v-if="mode === 'category'" :size="28" :component="FolderOpenOutline" />
          <n-icon v-else :size="28" :component="PricetagsOutline" />
        </span>
        <div>
          <p class="eyebrow">{{ mode === 'category' ? 'CATEGORY' : 'TAG' }}</p>
          <h1>
            <template v-if="mode === 'tag'">#</template>{{ heading }}
          </h1>
          <p>这里收录了该{{ mode === 'category' ? '分类' : '标签' }}下的全部公开文章，共 {{ pageData.total }} 篇。</p>
        </div>
      </div>
    </header>

    <n-spin :show="loading">
      <div v-if="pageData.items.length" class="catalog-grid">
        <ArticleCard v-for="article in pageData.items" :key="article.id" :article="article" />
      </div>
      <div v-else-if="!loading" class="empty-state">
        <strong>这里还是空的</strong>
        <span>暂时没有公开文章，去其他分类逛逛吧。</span>
        <n-button style="margin-top: 16px" @click="router.push('/')">回到首页</n-button>
      </div>
      <div v-else class="catalog-loading"></div>
    </n-spin>

    <div v-if="pageData.total > PAGE_SIZE" class="pagination-row">
      <n-pagination :page="page" :page-count="totalPages" round @update:page="changePage" />
    </div>
  </div>
</template>

<style scoped>
.catalog-view {
  padding-top: 32px;
  padding-bottom: 20px;
}

.catalog-hero {
  position: relative;
  overflow: hidden;
  padding: 30px 34px;
  margin-bottom: 28px;
}

.catalog-hero::after {
  content: '';
  position: absolute;
  top: -80px;
  right: -50px;
  width: 220px;
  height: 220px;
  border-radius: 50%;
  background: radial-gradient(circle, color-mix(in srgb, var(--accent) 26%, transparent), transparent 68%);
}

.back-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-bottom: 22px;
  color: var(--muted);
  font-size: 13px;
}

.back-link:hover {
  color: var(--accent-strong);
}

.catalog-title-row {
  display: flex;
  align-items: center;
  gap: 18px;
}

.catalog-icon {
  display: inline-grid;
  flex: 0 0 auto;
  place-items: center;
  width: 66px;
  height: 66px;
  border-radius: 20px;
  color: var(--accent-contrast);
  background: linear-gradient(145deg, var(--accent-bright), var(--accent));
  box-shadow: var(--shadow-accent);
}

.catalog-title-row h1 {
  margin: 4px 0 4px;
  font-family: var(--font-serif);
  font-size: clamp(29px, 4vw, 42px);
  line-height: 1.2;
}

.catalog-title-row p:last-child {
  margin: 0;
  color: var(--muted);
  font-size: 14px;
}

.catalog-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 24px;
}

.catalog-loading {
  min-height: 320px;
  border-radius: var(--radius-lg);
  background: var(--surface-soft);
  animation: soft-pulse 1.4s ease infinite;
}

@media (max-width: 820px) {
  .catalog-grid {
    grid-template-columns: 1fr;
  }

  .catalog-hero {
    padding: 23px 21px;
  }
}
</style>
