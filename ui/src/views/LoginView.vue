<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  ArrowBackOutline,
  ArrowForwardOutline,
  LockClosedOutline,
  MailOutline,
  PersonOutline,
} from '@vicons/ionicons5'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { mailboxApi } from '@/api'
import { message } from '@/utils/feedback'
import { landingPath } from '@/utils/access'
import type { MailboxPolicy } from '@/types'
import catLeft from '@/assets/img/cat-left.png'

const route = useRoute()
const router = useRouter()
const authStore = useAuthStore()
const appStore = useAppStore()

const activeTab = ref<'login' | 'register'>('login')
const isDev = import.meta.env.DEV
const loginLoading = ref(false)
const registerLoading = ref(false)

const loginForm = reactive({ username: '', password: '' })
const registerForm = reactive({ username: '', email: '', nickname: '', password: '', confirm: '' })
const mailboxPolicy = reactive<MailboxPolicy>({ domain: 'hhzx.local', auto_assign: true })
const mailboxPreview = computed(
  () => `${(registerForm.username.trim() || 'username').toLowerCase()}@${mailboxPolicy.domain}`,
)

onMounted(async () => {
  try {
    Object.assign(mailboxPolicy, await mailboxApi.policy())
  } catch {
    // The HTTP interceptor already displays the error; registration will still be validated by the API.
  }
})

function safeRedirect(): string {
  const redirect = typeof route.query.redirect === 'string' ? route.query.redirect : ''
  if (redirect.startsWith('/') && !redirect.startsWith('//')) return redirect
  return landingPath(authStore.permissions)
}

async function submitLogin() {
  if (loginLoading.value) return
  if (!loginForm.username.trim() || !loginForm.password) {
    message.warning('请输入用户名和密码')
    return
  }
  loginLoading.value = true
  try {
    await authStore.login({ username: loginForm.username.trim(), password: loginForm.password })
    message.success('欢迎回来')
    router.replace(safeRedirect())
  } finally {
    loginLoading.value = false
  }
}

async function submitRegister() {
  if (registerLoading.value) return
  if (!/^[a-zA-Z0-9_-]{3,30}$/.test(registerForm.username.trim())) {
    message.warning('用户名需为 3 到 30 位字母、数字、下划线或短横线')
    return
  }
  const email = registerForm.email.trim()
  if (email && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
    message.warning('请输入正确的联系邮箱，或留空由系统分配邮箱')
    return
  }
  if (!email && !mailboxPolicy.auto_assign) {
    message.warning('请输入邮箱')
    return
  }
  if (registerForm.password.length < 8 || !/[a-zA-Z]/.test(registerForm.password) || !/\d/.test(registerForm.password)) {
    message.warning('密码至少 8 位，且必须同时包含字母和数字')
    return
  }
  if (registerForm.password !== registerForm.confirm) {
    message.warning('两次输入的密码不一致')
    return
  }
  registerLoading.value = true
  try {
    const response = await authStore.register({
      username: registerForm.username.trim(),
      email: email || undefined,
      password: registerForm.password,
      nickname: registerForm.nickname.trim() || undefined,
    })
    const assigned = response.mailbox?.address || authStore.mailbox?.address
    if (assigned) {
      message.success(`注册成功，已为你分配邮箱 ${assigned}${email ? '，验证邮件已发送' : ''}`)
    } else {
      message.success(`注册成功，已为你自动登录${email ? '，验证邮件已发送' : ''}`)
    }
    router.replace(landingPath(authStore.permissions))
  } finally {
    registerLoading.value = false
  }
}
</script>

