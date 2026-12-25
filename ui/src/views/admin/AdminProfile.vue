<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { CloudUploadOutline, CopyOutline, LockClosedOutline, MailOutline, SaveOutline } from '@vicons/ionicons5'
import UserAvatar from '@/components/UserAvatar.vue'
import { authApi, fileApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import { message } from '@/utils/feedback'

const auth = useAuthStore()
const router = useRouter()
const savingProfile = ref(false)
const uploading = ref(false)
const changingPassword = ref(false)
const resendingVerification = ref(false)
const avatarInput = ref<HTMLInputElement | null>(null)

const profileForm = reactive({ nickname: '', email: '', avatar: '' })
const profileCurrentPassword = ref('')
const passwordForm = reactive({ current: '', next: '', confirm: '' })
const emailChanged = computed(
  () =>
    profileForm.email.trim().toLowerCase() !== (auth.user?.email || '').trim().toLowerCase(),
)

function fillProfile() {
  profileForm.nickname = auth.user?.nickname || ''
  profileForm.email = auth.user?.email || ''
  profileForm.avatar = auth.user?.avatar || ''
  profileCurrentPassword.value = ''
}

onMounted(async () => {
  await auth.fetchMe(true)
  fillProfile()
})

async function onAvatarSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  uploading.value = true
  try {
    const result = await fileApi.upload(file)
    profileForm.avatar = result.url
    message.success('头像已上传，记得保存资料')
  } finally {
    uploading.value = false
    input.value = ''
  }
}

async function saveProfile() {
  if (savingProfile.value) return
  if (!profileForm.nickname.trim()) {
    message.warning('昵称不能为空')
    return
  }
  const email = profileForm.email.trim()
  if (email && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
    message.warning('请输入正确的联系邮箱')
    return
  }
  if (!email && !auth.mailbox) {
    message.warning('请填写联系邮箱，或联系管理员分配邮箱地址')
    return
  }
  if (emailChanged.value && !profileCurrentPassword.value.trim()) {
    message.warning('修改联系邮箱需要输入当前密码')
    return
  }
  savingProfile.value = true
  try {
    await auth.updateProfile({
      nickname: profileForm.nickname.trim(),
      email,
      avatar: profileForm.avatar.trim() || null,
      ...(emailChanged.value ? { current_password: profileCurrentPassword.value } : {}),
    })
    fillProfile()
    message.success('个人资料已保存')
  } finally {
    savingProfile.value = false
  }
}

async function copyMailbox() {
  if (!auth.mailbox) return
  try {
    await navigator.clipboard.writeText(auth.mailbox.address)
    message.success('邮箱地址已复制')
  } catch {
    message.warning('复制失败，请手动选择地址复制')
  }
}

async function resendVerification() {
  resendingVerification.value = true
  try {
    await authApi.resendVerification()
    message.success('验证邮件已发送，请查收')
  } finally {
    resendingVerification.value = false
  }
}

