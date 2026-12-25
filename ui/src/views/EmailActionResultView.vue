<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { CheckmarkCircleOutline, CloseCircleOutline, MailOutline } from '@vicons/ionicons5'
import { authApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import { message } from '@/utils/feedback'

const props = defineProps<{ mode: 'verify' }>()
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const loading = ref(true)
const success = ref(false)
const errorText = ref('')
const resending = ref(false)

onMounted(async () => {
  const token = typeof route.query.token === 'string' ? route.query.token : ''
  if (!token) {
    errorText.value = '链接缺少验证令牌'
    loading.value = false
    return
  }
  try {
    await authApi.verifyEmail(token)
    success.value = true
    if (auth.isAuthenticated) await auth.fetchMe(true)
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : '验证失败'
  } finally {
    loading.value = false
  }
})

async function resend() {
  if (!auth.isAuthenticated) {
    router.push('/login')
    return
  }
  resending.value = true
  try {
    await authApi.resendVerification()
    message.success('新的验证邮件已发送，请查收发件箱')
  } finally {
    resending.value = false
  }
}
</script>

<template>
  <div class="auth-status-page narrow-container">
    <div class="auth-status-card glass-card fade-up">
      <n-spin :show="loading">
        <template v-if="!loading">
          <div class="status-mark" :class="{ success }">
            <n-icon :size="38" :component="success ? CheckmarkCircleOutline : CloseCircleOutline" />
          </div>
          <h1>{{ success ? '邮箱验证成功' : '验证链接无效' }}</h1>
          <p v-if="success">你的邮箱已通过验证，现在可以接收回复通知和订阅更新。</p>
          <p v-else>{{ errorText }}</p>
          <div class="actions">
            <n-button v-if="success" type="primary" @click="router.push(auth.isAuthenticated ? '/admin/profile' : '/login')">
              {{ auth.isAuthenticated ? '返回个人资料' : '前往登录' }}
            </n-button>
            <template v-else>
              <n-button type="primary" @click="resend"><template #icon><n-icon :component="MailOutline" /></template>重新发送验证邮件</n-button>
              <n-button @click="router.push('/login')">返回登录</n-button>
            </template>
          </div>
        </template>
      </n-spin>
    </div>
  </div>
</template>

<style scoped>
.auth-status-page { padding-top: 64px; padding-bottom: 50px; }
.auth-status-card { max-width: 560px; margin: 0 auto; padding: 46px 40px; text-align: center; }
.auth-status-card h1 { margin: 8px 0 12px; font-family: var(--font-serif); font-size: 34px; }
.auth-status-card p { color: var(--muted); }
.status-mark { display: inline-grid; place-items: center; width: 82px; height: 82px; margin-bottom: 12px; border-radius: 26px; color: #b84d3d; background: #f8e5e1; }
.status-mark.success { color: #2f6b45; background: #e3f1e6; }
.actions { display: flex; justify-content: center; gap: 10px; flex-wrap: wrap; margin-top: 23px; }
</style>
