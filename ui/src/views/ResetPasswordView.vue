<script setup lang="ts">
import { ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { LockClosedOutline } from '@vicons/ionicons5'
import { authApi } from '@/api'
import { message } from '@/utils/feedback'

const route = useRoute()
const router = useRouter()
const token = ref(typeof route.query.token === 'string' ? route.query.token : '')
const password = ref('')
const confirm = ref('')
const loading = ref(false)
const done = ref(false)

async function submit() {
  if (!token.value.trim()) {
    message.warning('重置链接缺少 token')
    return
  }
  if (password.value.length < 8 || !/[a-zA-Z]/.test(password.value) || !/\d/.test(password.value)) {
    message.warning('新密码至少 8 位，且同时包含字母和数字')
    return
  }
  if (password.value !== confirm.value) {
    message.warning('两次输入的密码不一致')
    return
  }
  loading.value = true
  try {
    await authApi.resetPassword(token.value.trim(), password.value)
    done.value = true
    message.success('密码已重置')
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="auth-status-page narrow-container">
    <div class="auth-status-card glass-card fade-up">
      <p class="eyebrow">SET NEW PASSWORD</p>
      <h1>重置密码</h1>
      <template v-if="!done">
        <p>请设置一个新的登录密码（至少 8 位，同时包含字母和数字）。</p>
        <div class="reset-form">
          <n-input v-model:value="password" size="large" type="password" show-password-on="click" placeholder="新密码" autocomplete="new-password">
            <template #prefix><n-icon :component="LockClosedOutline" /></template>
          </n-input>
          <n-input v-model:value="confirm" size="large" type="password" show-password-on="click" placeholder="确认新密码" autocomplete="new-password" @keyup.enter="submit">
            <template #prefix><n-icon :component="LockClosedOutline" /></template>
          </n-input>
          <n-button type="primary" size="large" :loading="loading" @click="submit">确认重置</n-button>
        </div>
      </template>
      <template v-else>
        <p>密码重置成功，现在可以使用新密码登录了。</p>
        <n-button type="primary" @click="router.replace('/login')">前往登录</n-button>
      </template>
    </div>
  </div>
</template>

<style scoped>
.auth-status-page { padding-top: 64px; padding-bottom: 50px; }
.auth-status-card { max-width: 560px; margin: 0 auto; padding: 46px 40px; text-align: center; }
.auth-status-card h1 { margin: 8px 0 12px; font-family: var(--font-serif); font-size: 36px; }
.auth-status-card > p { color: var(--muted); }
.auth-status-card .eyebrow { justify-content: center; }
.reset-form { display: flex; flex-direction: column; gap: 12px; margin-top: 24px; }
@media (max-width: 560px) { .auth-status-card { padding: 32px 22px; } }
</style>
