<script setup lang="ts">
import { ref } from 'vue'
import { MailOutline } from '@vicons/ionicons5'
import { authApi } from '@/api'
import { message } from '@/utils/feedback'

const email = ref('')
const loading = ref(false)
const sent = ref(false)

async function submit() {
  if (!email.value.trim() || !email.value.includes('@')) {
    message.warning('请输入正确的邮箱')
    return
  }
  loading.value = true
  try {
    await authApi.forgotPassword(email.value.trim())
    sent.value = true
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="auth-status-page narrow-container">
    <div class="auth-status-card glass-card fade-up">
      <p class="eyebrow">PASSWORD RECOVERY</p>
      <h1>找回密码</h1>
      <template v-if="!sent">
        <p>输入注册时使用的邮箱，我们会发送一封包含重置链接的邮件（30 分钟内有效）。</p>
        <form class="inline-form" @submit.prevent="submit">
          <n-input v-model:value="email" size="large" placeholder="注册邮箱" autocomplete="email">
            <template #prefix><n-icon :component="MailOutline" /></template>
          </n-input>
          <n-button type="primary" size="large" attr-type="submit" :loading="loading">发送重置链接</n-button>
        </form>
        <p class="tiny">如果没有配置 SMTP，邮件会保存在后端发件箱记录中，并在后端日志输出链接。</p>
      </template>
      <template v-else>
        <div class="success-mark"><n-icon :size="36" :component="MailOutline" /></div>
        <p>如果该邮箱存在对应账号，重置链接已经发送。请查收邮件（也请检查垃圾邮件）。</p>
        <n-button type="primary" @click="$router.push('/login')">返回登录</n-button>
      </template>
    </div>
  </div>
</template>

<style scoped>
.auth-status-page { padding-top: 64px; padding-bottom: 50px; }
.auth-status-card { max-width: 620px; margin: 0 auto; padding: 46px 40px; text-align: center; }
.auth-status-card h1 { margin: 8px 0 12px; font-family: var(--font-serif); font-size: 36px; }
.auth-status-card > p { color: var(--muted); }
.auth-status-card .eyebrow { justify-content: center; }
.inline-form { display: flex; gap: 10px; margin: 24px 0 16px; }
.inline-form :deep(.n-input) { flex: 1; }
.tiny { font-size: 12px !important; }
.success-mark { display: inline-grid; place-items: center; width: 76px; height: 76px; margin: 20px 0; border-radius: 24px; color: var(--accent-contrast); background: var(--accent); }
@media (max-width: 560px) { .inline-form { flex-direction: column; } .auth-status-card { padding: 32px 22px; } }
</style>
