<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ArrowBackOutline } from '@vicons/ionicons5'
import { timelineApi } from '@/api'
import type { TimelineItem } from '@/types'
import { formatDateTime } from '@/utils/format'

const loading = ref(true)
const timeline = ref<TimelineItem[]>([])

onMounted(async () => {
  try {
    timeline.value = await timelineApi.list()
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="timeline-view narrow-container">
    <header class="timeline-head fade-up">
      <RouterLink to="/" class="back-link"><n-icon :component="ArrowBackOutline" /> 返回首页</RouterLink>
      <p class="eyebrow">MY FOOTPRINTS</p>
      <h1>时间线</h1>
      <p>一些阶段性的节点，记录这个博客和它的主人一起走过的路。</p>
    </header>

    <n-spin :show="loading">
      <div v-if="timeline.length" class="timeline-card glass-card">
        <n-timeline>
          <n-timeline-item
            v-for="item in timeline"
            :key="item.id"
            :type="item.type"
            :title="item.title"
            :content="item.content || undefined"
            :time="formatDateTime(item.time)"
            line-type="dashed"
          />
        </n-timeline>
      </div>
      <div v-else-if="!loading" class="empty-state">
        <strong>还没有时间线记录</strong>
        <span>等下一个值得纪念的日子，再写下来。</span>
      </div>
    </n-spin>
  </div>
</template>

<style scoped>
.timeline-view {
  padding-top: 34px;
  padding-bottom: 20px;
}

.timeline-head {
  margin-bottom: 26px;
}

.back-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-bottom: 26px;
  color: var(--muted);
  font-size: 13px;
}

.back-link:hover {
  color: var(--accent-strong);
}

.timeline-head h1 {
  margin: 6px 0 8px;
  font-family: var(--font-serif);
  font-size: clamp(34px, 5vw, 50px);
  line-height: 1.15;
}

.timeline-head > p:last-child {
  margin: 0;
  color: var(--muted);
}

.timeline-card {
  padding: 38px 38px 22px;
}
</style>
