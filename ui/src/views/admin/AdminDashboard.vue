<script setup lang="ts">
import { computed, onMounted, ref, type Component } from 'vue'
import { useRouter } from 'vue-router'
import {
  ChatbubbleEllipsesOutline,
  CreateOutline,
  DocumentTextOutline,
  EyeOutline,
  HeartOutline,
  LayersOutline,
  PeopleOutline,
  SettingsOutline,
  TimeOutline,
} from '@vicons/ionicons5'
import { dashboardApi, timelineApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import type { DashboardData, TimelineItem } from '@/types'
import { formatDate, formatDateTime, formatCount } from '@/utils/format'

interface StatCard {
  label: string
  value: string
  hint: string
  icon: Component
  tone: string
}

const router = useRouter()
const auth = useAuthStore()
const loading = ref(true)
const data = ref<DashboardData | null>(null)
const timeline = ref<TimelineItem[]>([])

const greeting = computed(() => {
  const hour = new Date().getHours()
  if (hour < 6) return '夜深了'
  if (hour < 12) return '上午好'
  if (hour < 18) return '下午好'
  return '晚上好'
})

const statCards = computed<StatCard[]>(() => {
  const stats = data.value?.stats
  if (!stats) return []
  const cards: StatCard[] = [
    { label: '文章总数', value: formatCount(stats.articles_total), hint: `已发布 ${stats.articles_published} · 定时 ${stats.articles_scheduled} · 回收站 ${stats.articles_trash}`, icon: DocumentTextOutline, tone: 'amber' },
    { label: '草稿箱', value: formatCount(stats.articles_draft), hint: '等待继续完成', icon: CreateOutline, tone: 'slate' },
    { label: '累计浏览', value: formatCount(stats.views_total), hint: '所有文章浏览量', icon: EyeOutline, tone: 'blue' },
    { label: '收获喜欢', value: formatCount(stats.likes_total), hint: '读者点下的喜欢', icon: HeartOutline, tone: 'rose' },
    { label: '评论总数', value: formatCount(stats.comments_total), hint: `待审核 ${stats.comments_pending} · 分类 ${stats.categories_total} · 标签 ${stats.tags_total}`, icon: ChatbubbleEllipsesOutline, tone: 'green' },
    { label: '邮件订阅', value: formatCount(stats.subscribers_total), hint: '已确认订阅的读者', icon: TimeOutline, tone: 'rose' },
  ]
  if (stats.users_total !== null) {
    cards.push({ label: '注册用户', value: formatCount(stats.users_total), hint: '含管理员与普通用户', icon: PeopleOutline, tone: 'violet' })
  }
  return cards
})

const trendMax = computed(() => {
  const rows = data.value?.trends || []
  return {
    views: Math.max(1, ...rows.map((row) => row.views)),
    comments: Math.max(1, ...rows.map((row) => row.comments)),
    articles: Math.max(1, ...rows.map((row) => row.articles)),
  }
})

onMounted(async () => {
  try {
    const [dashboardResult, timelineResult] = await Promise.allSettled([dashboardApi.get(), timelineApi.list()])
    if (dashboardResult.status === 'fulfilled') data.value = dashboardResult.value
    if (timelineResult.status === 'fulfilled') timeline.value = timelineResult.value.slice(0, 4)
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="admin-page dashboard-page">
    <section class="welcome-panel">
      <div>
        <p class="welcome-kicker">WELCOME BACK, {{ auth.user?.username?.toUpperCase() || 'ADMIN' }}</p>
        <h1>{{ greeting }}，{{ auth.displayName || '朋友' }}。</h1>
        <p>{{ auth.hasPermission('article:manage') ? '站点今天也在正常运转，看看最近发生了什么。' : '继续写下你的想法，管理好自己的文章。' }}</p>
      </div>
      <div class="welcome-actions">
        <n-button v-if="auth.hasPermission('article:write')" type="primary" size="large" @click="router.push('/admin/articles/new')">
          <template #icon><n-icon :component="CreateOutline" /></template>
          开始写文章
        </n-button>
        <n-button v-if="auth.hasPermission('settings:manage')" size="large" @click="router.push('/admin/settings')">
          <template #icon><n-icon :component="SettingsOutline" /></template>
          站点设置
        </n-button>
      </div>
      <span class="welcome-ring ring-one"></span>
      <span class="welcome-ring ring-two"></span>
    </section>

    <n-spin :show="loading">
      <div v-if="data" class="stats-grid">
        <article v-for="card in statCards" :key="card.label" class="stat-card admin-panel" :class="card.tone">
          <span class="stat-icon"><n-icon :size="22" :component="card.icon" /></span>
          <div>
            <p>{{ card.label }}</p>
            <strong>{{ card.value }}</strong>
            <small>{{ card.hint }}</small>
          </div>
        </article>
      </div>

      <section v-if="data?.trends?.length" class="admin-panel trend-panel">
        <div class="admin-panel-title">
          <h2>最近 14 天趋势</h2>
          <div class="trend-legend">
            <span><i class="views"></i>浏览</span>
            <span><i class="comments"></i>评论</span>
            <span><i class="articles"></i>新文章</span>
          </div>
        </div>
        <div class="trend-chart">
          <div
            v-for="day in data.trends"
            :key="day.date"
            class="trend-col"
            :title="`${day.date}：浏览 ${day.views}，评论 ${day.comments}，文章 ${day.articles}，点赞 ${day.likes}`"
          >
            <div class="trend-bars">
              <span class="bar views" :style="{ height: `${Math.max(2, (day.views / trendMax.views) * 100)}%` }"></span>
              <span class="bar comments" :style="{ height: `${Math.max(2, (day.comments / trendMax.comments) * 100)}%` }"></span>
              <span class="bar articles" :style="{ height: `${Math.max(2, (day.articles / trendMax.articles) * 100)}%` }"></span>
            </div>
            <small>{{ day.date.slice(5) }}</small>
          </div>
        </div>
      </section>

      <div v-if="data" class="dashboard-grid">
        <section class="admin-panel recent-articles">
          <div class="admin-panel-title">
            <h2>最近编辑的文章</h2>
            <n-button text type="primary" @click="router.push('/admin/articles')">查看全部</n-button>
          </div>
          <div v-if="data.recent_articles.length" class="recent-article-list">
            <button
              v-for="article in data.recent_articles"
              :key="article.id"
              type="button"
              class="recent-article"
              @click="router.push(`/admin/articles/${article.id}/edit`)"
            >
              <span class="article-dot" :class="{ draft: article.status === 0 }"></span>
              <span class="recent-article-main">
                <strong>{{ article.title }}</strong>
                <small>{{ article.category_name }} · 更新于 {{ formatDateTime(article.update_time) }}</small>
              </span>
              <span class="status-pill" :class="article.status === 1 ? 'published' : article.status === 2 ? 'scheduled' : 'draft'">
                {{ article.status === 1 ? '已发布' : article.status === 2 ? '定时' : '草稿' }}
              </span>
            </button>
          </div>
          <div v-else class="mini-empty">
            <n-icon :size="28" :component="DocumentTextOutline" />
            <span>还没有文章，点击上方「开始写文章」创建第一篇。</span>
          </div>
        </section>

        <section v-if="auth.hasPermission('comment:manage')" class="admin-panel recent-comments">
          <div class="admin-panel-title">
            <h2>最新留言</h2>
            <n-button v-if="auth.hasPermission('comment:manage')" text type="primary" @click="router.push('/admin/comments')">
              管理评论
            </n-button>
          </div>
          <div v-if="data.recent_comments.length" class="comment-feed">
            <div v-for="comment in data.recent_comments" :key="comment.id" class="comment-feed-item">
              <div class="feed-head">
                <strong>{{ comment.author_name }}</strong>
                <span>{{ formatDateTime(comment.created_at) }}</span>
              </div>
              <p>{{ comment.content }}</p>
              <RouterLink :to="{ name: 'article', params: { id: comment.article_id } }">
                来自《{{ comment.article_title }}》
              </RouterLink>
            </div>
          </div>
          <div v-else class="mini-empty">
            <n-icon :size="28" :component="ChatbubbleEllipsesOutline" />
            <span>暂时还没有读者留言。</span>
          </div>
        </section>

        <section v-if="auth.hasPermission('timeline:manage')" class="admin-panel recent-timeline">
          <div class="admin-panel-title">
            <h2>最近动态</h2>
            <n-button text type="primary" @click="router.push('/admin/timeline')">管理时间线</n-button>
          </div>
          <div v-if="timeline.length" class="timeline-feed">
            <div v-for="item in timeline" :key="item.id" class="timeline-feed-item" :class="item.type">
              <span class="timeline-bullet"></span>
              <div>
                <strong>{{ item.title }}</strong>
                <p v-if="item.content">{{ item.content }}</p>
                <small>{{ formatDate(item.time) }}</small>
              </div>
            </div>
          </div>
          <div v-else class="mini-empty">
            <n-icon :size="28" :component="TimeOutline" />
            <span>时间线上还没有记录。</span>
          </div>
        </section>

        <section v-if="auth.hasPermission('category:manage') || auth.hasPermission('tag:manage')" class="admin-panel quick-panel">
          <div class="admin-panel-title">
            <h2>内容整理</h2>
          </div>
          <div class="quick-links">
            <button v-if="auth.hasPermission('category:manage')" type="button" @click="router.push('/admin/categories')">
              <n-icon :size="22" :component="LayersOutline" />
              <span><strong>分类管理</strong><small>整理文章归档结构</small></span>
            </button>
            <button v-if="auth.hasPermission('tag:manage')" type="button" @click="router.push('/admin/tags')">
              <n-icon :size="22" :component="HeartOutline" />
              <span><strong>标签管理</strong><small>重命名或清理标签</small></span>
            </button>
          </div>
        </section>
      </div>
    </n-spin>
  </div>
</template>

<style scoped>
.welcome-panel {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 22px;
  flex-wrap: wrap;
  overflow: hidden;
  padding: 34px 36px;
  border-radius: var(--radius-lg);
  color: #fff8e8;
  background:
    radial-gradient(circle at 86% 20%, rgba(var(--accent-rgb), 0.28), transparent 15rem),
    linear-gradient(135deg, #202a22 0%, #1a211b 55%, #131913 100%);
  box-shadow: var(--shadow-md);
}

.welcome-panel > div {
  position: relative;
  z-index: 1;
}

.welcome-kicker {
  margin: 0 0 7px;
  color: #eccb70;
  font-size: 10.5px;
  font-weight: 800;
  letter-spacing: 0.18em;
}

.welcome-panel h1 {
  margin: 0 0 8px;
  font-family: var(--font-serif);
  font-size: clamp(25px, 3.3vw, 36px);
  font-weight: 850;
}

.welcome-panel p:last-child {
  margin: 0;
  color: rgba(255, 248, 232, 0.68);
  font-size: 14px;
}

.welcome-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.welcome-actions :deep(.n-button:not(.n-button--primary-type)) {
  color: #fff5df;
  border-color: rgba(255, 245, 223, 0.25);
  background: rgba(255, 255, 255, 0.06);
}

.welcome-ring {
  position: absolute;
  border: 1px solid rgba(var(--accent-rgb), 0.18);
  border-radius: 50%;
  pointer-events: none;
}

.ring-one {
  right: 80px;
  top: -120px;
  width: 280px;
  height: 280px;
}

.ring-two {
  right: 20px;
  bottom: -170px;
  width: 320px;
  height: 320px;
}

.stats-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 17px;
  margin-top: 22px;
}

.trend-panel {
  margin-top: 20px;
}

.trend-legend {
  display: flex;
  gap: 13px;
  color: var(--muted);
  font-size: 11.5px;
}

.trend-legend span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.trend-legend i {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 50%;
}

.trend-legend i.views,
.bar.views {
  background: var(--accent);
}

.trend-legend i.comments,
.bar.comments {
  background: #5e9c83;
}

.trend-legend i.articles,
.bar.articles {
  background: #7a8db8;
}

.trend-chart {
  display: grid;
  grid-template-columns: repeat(14, minmax(0, 1fr));
  gap: 8px;
  height: 150px;
  padding-top: 6px;
}

.trend-col {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  height: 100%;
  min-width: 0;
}

.trend-bars {
  display: flex;
  align-items: flex-end;
  justify-content: center;
  gap: 3px;
  flex: 1;
  width: 100%;
  padding: 4px 3px 0;
  border-radius: 7px 7px 0 0;
  background: var(--surface-soft);
}

.trend-bars .bar {
  flex: 1;
  max-width: 8px;
  border-radius: 3px 3px 0 0;
  transition: height 0.25s ease;
}

.trend-col small {
  color: var(--muted);
  font-size: 9.5px;
  white-space: nowrap;
}

@media (max-width: 650px) {
  .trend-panel {
    overflow-x: auto;
  }

  .trend-chart {
    min-width: 520px;
  }
}

.stat-card {
  display: flex;
  align-items: flex-start;
  gap: 14px;
  padding: 20px;
}

.stat-icon {
  display: inline-grid;
  flex: 0 0 auto;
  place-items: center;
  width: 45px;
  height: 45px;
  border-radius: 13px;
  color: #8c6410;
  background: #fff0c7;
}

.stat-card.blue .stat-icon {
  color: #376f8c;
  background: #e3f0f6;
}

.stat-card.rose .stat-icon {
  color: #a85361;
  background: #f8e5e8;
}

.stat-card.green .stat-icon {
  color: #3f7954;
  background: #e3f1e6;
}

.stat-card.slate .stat-icon {
  color: #59675b;
  background: #e8ede7;
}

.stat-card.violet .stat-icon {
  color: #7260a6;
  background: #ece7f8;
}

:global([data-theme='dark']) .stat-icon {
  filter: saturate(0.75) brightness(0.82);
}

.stat-card p {
  margin: 0 0 4px;
  color: var(--muted);
  font-size: 12.5px;
  font-weight: 650;
}

.stat-card strong {
  display: block;
  margin-bottom: 3px;
  font-family: var(--font-serif);
  font-size: 28px;
  line-height: 1.1;
}

.stat-card small {
  color: var(--muted);
  font-size: 11.5px;
}

.dashboard-grid {
  display: grid;
  grid-template-columns: 1.35fr 1fr;
  gap: 20px;
  margin-top: 20px;
}

.recent-timeline,
.quick-panel {
  grid-column: span 1;
}

.recent-article-list,
.comment-feed,
.timeline-feed {
  display: flex;
  flex-direction: column;
}

.recent-article {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  padding: 12px 4px;
  border: 0;
  border-bottom: 1px solid var(--line);
  color: inherit;
  background: transparent;
  cursor: pointer;
  text-align: left;
}

.recent-article:last-child {
  border-bottom: 0;
}

.recent-article:hover .recent-article-main strong {
  color: var(--accent-strong);
}

.article-dot {
  flex: 0 0 auto;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--success);
}

.article-dot.draft {
  background: var(--accent);
}

.recent-article-main {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  gap: 2px;
}

.recent-article-main strong {
  overflow: hidden;
  font-size: 14px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.recent-article-main small {
  color: var(--muted);
  font-size: 11.5px;
}

.status-pill {
  flex: 0 0 auto;
  padding: 3px 9px;
  border-radius: 99px;
  font-size: 11px;
  font-weight: 700;
}

.status-pill.published {
  color: var(--success);
  background: color-mix(in srgb, var(--success) 12%, transparent);
}

.status-pill.draft {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.status-pill.scheduled {
  color: #376f8c;
  background: #e3f0f6;
}

.comment-feed-item {
  padding: 12px 0;
  border-bottom: 1px solid var(--line);
}

.comment-feed-item:last-child {
  border-bottom: 0;
}

.feed-head {
  display: flex;
  justify-content: space-between;
  gap: 10px;
  font-size: 12.5px;
}

.feed-head span {
  color: var(--muted);
  font-size: 11.5px;
}

.comment-feed-item p {
  display: -webkit-box;
  overflow: hidden;
  margin: 5px 0;
  color: var(--text-soft);
  font-size: 13.5px;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.comment-feed-item a {
  color: var(--accent-strong);
  font-size: 12px;
}

.timeline-feed-item {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 10px 0;
}

.timeline-bullet {
  flex: 0 0 auto;
  width: 9px;
  height: 9px;
  margin-top: 6px;
  border-radius: 50%;
  background: #6d9db6;
  box-shadow: 0 0 0 4px color-mix(in srgb, #6d9db6 15%, transparent);
}

.timeline-feed-item.success .timeline-bullet {
  background: var(--success);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--success) 15%, transparent);
}

.timeline-feed-item.warning .timeline-bullet {
  background: var(--accent);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 15%, transparent);
}

.timeline-feed-item.error .timeline-bullet {
  background: var(--danger);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--danger) 15%, transparent);
}

.timeline-feed-item strong {
  font-size: 13.5px;
}

.timeline-feed-item p {
  margin: 3px 0;
  color: var(--muted);
  font-size: 12.5px;
}

.timeline-feed-item small {
  color: var(--muted);
  font-size: 11.5px;
}

.quick-links {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.quick-links button {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 15px;
  border: 1px solid var(--line);
  border-radius: 13px;
  color: var(--text);
  background: var(--surface-soft);
  cursor: pointer;
  text-align: left;
  transition: border-color 0.2s ease, transform 0.2s ease;
}

.quick-links button:hover {
  border-color: var(--accent);
  transform: translateY(-2px);
}

.quick-links span {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.quick-links strong {
  font-size: 13.5px;
}

.quick-links small {
  color: var(--muted);
  font-size: 11.5px;
}

.mini-empty {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 110px;
  color: var(--muted);
  font-size: 13px;
}

@media (max-width: 1100px) {
  .stats-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .dashboard-grid {
    grid-template-columns: 1fr;
  }

  .recent-timeline,
  .quick-panel {
    grid-column: auto;
  }
}

@media (max-width: 600px) {
  .welcome-panel {
    padding: 25px 22px;
  }

  .stats-grid {
    grid-template-columns: 1fr;
  }
}
</style>
