<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { CalendarOutline } from '@vicons/ionicons5'
import { articleApi } from '@/api'
import type { ArchiveYear } from '@/types'
import { formatDate } from '@/utils/format'

const router = useRouter()
const loading = ref(true)
const archives = ref<ArchiveYear[]>([])
const totalCount = computed(() => archives.value.reduce((sum, year) => sum + year.count, 0))

onMounted(async () => {
  try {
    archives.value = await articleApi.archives()
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="archive-view narrow-container">
    <header class="archive-head fade-up">
      <p class="eyebrow">ARCHIVE</p>
      <h1>文章归档</h1>
      <p>共 {{ totalCount }} 篇公开文章，按发布时间整理。</p>
    </header>

    <n-spin :show="loading">
      <div v-if="archives.length" class="archive-list">
        <section v-for="year in archives" :key="year.year" class="archive-year glass-card">
          <div class="year-head">
            <h2>{{ year.year }}</h2>
            <span>{{ year.count }} 篇</span>
          </div>
          <div v-for="month in year.months" :key="month.month" class="archive-month">
            <h3>{{ String(month.month).padStart(2, '0') }} 月</h3>
            <div class="month-articles">
              <button
                v-for="article in month.articles"
                :key="article.id"
                type="button"
                class="archive-article"
                @click="router.push({ name: 'article', params: { id: article.slug || article.id } })"
              >
                <span class="archive-date"><n-icon :component="CalendarOutline" /> {{ formatDate(article.publish_time).slice(5) }}</span>
                <strong>{{ article.title }}</strong>
                <span class="archive-arrow">→</span>
              </button>
            </div>
          </div>
        </section>
      </div>
      <div v-else-if="!loading" class="empty-state">
        <strong>还没有公开文章</strong>
        <span>等到第一篇文章发布后，这里会自动生成归档。</span>
      </div>
    </n-spin>
  </div>
</template>

<style scoped>
.archive-view { padding-top: 34px; padding-bottom: 20px; }
.archive-head { margin-bottom: 26px; }
.archive-head h1 { margin: 6px 0 8px; font-family: var(--font-serif); font-size: clamp(34px, 5vw, 50px); line-height: 1.15; }
.archive-head > p:last-child { margin: 0; color: var(--muted); }
.archive-list { display: flex; flex-direction: column; gap: 22px; }
.archive-year { padding: 26px 30px; }
.year-head { display: flex; align-items: center; justify-content: space-between; padding-bottom: 13px; border-bottom: 1px solid var(--line); }
.year-head h2 { margin: 0; font-family: var(--font-serif); font-size: 32px; color: var(--accent-strong); }
.year-head span { color: var(--muted); font-size: 13px; }
.archive-month { padding-top: 16px; }
.archive-month h3 { margin: 0 0 8px; color: var(--muted); font-size: 13px; font-weight: 800; letter-spacing: 0.08em; }
.month-articles { display: flex; flex-direction: column; }
.archive-article { display: flex; align-items: center; gap: 12px; width: 100%; padding: 11px 8px; border: 0; border-bottom: 1px dashed var(--line); color: inherit; background: transparent; cursor: pointer; text-align: left; transition: background 0.2s ease, padding 0.2s ease; }
.archive-article:last-child { border-bottom: 0; }
.archive-article:hover { padding-left: 13px; background: var(--surface-soft); }
.archive-date { display: inline-flex; align-items: center; gap: 4px; flex: 0 0 74px; color: var(--muted); font-size: 12px; }
.archive-article strong { flex: 1; font-family: var(--font-serif); font-size: 16px; font-weight: 700; }
.archive-arrow { color: var(--accent-strong); opacity: 0; transition: opacity 0.2s ease; }
.archive-article:hover .archive-arrow { opacity: 1; }
@media (max-width: 600px) { .archive-year { padding: 20px 17px; } .archive-article { flex-wrap: wrap; gap: 3px 9px; } .archive-date { flex-basis: auto; } .archive-article strong { flex-basis: 100%; order: 3; } }
</style>