<template>
  <div class="login-view page-container">
    <div class="login-shell glass-card fade-up">
      <section class="login-art">
        <div class="art-top">
          <RouterLink to="/" class="art-back"><n-icon :component="ArrowBackOutline" /> 返回博客</RouterLink>
          <span class="art-brand">{{ appStore.settings.site_name }}</span>
        </div>
        <div class="art-copy">
          <p class="art-kicker">WELCOME BACK</p>
          <h1>把想说的话，<br />认真写下来。</h1>
          <p>文字会记得每一次思考，也会见证每一步成长。</p>
        </div>
        <img :src="catLeft" alt="" class="art-cat" aria-hidden="true" />
        <div class="art-quote">“慢慢来，比较快。”</div>
      </section>

      <section class="login-panel">
        <div class="panel-heading">
          <p class="eyebrow">{{ activeTab === 'login' ? 'SIGN IN' : 'JOIN US' }}</p>
          <h2>{{ activeTab === 'login' ? '登录账号' : '创建账号' }}</h2>
          <p>{{ activeTab === 'login' ? '登录后进入后台，管理你的文章、邮箱与站点。' : mailboxPolicy.auto_assign ? '注册后自动获得一个站内邮箱地址，还可以发布文章、上传图片和管理个人资料。' : '注册后可以发布文章、上传图片和管理个人资料。' }}</p>
        </div>

        <n-tabs v-model:value="activeTab" type="segment" animated class="login-tabs">
          <n-tab-pane name="login" tab="登录">
            <form class="auth-form" @submit.prevent="submitLogin">
              <label class="field-label">用户名或邮箱</label>
              <n-input
                v-model:value="loginForm.username"
                size="large"
                placeholder="请输入用户名或邮箱"
                autocomplete="username"
                clearable
              >
                <template #prefix><n-icon :component="PersonOutline" /></template>
              </n-input>

              <label class="field-label">密码</label>
              <n-input
                v-model:value="loginForm.password"
                size="large"
                type="password"
                show-password-on="click"
                placeholder="请输入密码"
                autocomplete="current-password"
              >
                <template #prefix><n-icon :component="LockClosedOutline" /></template>
              </n-input>
              <div class="forgot-row">
                <RouterLink to="/forgot-password">忘记密码？</RouterLink>
              </div>

              <n-button type="primary" size="large" attr-type="submit" block :loading="loginLoading" class="submit-button">
                登录进入后台
                <template #icon><n-icon :component="ArrowForwardOutline" /></template>
              </n-button>

              <p v-if="isDev" class="demo-hint">
                如已执行 <code>seed_demo</code>：<code>hhzx</code> / <code>Admin@123456</code>
              </p>
            </form>
          </n-tab-pane>

          <n-tab-pane name="register" tab="注册">
            <form class="auth-form" @submit.prevent="submitRegister">
              <div class="field-grid">
                <div>
                  <label class="field-label">用户名</label>
                  <n-input v-model:value="registerForm.username" size="large" placeholder="3-30 位字母/数字" autocomplete="username">
                    <template #prefix><n-icon :component="PersonOutline" /></template>
                  </n-input>
                </div>
                <div>
                  <label class="field-label">昵称（选填）</label>
                  <n-input v-model:value="registerForm.nickname" size="large" placeholder="展示名称" maxlength="30" />
                </div>
              </div>

              <label class="field-label">{{ mailboxPolicy.auto_assign ? '联系邮箱（选填）' : '邮箱' }}</label>
              <n-input
                v-model:value="registerForm.email"
                size="large"
                :placeholder="mailboxPolicy.auto_assign ? '用于验证与找回密码，可留空' : 'name@example.com'"
                autocomplete="email"
              >
                <template #prefix><n-icon :component="MailOutline" /></template>
              </n-input>
              <div v-if="mailboxPolicy.auto_assign" class="mailbox-hint">
                <span class="mailbox-hint-icon"><n-icon :component="MailOutline" /></span>
                <div>
                  <span>注册后自动分配站内邮箱</span>
                  <code>{{ mailboxPreview }}</code>
                </div>
              </div>

              <label class="field-label">密码</label>
              <n-input
                v-model:value="registerForm.password"
                size="large"
                type="password"
                show-password-on="click"
                placeholder="至少 8 位，包含字母和数字"
                autocomplete="new-password"
              >
                <template #prefix><n-icon :component="LockClosedOutline" /></template>
              </n-input>

              <label class="field-label">确认密码</label>
              <n-input
                v-model:value="registerForm.confirm"
                size="large"
                type="password"
                show-password-on="click"
                placeholder="再次输入密码"
                autocomplete="new-password"
              >
                <template #prefix><n-icon :component="LockClosedOutline" /></template>
              </n-input>

              <n-button type="primary" size="large" attr-type="submit" block :loading="registerLoading" class="submit-button">
                注册并登录
                <template #icon><n-icon :component="ArrowForwardOutline" /></template>
              </n-button>
            </form>
          </n-tab-pane>
        </n-tabs>
      </section>
    </div>
  </div>
</template>

<style scoped>
.login-view {
  padding-top: 38px;
  padding-bottom: 34px;
}

.login-shell {
  display: grid;
  grid-template-columns: 0.92fr 1.08fr;
  max-width: 1040px;
  min-height: 610px;
  margin: 0 auto;
  overflow: hidden;
  padding: 0;
}

