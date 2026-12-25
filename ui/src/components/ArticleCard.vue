<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { CalendarOutline, EyeOutline, HeartOutline, TimeOutline } from '@vicons/ionicons5'
import type { ArticleCard as ArticleCardType } from '@/types'
import { formatDate, formatCount, safeHttpUrl } from '@/utils/format'
import { srcsetFor } from '@/utils/image'

const props = defineProps<{ article: ArticleCardType }>()
const router = useRouter()
const coverUrl = computed(() => safeHttpUrl(props.article.cover))
const responsiveEnabled = ref(true)
const coverSrcset = computed(() => (responsiveEnabled.value ? srcsetFor(coverUrl.value) : undefined))
function fallbackCover() {
  if (coverSrcset.value) responsiveEnabled.value = false
}
const articleDate = computed(() => formatDate(props.article.publish_time || props.article.update_time))

function openArticle() {
  router.push({ name: 'article', params: { id: props.article.slug || props.article.id } })
}

function openTag(tagId: number) {
  router.push({ name: 'tag', params: { id: tagId } })
}

function openAuthor() {
  if (props.article.author_id) {
    router.push({ name: 'author', params: { id: props.article.author_id } })
  }
}
</script>

<template>
  <article
    class="article-card glass-card"
    role="link"
    tabindex="0"
    :aria-label="`阅读文章：${article.title}`"
    @click="openArticle"
    @keydown.enter="openArticle"
  >
    <div v-if="coverUrl" class="article-cover">
      <img :src="coverUrl" :srcset="coverSrcset" sizes="(max-width: 760px) 100vw, 760px" :alt="article.title" loading="lazy" decoding="async" @error="fallbackCover" />
      <span class="cover-badge">{{ article.category_name }}</span>
    </div>

    <div class="article-body">
      <div class="article-topline">
        <span v-if="!coverUrl" class="category-pill">{{ article.category_name }}</span>
        <span class="article-date"><n-icon :component="CalendarOutline" /> {{ articleDate }}</span>
        <span v-if="article.status === 0" class="draft-badge">草稿</span>
        <span v-else-if="article.status === 2" class="draft-badge">定时</span>
      </div>

      <h2 class="article-title">{{ article.title }}</h2>
      <p class="article-summary">{{ article.summary || '这篇文章暂时没有摘要，点击阅读全文。' }}</p>

      <div class="article-footer">
        <div class="article-meta">
          <span><n-icon :component="EyeOutline" /> {{ formatCount(article.views) }}</span>
          <span><n-icon :component="HeartOutline" /> {{ formatCount(article.likes) }}</span>
          <span><n-icon :component="TimeOutline" /> {{ article.reading_minutes }} 分钟</span>
          <button type="button" class="author-name" @click.stop="openAuthor">{{ article.author_name }}</button>
        </div>
        <span class="read-more">阅读全文 <span aria-hidden="true">→</span></span>
      </div>

      <div v-if="article.tags.length" class="article-tags">
        <button
          v-for="tag in article.tags.slice(0, 5)"
          :key="tag.id"
          type="button"
          class="tag-chip"
          @click.stop="openTag(tag.id)"
        >
          # {{ tag.name }}
        </button>
      </div>
    </div>
  </article>
</template>

<style scoped>
.article-card {
  overflow: hidden;
  cursor: pointer;
  transition: transform 0.28s ease, box-shadow 0.28s ease, border-color 0.28s ease;
}

.article-card:hover,
.article-card:focus-visible {
  border-color: color-mix(in srgb, var(--accent) 55%, var(--line));
  box-shadow: var(--shadow-md);
  outline: none;
  transform: translateY(-4px);
}

.article-cover {
  position: relative;
  height: 240px;
  overflow: hidden;
  background: var(--surface-soft);
}

.article-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  transition: transform 0.6s cubic-bezier(0.2, 0.75, 0.25, 1);
}

.article-card:hover .article-cover img {
  transform: scale(1.035);
}

.cover-badge {
  position: absolute;
  top: 16px;
  left: 16px;
  padding: 5px 12px;
  border: 1px solid rgba(255, 255, 255, 0.35);
  border-radius: 99px;
  color: #fff;
  background: rgba(20, 25, 20, 0.55);
  font-size: 12px;
  font-weight: 700;
  backdrop-filter: blur(10px);
}

.article-body {
  padding: 25px 28px 24px;
}

.article-topline {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  margin-bottom: 10px;
  color: var(--muted);
  font-size: 12.5px;
}

.category-pill {
  padding: 3px 10px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-weight: 750;
}

.article-date {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.draft-badge {
  padding: 2px 8px;
  border-radius: 99px;
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  font-weight: 700;
}

.article-title {
  margin: 0;
  font-family: var(--font-serif);
  font-size: clamp(21px, 2.3vw, 26px);
  font-weight: 800;
  line-height: 1.35;
  letter-spacing: -0.015em;
  transition: color 0.2s ease;
}

.article-card:hover .article-title {
  color: var(--accent-strong);
}

.article-summary {
  display: -webkit-box;
  overflow: hidden;
  margin: 11px 0 18px;
  color: var(--text-soft);
  line-height: 1.75;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.article-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-top: 15px;
  border-top: 1px solid var(--line);
}

.article-meta {
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
  color: var(--muted);
  font-size: 12.5px;
}

.article-meta span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.article-meta .author-name {
  padding: 0;
  border: 0;
  color: var(--text-soft);
  background: transparent;
  font-weight: 650;
  cursor: pointer;
}

.article-meta .author-name:hover {
  color: var(--accent-strong);
}

.read-more {
  flex: 0 0 auto;
  color: var(--accent-strong);
  font-size: 13.5px;
  font-weight: 750;
}

.read-more span {
  display: inline-block;
  transition: transform 0.2s ease;
}

.article-card:hover .read-more span {
  transform: translateX(4px);
}

.article-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 15px;
}

.tag-chip {
  padding: 3px 9px;
  border: 0;
  border-radius: 7px;
  color: var(--muted);
  background: var(--surface-soft);
  font-size: 12px;
  cursor: pointer;
  transition: color 0.2s ease, background 0.2s ease;
}

.tag-chip:hover {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

@media (max-width: 640px) {
  .article-body {
    padding: 20px 19px;
  }

  .article-cover {
    height: 190px;
  }

  .article-footer {
    align-items: flex-start;
    flex-direction: column;
  }
}
</style>