async function changePassword() {
  if (!passwordForm.current || !passwordForm.next) {
    message.warning('请填写当前密码和新密码')
    return
  }
  if (passwordForm.next.length < 8 || !/[a-zA-Z]/.test(passwordForm.next) || !/\d/.test(passwordForm.next)) {
    message.warning('新密码至少 8 位，且必须同时包含字母和数字')
    return
  }
  if (passwordForm.next !== passwordForm.confirm) {
    message.warning('两次输入的新密码不一致')
    return
  }
  if (passwordForm.current === passwordForm.next) {
    message.warning('新密码不能与当前密码相同')
    return
  }
  changingPassword.value = true
  try {
    await authApi.changePassword({ current_password: passwordForm.current, new_password: passwordForm.next })
    passwordForm.current = ''
    passwordForm.next = ''
    passwordForm.confirm = ''
    // The backend binds JWT fingerprints to the password hash, so the current token is now
    // intentionally invalid. Clear it immediately instead of waiting for a surprise 401.
    auth.clearSession()
    message.success('密码已修改，请使用新密码重新登录')
    await router.replace({ path: '/login', query: { redirect: '/admin/profile' } })
  } finally {
    changingPassword.value = false
  }
}
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>个人资料</h1>
        <p>管理你的昵称、站内邮箱、联系邮箱、头像与登录密码。当前账号：{{ auth.user?.username }}（{{ auth.roles.join(' · ') || '成员' }}）。</p>
      </div>
    </div>

    <div class="profile-layout">
      <section class="admin-panel profile-panel">
        <div class="admin-panel-title">
          <h2>基本资料</h2>
        </div>
        <div class="profile-top">
          <UserAvatar :src="profileForm.avatar" :name="profileForm.nickname || auth.user?.username" :size="76" />
          <div>
            <strong>{{ auth.user?.username }}</strong>
            <p>
              {{ auth.roles.join(' · ') || '成员' }} ·
              <span v-if="auth.user?.email" :class="auth.user?.email_verified ? 'verified' : 'unverified'">{{ auth.user?.email_verified ? '邮箱已验证' : '邮箱未验证' }}</span>
              <span v-else class="unverified">未填写联系邮箱</span>
            </p>
          </div>
          <n-button v-if="auth.user?.email && !auth.user.email_verified" size="small" secondary style="margin-left: auto" :loading="resendingVerification" @click="resendVerification">重新发送验证邮件</n-button>
        </div>

        <div class="my-mailbox" :class="{ empty: !auth.mailbox }">
          <template v-if="auth.mailbox">
            <span class="mailbox-icon"><n-icon :size="21" :component="MailOutline" /></span>
            <div class="mailbox-main">
              <span class="mailbox-caption">我的邮箱地址</span>
              <strong>{{ auth.mailbox.address }}</strong>
              <small>
                {{ auth.mailbox.source === 'auto' ? '注册时由系统自动分配' : '由管理员创建并分配' }} ·
                {{ auth.mailbox.status === 'active' ? '可用于登录' : '已被管理员停用，暂不可用于登录' }}
              </small>
            </div>
            <n-tag size="small" :bordered="false" :type="auth.mailbox.status === 'active' ? 'success' : 'default'">
              {{ auth.mailbox.status === 'active' ? '正常' : '已停用' }}
            </n-tag>
            <n-button size="small" secondary @click="copyMailbox">
              <template #icon><n-icon :component="CopyOutline" /></template>
              复制
            </n-button>
          </template>
          <template v-else>
            <span class="mailbox-icon"><n-icon :size="21" :component="MailOutline" /></span>
            <div class="mailbox-main">
              <span class="mailbox-caption">我的邮箱地址</span>
              <strong>尚未分配</strong>
              <small>请联系管理员在「邮箱管理」中创建邮箱并绑定到你的账号。</small>
            </div>
          </template>
        </div>

        <div class="profile-form">
          <div class="field-grid">
            <div>
              <label class="field-label">昵称</label>
              <n-input v-model:value="profileForm.nickname" maxlength="30" show-count placeholder="展示昵称" />
            </div>
            <div>
              <label class="field-label">联系邮箱（用于验证与找回密码）</label>
              <n-input v-model:value="profileForm.email" :placeholder="auth.mailbox ? '选填；也可以填写常用邮箱' : 'name@example.com'" />
            </div>
          </div>

          <div v-if="emailChanged">
            <label class="field-label">当前密码（修改联系邮箱需要验证）</label>
            <n-input
              v-model:value="profileCurrentPassword"
              type="password"
              show-password-on="click"
              placeholder="请输入当前登录密码"
              autocomplete="current-password"
            />
            <p class="password-tip">修改联系邮箱后需要重新验证新邮箱。</p>
          </div>

          <div>
            <label class="field-label">头像地址</label>
            <div class="avatar-row">
              <n-input v-model:value="profileForm.avatar" placeholder="/uploads/… 或 https://…" clearable />
              <input ref="avatarInput" type="file" accept="image/jpeg,image/png,image/gif,image/webp" hidden @change="onAvatarSelected" />
              <n-button v-if="auth.hasPermission('file:upload')" secondary :loading="uploading" @click="avatarInput?.click()">
                <template #icon><n-icon :component="CloudUploadOutline" /></template>
                上传头像
              </n-button>
            </div>
          </div>

          <div>
            <n-button type="primary" :loading="savingProfile" @click="saveProfile">
              <template #icon><n-icon :component="SaveOutline" /></template>
              保存基本资料
            </n-button>
          </div>
        </div>
      </section>

      <section class="admin-panel profile-panel">
        <div class="admin-panel-title">
          <h2>修改密码</h2>
        </div>
        <div class="password-form">
          <div>
            <label class="field-label">当前密码</label>
            <n-input v-model:value="passwordForm.current" type="password" show-password-on="click" placeholder="请输入当前密码" autocomplete="current-password" />
          </div>
          <div>
            <label class="field-label">新密码</label>
            <n-input v-model:value="passwordForm.next" type="password" show-password-on="click" placeholder="至少 8 位，包含字母和数字" autocomplete="new-password" />
          </div>
          <div>
            <label class="field-label">确认新密码</label>
            <n-input v-model:value="passwordForm.confirm" type="password" show-password-on="click" placeholder="再次输入新密码" autocomplete="new-password" />
          </div>
          <div>
            <n-button type="primary" secondary :loading="changingPassword" @click="changePassword">
              <template #icon><n-icon :component="LockClosedOutline" /></template>
              更新密码
            </n-button>
          </div>
          <p class="password-tip">修改密码不会强制退出当前设备；下次登录请使用新密码。</p>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.profile-layout {
  display: grid;
  grid-template-columns: minmax(0, 1.25fr) minmax(300px, 0.75fr);
  gap: 20px;
  align-items: start;
}

.profile-panel {
  display: flex;
  flex-direction: column;
  gap: 19px;
}

.profile-panel .admin-panel-title {
  margin-bottom: 0;
}

.profile-top {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 14px;
  border-radius: 14px;
  background: var(--surface-soft);
}

.profile-top div {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.profile-top strong {
  font-size: 18px;
  font-weight: 800;
}

.profile-top p {
  margin: 0;
  color: var(--muted);
  font-size: 12.5px;
}

.profile-top .verified { color: var(--success); }
.profile-top .unverified { color: var(--danger); }

.my-mailbox {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px;
  border: 1px solid color-mix(in srgb, var(--accent) 26%, var(--line));
  border-radius: 14px;
  background:
    linear-gradient(120deg, color-mix(in srgb, var(--accent-soft) 78%, transparent), transparent 75%),
    var(--surface-soft);
}

.my-mailbox.empty {
  border-style: dashed;
  border-color: var(--line);
  background: var(--surface-soft);
}

.mailbox-icon {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 38px;
  height: 38px;
  border-radius: 12px;
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.mailbox-main {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  gap: 2px;
}

.mailbox-caption {
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 700;
  letter-spacing: 0.04em;
}

.mailbox-main strong {
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 15px;
  overflow-wrap: anywhere;
}

.mailbox-main small {
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.55;
}

.profile-form,
.password-form {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 13px;
}

.field-label {
  display: block;
  margin-bottom: 6px;
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 700;
}

.avatar-row {
  display: flex;
  gap: 8px;
}

.password-tip {
  margin: -7px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.6;
}

@media (max-width: 940px) {
  .profile-layout {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 560px) {
  .field-grid {
    grid-template-columns: 1fr;
  }

  .avatar-row {
    flex-wrap: wrap;
  }
}
</style>
