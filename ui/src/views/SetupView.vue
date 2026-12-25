<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { ArrowForwardOutline, CheckmarkCircleOutline, SettingsOutline } from '@vicons/ionicons5'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { message } from '@/utils/feedback'

const router = useRouter()
const auth = useAuthStore()
const appStore = useAppStore()
const loading = ref(false)

const form = reactive({
  site_name: '我的博客',
  site_description: '记录代码、生活与成长。',
  admin_username: '',
  admin_email: '',
  admin_nickname: '站长',
  admin_password: '',
  confirm_password: '',
  setup_token: '',
})

async function install() {
  if (loading.value) return
  if (!form.site_name.trim() || !form.admin_username.trim() || !form.admin_email.trim()) {
    message.warning('请填写站点名称、管理员账号和邮箱')
    return
  }
  if (!/^[a-zA-Z0-9_-]{3,30}$/.test(form.admin_username.trim())) {
    message.warning('管理员账号需为 3-30 位字母、数字、下划线或短横线')
    return
  }
  if (!form.admin_email.includes('@')) {
    message.warning('请输入正确的管理员邮箱')
    return
  }
  if (form.admin_password.length < 8 || !/[a-zA-Z]/.test(form.admin_password) || !/\d/.test(form.admin_password)) {
    message.warning('管理员密码至少 8 位，同时包含字母和数字')
    return
  }
  if (form.admin_password !== form.confirm_password) {
    message.warning('两次输入的密码不一致')
    return
  }
  loading.value = true
  try {
    await auth.setup({
      site_name: form.site_name.trim(),
      site_description: form.site_description.trim() || undefined,
      admin_username: form.admin_username.trim(),
      admin_email: form.admin_email.trim(),
      admin_nickname: form.admin_nickname.trim() || undefined,
      admin_password: form.admin_password,
      setup_token: form.setup_token.trim() || undefined,
    })
    appStore.setNeedsSetup(false)
    await appStore.fetchSettings(true)
    message.success('站点初始化完成，欢迎使用')
    router.replace('/admin')
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="setup-page">
    <div class="setup-card glass-card fade-up">
      <section class="setup-intro">
        <span class="setup-icon"><n-icon :size="28" :component="SettingsOutline" /></span>
        <p class="eyebrow">FIRST INSTALL</p>
        <h1>第一次见面，<br />先把站点建起来。</h1>
        <p>当前数据库还没有任何用户。这里创建的账号将成为首任管理员，之后可在后台修改站点设置、邀请作者和发布内容。</p>
        <ul>
          <li><n-icon :component="CheckmarkCircleOutline" /> 不再内置公开的默认管理员账号</li>
          <li><n-icon :component="CheckmarkCircleOutline" /> 自动创建系统角色、权限与基础站点设置</li>
          <li><n-icon :component="CheckmarkCircleOutline" /> 完成后即可进入后台开始写作</li>
        </ul>
      </section>

      <section class="setup-form">
        <h2>创建站点与管理员</h2>
        <form @submit.prevent="install">
          <div class="field-grid">
            <div>
              <label>站点名称</label>
              <n-input v-model:value="form.site_name" size="large" maxlength="40" show-count placeholder="我的博客" />
            </div>
            <div>
              <label>管理员昵称</label>
              <n-input v-model:value="form.admin_nickname" size="large" maxlength="30" placeholder="站长" />
            </div>
          </div>
          <div class="field-block">
            <label>站点描述（选填）</label>
            <n-input v-model:value="form.site_description" size="large" maxlength="160" placeholder="一句话介绍你的博客" />
          </div>
          <div class="field-grid">
            <div>
              <label>管理员账号</label>
              <n-input v-model:value="form.admin_username" size="large" placeholder="3-30 位字母/数字/_-" autocomplete="username" />
            </div>
            <div>
              <label>管理员邮箱</label>
              <n-input v-model:value="form.admin_email" size="large" placeholder="admin@example.com" autocomplete="email" />
            </div>
          </div>
          <div class="field-grid">
            <div>
              <label>管理员密码</label>
              <n-input v-model:value="form.admin_password" size="large" type="password" show-password-on="click" placeholder="至少 8 位，含字母和数字" autocomplete="new-password" />
            </div>
            <div>
              <label>确认密码</label>
              <n-input v-model:value="form.confirm_password" size="large" type="password" show-password-on="click" placeholder="再次输入密码" autocomplete="new-password" />
            </div>
          </div>
          <div class="field-block">
            <label>安装令牌（服务端启用了 SETUP_TOKEN 时填写）</label>
            <n-input
              v-model:value="form.setup_token"
              size="large"
              type="password"
              show-password-on="click"
              placeholder="未启用 SETUP_TOKEN 可留空"
              autocomplete="off"
              maxlength="256"
            />
          </div>
          <n-button type="primary" size="large" block attr-type="submit" :loading="loading" class="submit-btn">
            完成安装并进入后台
            <template #icon><n-icon :component="ArrowForwardOutline" /></template>
          </n-button>
        </form>
      </section>
    </div>
  </div>
</template>

<style scoped>
.setup-page {
  display: grid;
  place-items: center;
  min-height: 100vh;
  padding: 32px 18px;
  background:
    radial-gradient(circle at 12% 12%, rgba(var(--accent-rgb), 0.22), transparent 28rem),
    radial-gradient(circle at 90% 80%, rgba(109, 157, 128, 0.14), transparent 24rem),
    var(--bg);
}

.setup-card {
  display: grid;
  grid-template-columns: 0.82fr 1.18fr;
  width: min(1040px, 100%);
  overflow: hidden;
  padding: 0;
}

.setup-intro {
  padding: 42px 36px;
  color: #fff8e8;
  background:
    radial-gradient(circle at 85% 10%, rgba(var(--accent-rgb), 0.28), transparent 14rem),
    linear-gradient(150deg, #253027, #161e18);
}

.setup-icon {
  display: inline-grid;
  place-items: center;
  width: 54px;
  height: 54px;
  margin-bottom: 24px;
  border-radius: 17px;
  color: var(--accent-contrast);
  background: linear-gradient(145deg, var(--accent-bright), var(--accent));
}

.setup-intro h1 {
  margin: 10px 0 16px;
  font-family: var(--font-serif);
  font-size: clamp(30px, 4vw, 42px);
  line-height: 1.35;
}

.setup-intro > p:not(.eyebrow) {
  color: rgba(255, 248, 232, 0.68);
  font-size: 14px;
  line-height: 1.8;
}

.setup-intro ul {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 0;
  margin: 28px 0 0;
  list-style: none;
  color: rgba(255, 248, 232, 0.86);
  font-size: 13px;
}

.setup-intro li {
  display: flex;
  align-items: center;
  gap: 8px;
}

.setup-intro li :deep(svg) {
  color: var(--accent-bright);
}

.setup-form {
  padding: 42px 46px;
  background: var(--surface);
}

.setup-form h2 {
  margin: 0 0 24px;
  font-family: var(--font-serif);
  font-size: 26px;
}

.setup-form form {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 13px;
}

label {
  display: block;
  margin-bottom: 6px;
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 700;
}

.submit-btn {
  margin-top: 8px;
  font-weight: 750;
}

@media (max-width: 820px) {
  .setup-card {
    grid-template-columns: 1fr;
  }

  .setup-intro {
    padding: 28px 25px;
  }

  .setup-intro ul {
    display: none;
  }

  .setup-form {
    padding: 28px 25px 34px;
  }
}

@media (max-width: 520px) {
  .field-grid {
    grid-template-columns: 1fr;
  }
}
</style>
