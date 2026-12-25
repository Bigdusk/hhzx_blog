<script setup lang="ts">
import { computed, onMounted, ref, watch, type Component } from 'vue'
import { RouterLink, RouterView, useRoute, useRouter, type RouteLocationNormalizedLoaded } from 'vue-router'
import {
  ArrowBackOutline,
  ChatbubbleEllipsesOutline,
  CloseOutline,
  CreateOutline,
  DocumentTextOutline,
  GridOutline,
  HomeOutline,
  ImagesOutline,
  PaperPlaneOutline,
  KeyOutline,
  LogOutOutline,
  MailOpenOutline,
  MailOutline,
  MenuOutline,
  MoonOutline,
  PeopleOutline,
  PersonCircleOutline,
  RocketOutline,
  ServerOutline,
  SettingsOutline,
  ShieldCheckmarkOutline,
  SunnyOutline,
  TimeOutline,
} from '@vicons/ionicons5'
import UserAvatar from '@/components/UserAvatar.vue'
import NotificationBell from '@/components/NotificationBell.vue'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { message } from '@/utils/feedback'
import { initialOf } from '@/utils/format'

interface MenuItem {
  to: string
  label: string
  icon: Component
  permission?: string
}

const menuItems: MenuItem[] = [
  { to: '/admin', label: '仪表盘', icon: HomeOutline, permission: 'dashboard:view' },
  { to: '/admin/inbox', label: '我的收件箱', icon: MailOpenOutline },
  { to: '/admin/articles', label: '文章管理', icon: DocumentTextOutline, permission: 'article:write' },
  { to: '/admin/media', label: '媒体库', icon: ImagesOutline, permission: 'file:upload' },
  { to: '/admin/categories', label: '分类管理', icon: GridOutline, permission: 'category:manage' },
  { to: '/admin/tags', label: '标签管理', icon: KeyOutline, permission: 'tag:manage' },
  { to: '/admin/comments', label: '评论管理', icon: ChatbubbleEllipsesOutline, permission: 'comment:manage' },
  { to: '/admin/users', label: '用户管理', icon: PeopleOutline, permission: 'user:manage' },
  { to: '/admin/mailboxes', label: '邮箱管理', icon: MailOutline, permission: 'mailbox:manage' },
  { to: '/admin/mail-gateway', label: '收信网关', icon: ServerOutline, permission: 'mailbox:manage' },
  { to: '/admin/roles', label: '角色权限', icon: KeyOutline, permission: 'role:manage' },
  { to: '/admin/timeline', label: '时间线', icon: TimeOutline, permission: 'timeline:manage' },
  { to: '/admin/settings', label: '站点设置', icon: SettingsOutline, permission: 'settings:manage' },
  { to: '/admin/seo', label: 'SEO 推送', icon: RocketOutline, permission: 'settings:manage' },
  { to: '/admin/sync', label: '内容同步', icon: PaperPlaneOutline, permission: 'settings:manage' },
  { to: '/admin/audit', label: '审计日志', icon: ShieldCheckmarkOutline, permission: 'audit:view' },
]

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const appStore = useAppStore()
const sidebarOpen = ref(false)

const visibleMenu = computed(() => menuItems.filter((item) => auth.hasPermission(item.permission)))
const homePath = computed(() => visibleMenu.value[0]?.to || '/admin/profile')
const pageTitle = computed(() => route.meta.title || '后台管理')

watch(
  () => route.path,
  () => {
    sidebarOpen.value = false
  },
)

onMounted(() => {
  auth.fetchMe(true)
  appStore.fetchSettings()
})

function isActive(item: MenuItem): boolean {
  if (item.to === '/admin') return route.path === '/admin'
  return route.path === item.to || route.path.startsWith(`${item.to}/`)
}

function viewKey(currentRoute: RouteLocationNormalizedLoaded): string {
  if (currentRoute.name === 'admin-article-edit') return `admin-article-edit-${String(currentRoute.params.id ?? '')}`
  if (currentRoute.name === 'admin-article-new') return 'admin-article-new'
  return typeof currentRoute.name === 'string' ? currentRoute.name : currentRoute.path
}

function logout() {
  auth.clearSession()
  message.success('已退出登录')
  router.push('/')
}
</script>