.login-art {
  position: relative;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding: 30px 34px;
  color: #fff9e9;
  background:
    radial-gradient(circle at 85% 12%, rgba(255, 226, 132, 0.32), transparent 15rem),
    linear-gradient(150deg, #273028 0%, #1a221c 58%, #131a15 100%);
}

.login-art::before {
  content: '';
  position: absolute;
  top: 86px;
  right: -62px;
  width: 180px;
  height: 180px;
  border: 1px solid rgba(244, 208, 112, 0.25);
  border-radius: 50%;
}

.art-top {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.art-back {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: rgba(255, 249, 233, 0.7);
  font-size: 13px;
}

.art-back:hover {
  color: #f3ce6c;
}

.art-brand {
  font-family: var(--font-serif);
  font-size: 15px;
  font-weight: 750;
}

.art-copy {
  position: relative;
  z-index: 1;
  margin-top: 58px;
}

.art-kicker {
  margin: 0 0 12px;
  color: #ebc65e;
  font-size: 11px;
  font-weight: 800;
  letter-spacing: 0.2em;
}

.art-copy h1 {
  margin: 0 0 14px;
  font-family: var(--font-serif);
  font-size: clamp(31px, 4vw, 43px);
  font-weight: 850;
  line-height: 1.32;
  letter-spacing: -0.02em;
}

.art-copy > p:last-child {
  max-width: 300px;
  margin: 0;
  color: rgba(255, 249, 233, 0.67);
  font-size: 14px;
  line-height: 1.8;
}

.art-cat {
  position: absolute;
  right: -22px;
  bottom: -8px;
  width: 62%;
  max-width: 285px;
  object-fit: contain;
  filter: drop-shadow(0 18px 30px rgba(0, 0, 0, 0.3));
  opacity: 0.96;
}

.art-quote {
  position: relative;
  z-index: 1;
  margin-top: auto;
  color: rgba(255, 249, 233, 0.58);
  font-family: var(--font-serif);
  font-size: 13px;
  letter-spacing: 0.08em;
}

.login-panel {
  display: flex;
  flex-direction: column;
  justify-content: center;
  padding: 48px 54px;
}

.panel-heading {
  margin-bottom: 22px;
}

.panel-heading h2 {
  margin: 6px 0 6px;
  font-family: var(--font-serif);
  font-size: 32px;
  font-weight: 850;
}

.panel-heading > p:last-child {
  margin: 0;
  color: var(--muted);
  font-size: 13.5px;
}

.login-tabs :deep(.n-tabs-nav) {
  margin-bottom: 24px;
}

.auth-form {
  display: flex;
  flex-direction: column;
}

.forgot-row {
  display: flex;
  justify-content: flex-end;
  margin: -8px 0 14px;
  font-size: 12.5px;
}

.forgot-row a {
  color: var(--accent-strong);
  font-weight: 650;
}

.field-label {
  display: block;
  margin: 0 0 7px;
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 700;
}

.auth-form :deep(.n-input) {
  margin-bottom: 17px;
}

.mailbox-hint {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: -7px 0 17px;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, var(--accent) 24%, var(--line));
  border-radius: 12px;
  background: var(--accent-soft);
}

.mailbox-hint-icon {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 30px;
  height: 30px;
  border-radius: 10px;
  color: var(--accent-strong);
  background: color-mix(in srgb, var(--surface) 70%, transparent);
}

.mailbox-hint > div {
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: 2px;
}

.mailbox-hint > div > span {
  color: var(--text-soft);
  font-size: 11.5px;
}

.mailbox-hint code {
  color: var(--accent-strong);
  font-family: var(--font-mono);
  font-size: 12.5px;
  font-weight: 700;
  overflow-wrap: anywhere;
}

.field-grid {
  display: grid;
  grid-template-columns: 1.15fr 0.85fr;
  gap: 12px;
}

.submit-button {
  margin-top: 5px;
  font-weight: 750;
}

.demo-hint {
  margin: 16px 0 0;
  color: var(--muted);
  font-size: 12px;
  text-align: center;
}

.demo-hint code {
  padding: 2px 5px;
  border-radius: 5px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
}

@media (max-width: 860px) {
  .login-shell {
    grid-template-columns: 1fr;
    max-width: 560px;
  }

  .login-art {
    min-height: 210px;
    padding: 24px 26px;
  }

  .art-copy {
    margin-top: 25px;
  }

  .art-copy h1 {
    font-size: 28px;
  }

  .art-copy > p:last-child,
  .art-quote,
  .art-cat {
    display: none;
  }

  .login-panel {
    padding: 30px 26px 34px;
  }
}

@media (max-width: 460px) {
  .field-grid {
    grid-template-columns: 1fr;
    gap: 0;
  }
}
</style>
