<script setup lang="ts">
import { onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { CompassOutline } from '@vicons/ionicons5'
import { setNoIndex } from '@/utils/seo'

const router = useRouter()
onMounted(setNoIndex)
</script>

<template>
  <div class="status-page narrow-container">
    <div class="status-card glass-card">
      <span class="status-code">404</span>
      <p class="eyebrow">LOST IN THE STARS</p>
      <h1>这一页好像走丢了</h1>
      <p>可能链接已经失效，或者文章被移到了别处。回到首页，继续逛逛吧。</p>
      <div class="status-actions">
        <n-button type="primary" @click="router.push('/')">
          <template #icon><n-icon :component="CompassOutline" /></template>
          回到首页
        </n-button>
        <n-button @click="router.back()">返回上一页</n-button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.status-page {
  padding-top: 80px;
  padding-bottom: 60px;
}

.status-card {
  padding: 52px 28px;
  text-align: center;
}

.status-code {
  display: block;
  margin-bottom: 4px;
  color: var(--accent);
  font-family: var(--font-serif);
  font-size: clamp(78px, 16vw, 150px);
  font-weight: 900;
  line-height: 1;
  letter-spacing: -0.06em;
  text-shadow: 5px 6px 0 color-mix(in srgb, var(--accent) 18%, transparent);
}

.status-card .eyebrow {
  justify-content: center;
}

.status-card h1 {
  margin: 10px 0 12px;
  font-family: var(--font-serif);
  font-size: clamp(28px, 4vw, 38px);
}

.status-card > p:not(.eyebrow) {
  max-width: 520px;
  margin: 0 auto;
  color: var(--muted);
}

.status-actions {
  display: flex;
  justify-content: center;
  gap: 12px;
  flex-wrap: wrap;
  margin-top: 26px;
}
</style>