<template>
  <div class="admin-shell">
    <div v-if="sidebarOpen" class="sidebar-overlay" @click="sidebarOpen = false"></div>

    <aside class="admin-sidebar" :class="{ open: sidebarOpen }">
      <div class="sidebar-head">
        <RouterLink :to="homePath" class="admin-brand">
          <span class="brand-mark">{{ initialOf(appStore.settings.site_name) }}</span>
          <span>后台管理</span>
        </RouterLink>
        <button type="button" class="icon-button sidebar-close" aria-label="关闭导航" @click="sidebarOpen = false">
          <n-icon :component="CloseOutline" />
        </button>
      </div>

      <div class="sidebar-caption">工作台</div>
      <nav class="admin-nav" aria-label="后台导航">
        <RouterLink
          v-for="item in visibleMenu"
          :key="item.to"
          :to="item.to"
          class="admin-nav-item"
          :class="{ active: isActive(item) }"
        >
          <n-icon :size="19" :component="item.icon" />
          <span>{{ item.label }}</span>
        </RouterLink>
      </nav>

      <div class="sidebar-footer">
        <RouterLink to="/admin/profile" class="sidebar-user" :class="{ active: route.path === '/admin/profile' }">
          <UserAvatar :src="auth.user?.avatar" :name="auth.displayName || auth.user?.username" :size="40" />
          <div>
            <strong>{{ auth.displayName || auth.user?.username || '加载中…' }}</strong>
            <span>{{ auth.roles.join(' · ') || '成员' }}</span>
          </div>
        </RouterLink>

        <div class="sidebar-tools">
          <button type="button" title="切换主题" @click="appStore.toggleTheme">
            <n-icon :size="18" :component="appStore.theme === 'light' ? MoonOutline : SunnyOutline" />
          </button>
          <RouterLink to="/" title="返回博客">
            <n-icon :size="18" :component="ArrowBackOutline" />
          </RouterLink>
          <button type="button" title="退出登录" @click="logout">
            <n-icon :size="18" :component="LogOutOutline" />
          </button>
        </div>
      </div>
    </aside>

    <div class="admin-main">
      <header class="admin-topbar">
        <div class="topbar-left">
          <button type="button" class="icon-button topbar-menu" aria-label="打开导航" @click="sidebarOpen = true">
            <n-icon :component="MenuOutline" />
          </button>
          <div>
            <span class="topbar-kicker">HHZX BLOG · ADMIN</span>
            <h1>{{ pageTitle }}</h1>
          </div>
        </div>
        <div class="topbar-actions">
          <NotificationBell />
          <n-button v-if="auth.hasPermission('article:write')" type="primary" @click="router.push('/admin/articles/new')">
            <template #icon><n-icon :component="CreateOutline" /></template>
            写文章
          </n-button>
          <n-button quaternary @click="router.push('/')">
            <template #icon><n-icon :component="PersonCircleOutline" /></template>
            查看博客
          </n-button>
        </div>
      </header>

      <main class="admin-content">
        <RouterView v-slot="{ Component, route: currentRoute }">
          <Transition name="admin-page" mode="out-in">
            <component :is="Component" :key="viewKey(currentRoute)" />
          </Transition>
        </RouterView>
      </main>
    </div>
  </div>
</template>

<style scoped>
.admin-shell {
  min-height: 100vh;
  background:
    radial-gradient(circle at 92% 0%, rgba(226, 183, 69, 0.12), transparent 25rem),
    var(--bg-deep);
}

.admin-sidebar {
  position: fixed;
  inset: 0 auto 0 0;
  z-index: 120;
  display: flex;
  flex-direction: column;
  width: 238px;
  padding: 24px 15px 18px;
  border-right: 1px solid var(--line);
  background: var(--surface);
}

.sidebar-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 8px 22px;
}

.admin-brand {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  font-family: var(--font-serif);
  font-size: 20px;
  font-weight: 850;
}

.brand-mark {
  display: inline-grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 11px 11px 11px 3px;
  color: var(--accent-contrast);
  background: linear-gradient(145deg, var(--accent-bright), var(--accent));
  font-family: Georgia, serif;
  font-size: 21px;
  font-weight: 900;
}

.sidebar-close {
  display: none;
}

