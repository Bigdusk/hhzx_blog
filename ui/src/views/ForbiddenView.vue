<script setup lang="ts">
import { onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { LockClosedOutline } from '@vicons/ionicons5'
import { useAuthStore } from '@/stores/auth'
import { landingPath } from '@/utils/access'
import { setNoIndex } from '@/utils/seo'

const router = useRouter()
const auth = useAuthStore()
onMounted(setNoIndex)
</script>

<template>
  <div class="status-page narrow-container">
    <div class="status-card glass-card">
      <span class="status-icon"><n-icon :size="36" :component="LockClosedOutline" /></span>
      <p class="eyebrow">403 · FORBIDDEN</p>
      <h1>这个区域需要更高的权限</h1>
      <p>当前账号没有访问该页面的权限。如果你认为这是误判，请联系管理员调整角色权限。</p>
      <div class="status-actions">
        <n-button type="primary" @click="router.push(landingPath(auth.permissions))">返回我有权限的后台页</n-button>
        <n-button @click="router.push('/')">回到博客首页</n-button>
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
  padding: 56px 28px;
  text-align: center;
}

.status-icon {
  display: inline-grid;
  place-items: center;
  width: 84px;
  height: 84px;
  margin-bottom: 20px;
  border-radius: 26px;
  color: var(--accent-contrast);
  background: linear-gradient(145deg, var(--accent-bright), var(--accent));
  box-shadow: var(--shadow-accent);
}

.status-card .eyebrow {
  justify-content: center;
}

.status-card h1 {
  margin: 10px 0 12px;
  font-family: var(--font-serif);
  font-size: clamp(28px, 4vw, 40px);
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
  margin-top: 28px;
}
</style>
