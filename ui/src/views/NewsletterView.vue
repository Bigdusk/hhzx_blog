<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { CheckmarkCircleOutline, MailOutline } from '@vicons/ionicons5'
import { subscriptionApi } from '@/api'
import { message } from '@/utils/feedback'

const route = useRoute()
const router = useRouter()
const loading = ref(false)
const done = ref(false)
const title = ref('邮件订阅')
const description = ref('输入你的邮箱，接收新文章更新。')
const email = ref(typeof route.query.email === 'string' ? route.query.email : '')
const unsubscribeToken = ref('')

async function runByLink() {
  const action = typeof route.params.action === 'string' ? route.params.action : ''
  const token = typeof route.query.token === 'string' ? route.query.token : ''
  if (action === 'confirm' && token) {
    loading.value = true
    try {
      await subscriptionApi.confirm(token)
      title.value = '订阅确认成功'
      description.value = '以后有新文章发布时，我们会通过邮件通知你。'
      done.value = true
      unsubscribeToken.value = typeof route.query.unsubscribe === 'string' ? route.query.unsubscribe : ''
    } catch (error) {
      title.value = '确认订阅失败'
      description.value = error instanceof Error ? error.message : '链接无效或已使用'
      done.value = true
    } finally {
      loading.value = false
    }
  } else if (action === 'unsubscribe' && token) {
    loading.value = true
    try {
      await subscriptionApi.unsubscribe(token)
      title.value = '已退订'
      description.value = '你已成功退订本站的新文章邮件通知。'
    } catch (error) {
      title.value = '退订失败'
      description.value = error instanceof Error ? error.message : '链接无效或已使用'
    } finally {
      done.value = true
      loading.value = false
    }
  } else if (email.value) {
    description.value = '如果你不再想收到新文章通知，可以在下方申请退订。'
  }
}

onMounted(runByLink)

async function requestUnsubscribe() {
  if (!email.value.trim() || !email.value.includes('@')) {
    message.warning('请输入正确的邮箱')
    return
  }
  loading.value = true
  try {
    await subscriptionApi.requestUnsubscribe(email.value.trim())
    title.value = '退订邮件已发送'
    description.value = '如果该邮箱正在订阅中，我们已向它发送一封包含退订链接的邮件，请查收。'
    done.value = true
  } finally {
    loading.value = false
  }
}

async function unsubscribeNow() {
  if (!unsubscribeToken.value) return
  loading.value = true
  try {
    await subscriptionApi.unsubscribe(unsubscribeToken.value)
    description.value = '你已成功退订本站的新文章邮件通知。'
    unsubscribeToken.value = ''
    message.success('已退订')
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="auth-status-page narrow-container">
    <div class="auth-status-card glass-card fade-up">
      <n-spin :show="loading">
        <div class="status-mark"><n-icon :size="36" :component="done ? CheckmarkCircleOutline : MailOutline" /></div>
        <p class="eyebrow">NEWSLETTER</p>
        <h1>{{ title }}</h1>
        <p>{{ description }}</p>
        <template v-if="unsubscribeToken">
          <n-button secondary type="error" style="margin-top: 18px" @click="unsubscribeNow">立即退订</n-button>
        </template>
        <form v-else-if="!done" class="inline-form" @submit.prevent="requestUnsubscribe">
          <n-input v-model:value="email" size="large" placeholder="订阅邮箱" autocomplete="email" />
          <n-button type="primary" size="large" attr-type="submit">发送退订链接</n-button>
        </form>
        <div v-else class="actions">
          <n-button @click="router.push('/')">回到首页</n-button>
        </div>
      </n-spin>
    </div>
  </div>
</template>

<style scoped>
.auth-status-page { padding-top: 64px; padding-bottom: 50px; }
.auth-status-card { max-width: 600px; margin: 0 auto; padding: 46px 40px; text-align: center; }
.auth-status-card h1 { margin: 8px 0 12px; font-family: var(--font-serif); font-size: 34px; }
.auth-status-card > n-spin > div > p { color: var(--muted); }
.auth-status-card .eyebrow { justify-content: center; }
.status-mark { display: inline-grid; place-items: center; width: 80px; height: 80px; margin-bottom: 12px; border-radius: 25px; color: var(--accent-contrast); background: var(--accent); }
.inline-form { display: flex; gap: 10px; margin-top: 22px; }
.inline-form :deep(.n-input) { flex: 1; }
.actions { margin-top: 20px; }
@media (max-width: 560px) { .inline-form { flex-direction: column; } .auth-status-card { padding: 32px 22px; } }
</style>