.sidebar-caption {
  padding: 0 12px 9px;
  color: var(--muted);
  font-size: 11px;
  font-weight: 800;
  letter-spacing: 0.15em;
}

.admin-nav {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
  overflow-y: auto;
}

.admin-nav-item {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 10px 12px;
  border-radius: 11px;
  color: var(--text-soft);
  font-size: 14px;
  font-weight: 650;
  transition: color 0.2s ease, background 0.2s ease, transform 0.2s ease;
}

.admin-nav-item:hover {
  color: var(--accent-strong);
  background: var(--surface-soft);
  transform: translateX(2px);
}

.admin-nav-item.active {
  color: var(--accent-contrast);
  background: linear-gradient(100deg, var(--accent), var(--accent-bright));
  box-shadow: 0 7px 16px rgba(var(--accent-rgb), 0.2);
}

.sidebar-footer {
  padding-top: 14px;
  border-top: 1px solid var(--line);
}

.sidebar-user {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px;
  border-radius: 12px;
  transition: background 0.2s ease;
}

.sidebar-user:hover,
.sidebar-user.active {
  background: var(--surface-soft);
}

.sidebar-user div {
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: 1px;
}

.sidebar-user strong {
  overflow: hidden;
  font-size: 13.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sidebar-user span {
  overflow: hidden;
  color: var(--muted);
  font-size: 11.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sidebar-tools {
  display: flex;
  justify-content: space-around;
  margin-top: 9px;
}

.sidebar-tools button,
.sidebar-tools a {
  display: inline-grid;
  place-items: center;
  width: 34px;
  height: 32px;
  border: 0;
  border-radius: 9px;
  color: var(--muted);
  background: transparent;
  cursor: pointer;
  transition: color 0.2s ease, background 0.2s ease;
}

.sidebar-tools button:hover,
.sidebar-tools a:hover {
  color: var(--accent-strong);
  background: var(--surface-soft);
}

.admin-main {
  min-height: 100vh;
  padding-left: 238px;
}

.admin-topbar {
  position: sticky;
  top: 0;
  z-index: 90;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
  min-height: 78px;
  padding: 14px 32px;
  border-bottom: 1px solid color-mix(in srgb, var(--line) 75%, transparent);
  background: color-mix(in srgb, var(--bg-deep) 82%, transparent);
  backdrop-filter: blur(18px);
  -webkit-backdrop-filter: blur(18px);
}

.topbar-left,
.topbar-actions {
  display: flex;
  align-items: center;
  gap: 12px;
}

.topbar-menu {
  display: none;
}

.topbar-kicker {
  display: block;
  color: var(--muted);
  font-size: 10px;
  font-weight: 800;
  letter-spacing: 0.15em;
}

.topbar-left h1 {
  margin: 1px 0 0;
  font-family: var(--font-serif);
  font-size: 22px;
  line-height: 1.25;
}

.admin-content {
  width: min(1320px, 100%);
  margin: 0 auto;
  padding: 28px 32px 52px;
}

.sidebar-overlay {
  display: none;
}

.admin-page-enter-active,
.admin-page-leave-active {
  transition: opacity 0.16s ease, transform 0.16s ease;
}

.admin-page-enter-from {
  opacity: 0;
  transform: translateY(6px);
}

.admin-page-leave-to {
  opacity: 0;
  transform: translateY(-3px);
}

@media (max-width: 900px) {
  .admin-sidebar {
    transform: translateX(-105%);
    transition: transform 0.25s ease;
    box-shadow: var(--shadow-md);
  }

  .admin-sidebar.open {
    transform: translateX(0);
  }

  .sidebar-close,
  .topbar-menu {
    display: inline-grid;
  }

  .sidebar-overlay {
    display: block;
    position: fixed;
    inset: 0;
    z-index: 110;
    background: rgba(8, 11, 8, 0.45);
    backdrop-filter: blur(2px);
  }

  .admin-main {
    padding-left: 0;
  }

  .admin-topbar {
    padding: 12px 18px;
  }

  .admin-content {
    padding: 20px 16px 40px;
  }

  .topbar-actions .n-button:last-child {
    display: none;
  }
}

@media (max-width: 520px) {
  .topbar-kicker {
    display: none;
  }

  .topbar-left h1 {
    font-size: 19px;
  }
}
</style>
