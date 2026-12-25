<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  ChevronDownOutline,
  LogInOutline,
  MenuOutline,
  MoonOutline,
  PersonCircleOutline,
  SearchOutline,
  SunnyOutline,
} from '@vicons/ionicons5'
import { categoryApi, tagApi } from '@/api'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import type { CategoryItem, TagItem } from '@/types'
import UserAvatar from '@/components/UserAvatar.vue'
import { landingPath } from '@/utils/access'
import { initialOf } from '@/utils/format'

const route = useRoute()
const router = useRouter()
const appStore = useAppStore()
const authStore = useAuthStore()

const categories = ref<CategoryItem[]>([])
const tags = ref<TagItem[]>([])
const searchInput = ref('')
const drawerOpen = ref(false)

watch(
  () => route.query.q,
  (value) => {
    searchInput.value = typeof value === 'string' ? value : ''
  },
  { immediate: true },
)

onMounted(async () => {
  if (authStore.token && !authStore.loaded) authStore.fetchMe()
  try {
    categories.value = await categoryApi.list()
  } catch {
    categories.value = []
  }
  try {
    tags.value = (await tagApi.list()).slice(0, 12)
  } catch {
    tags.value = []
  }
})

function submitSearch() {
  const keyword = searchInput.value.trim()
  drawerOpen.value = false
  router.push({ name: 'home', query: keyword ? { q: keyword } : {} })
}

function goCategory(id: number) {
  drawerOpen.value = false
  router.push({ name: 'category', params: { id } })
}

function goTag(id: number) {
  drawerOpen.value = false
  router.push({ name: 'tag', params: { id } })
}
</script>

<template>
  <header class="site-header">
    <div class="header-inner page-container">
      <div class="header-left">
        <button class="mobile-menu icon-button" type="button" aria-label="打开导航" @click="drawerOpen = true">
          <n-icon :size="22" :component="MenuOutline" />
        </button>
        <RouterLink to="/" class="brand" aria-label="返回首页">
          <span class="brand-mark">{{ initialOf(appStore.settings.site_name) }}</span>
          <span class="brand-text">{{ appStore.settings.site_name }}</span>
        </RouterLink>
      </div>

      <nav class="desktop-nav" aria-label="主导航">
        <RouterLink to="/" class="nav-link" exact-active-class="active">首页</RouterLink>
        <n-popover trigger="click" placement="bottom" :show-arrow="false" raw>
          <template #trigger>
            <button type="button" class="nav-link nav-button">
              分类 <n-icon :size="14" :component="ChevronDownOutline" />
            </button>
          </template>
          <div class="category-popover">
            <button
              v-for="category in categories"
              :key="category.id"
              type="button"
              class="popover-category"
              @click="goCategory(category.id)"
            >
              <span>{{ category.icon || '◇' }} {{ category.name }}</span>
              <small>{{ category.article_count }} 篇</small>
            </button>
            <span v-if="!categories.length" class="popover-empty">还没有分类</span>
          </div>
        </n-popover>
        <RouterLink to="/archive" class="nav-link">归档</RouterLink>
        <RouterLink to="/timeline" class="nav-link">时间线</RouterLink>
      </nav>

      <div class="header-actions">
        <form class="search-box" role="search" @submit.prevent="submitSearch">
          <n-icon :component="SearchOutline" />
          <input v-model="searchInput" type="search" placeholder="搜索文章…" aria-label="搜索文章" />
          <button type="submit" aria-label="提交搜索">搜索</button>
        </form>

        <button
          type="button"
          class="icon-button theme-button"
          :aria-label="appStore.theme === 'light' ? '切换到深色模式' : '切换到浅色模式'"
          @click="appStore.toggleTheme"
        >
          <n-icon :size="19" :component="appStore.theme === 'light' ? MoonOutline : SunnyOutline" />
        </button>

        <RouterLink v-if="authStore.isAuthenticated" :to="landingPath(authStore.permissions)" class="account-link">
          <UserAvatar :src="authStore.user?.avatar" :name="authStore.displayName || authStore.user?.username" :size="34" />
          <span>{{ authStore.displayName || '后台' }}</span>
        </RouterLink>
        <RouterLink v-else to="/login" class="login-link">
          <n-icon :component="LogInOutline" /> 登录
        </RouterLink>
      </div>
    </div>

    <n-drawer v-model:show="drawerOpen" placement="left" :width="300">
      <n-drawer-content closable>
        <template #header>
          <span class="drawer-brand"><span class="brand-mark small">{{ initialOf(appStore.settings.site_name) }}</span> {{ appStore.settings.site_name }}</span>
        </template>
        <div class="drawer-content">
          <form class="drawer-search" role="search" @submit.prevent="submitSearch">
            <n-input v-model:value="searchInput" placeholder="搜索文章…" clearable />
            <n-button type="primary" attr-type="submit">搜索</n-button>
          </form>

          <div class="drawer-links">
            <RouterLink to="/" @click="drawerOpen = false">首页</RouterLink>
            <RouterLink to="/archive" @click="drawerOpen = false">文章归档</RouterLink>
            <RouterLink to="/timeline" @click="drawerOpen = false">时间线</RouterLink>
            <RouterLink v-if="authStore.isAuthenticated" :to="landingPath(authStore.permissions)" @click="drawerOpen = false">
              <n-icon :component="PersonCircleOutline" /> 进入后台
            </RouterLink>
            <RouterLink v-else to="/login" @click="drawerOpen = false">
              <n-icon :component="LogInOutline" /> 登录 / 注册
            </RouterLink>
          </div>

          <div>
            <p class="drawer-heading">分类</p>
            <div class="drawer-categories">
              <button
                v-for="category in categories"
                :key="category.id"
                type="button"
                @click="goCategory(category.id)"
              >
                <span>{{ category.icon || '◇' }} {{ category.name }}</span>
                <small>{{ category.article_count }}</small>
              </button>
              <span v-if="!categories.length" class="muted">暂无分类</span>
            </div>
          </div>

          <div>
            <p class="drawer-heading">快捷标签</p>
            <div class="drawer-tags">
              <n-button
                v-for="tag in tags"
                :key="tag.id"
                size="small"
                round
                @click="goTag(tag.id)"
              >
                #{{ tag.name }}
              </n-button>
              <span v-if="!tags.length" class="muted">暂无标签</span>
            </div>
          </div>
        </div>
      </n-drawer-content>
    </n-drawer>
  </header>
</template>

<style scoped>
.site-header {
  position: fixed;
  inset: 0 0 auto 0;
  z-index: 100;
  height: var(--header-height);
  border-bottom: 1px solid color-mix(in srgb, var(--line) 75%, transparent);
  background: color-mix(in srgb, var(--bg) 80%, transparent);
  backdrop-filter: blur(20px) saturate(1.25);
  -webkit-backdrop-filter: blur(20px) saturate(1.25);
}

.header-inner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 24px;
  height: 100%;
}

.header-left,
.header-actions {
  display: flex;
  align-items: center;
  gap: 12px;
}

.brand {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  min-width: max-content;
  font-family: var(--font-serif);
  font-size: 21px;
  font-weight: 900;
  letter-spacing: -0.02em;
}

.brand-mark {
  display: inline-grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 11px 11px 11px 3px;
  color: var(--accent-contrast);
  background: linear-gradient(145deg, var(--accent-bright), var(--accent));
  box-shadow: 0 5px 12px rgba(var(--accent-rgb), 0.24);
  font-family: Georgia, serif;
  font-size: 21px;
  font-weight: 900;
}

.brand-mark.small {
  width: 28px;
  height: 28px;
  font-size: 17px;
}

.desktop-nav {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-right: auto;
  margin-left: 14px;
}

.nav-link {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 8px 13px;
  border: 0;
  border-radius: 9px;
  color: var(--text-soft);
  background: transparent;
  font-size: 14px;
  font-weight: 650;
  cursor: pointer;
  transition: color 0.2s ease, background 0.2s ease;
}

.nav-link:hover,
.nav-link.active,
.nav-link.router-link-active:not(.nav-button) {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.nav-button {
  font-weight: 650;
}

.category-popover {
  display: flex;
  flex-direction: column;
  gap: 4px;
  width: 220px;
  padding: 10px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--surface);
  box-shadow: var(--shadow-md);
}

.popover-category {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 9px 11px;
  border: 0;
  border-radius: 9px;
  color: var(--text);
  background: transparent;
  cursor: pointer;
  text-align: left;
}

.popover-category:hover {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.popover-category small,
.popover-empty {
  color: var(--muted);
  font-size: 12px;
}

.popover-empty {
  padding: 10px;
}

.search-box {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 208px;
  height: 38px;
  padding: 0 5px 0 12px;
  border: 1px solid var(--line);
  border-radius: 99px;
  color: var(--muted);
  background: color-mix(in srgb, var(--surface) 88%, transparent);
  transition: border-color 0.2s ease, box-shadow 0.2s ease;
}

.search-box:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 16%, transparent);
}

.search-box input {
  width: 100%;
  min-width: 0;
  border: 0;
  outline: 0;
  color: var(--text);
  background: transparent;
  font-size: 13px;
}

.search-box button {
  flex: 0 0 auto;
  padding: 5px 10px;
  border: 0;
  border-radius: 99px;
  color: var(--accent-contrast);
  background: var(--accent);
  font-size: 12px;
  font-weight: 750;
  cursor: pointer;
}

.theme-button {
  width: 38px;
  height: 38px;
}

.account-link,
.login-link {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: max-content;
  padding: 5px 11px 5px 6px;
  border: 1px solid var(--line);
  border-radius: 99px;
  background: var(--surface);
  font-size: 13px;
  font-weight: 700;
  transition: border-color 0.2s ease, transform 0.2s ease;
}

.login-link {
  padding: 8px 15px;
}

.account-link:hover,
.login-link:hover {
  border-color: var(--accent);
  transform: translateY(-1px);
}

.mobile-menu {
  display: none;
  width: 38px;
  height: 38px;
}

.drawer-brand {
  display: inline-flex;
  align-items: center;
  gap: 9px;
  font-family: var(--font-serif);
  font-weight: 850;
}

.drawer-content {
  display: flex;
  flex-direction: column;
  gap: 24px;
}

.drawer-search {
  display: flex;
  gap: 8px;
}

.drawer-search :deep(.n-input) {
  flex: 1;
}

.drawer-links {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.drawer-links a {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 10px 12px;
  border-radius: 10px;
  font-weight: 650;
}

.drawer-links a:hover {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.drawer-heading {
  margin: 0 0 10px;
  color: var(--muted);
  font-size: 12px;
  font-weight: 800;
  letter-spacing: 0.12em;
  text-transform: uppercase;
}

.drawer-categories {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.drawer-categories button {
  display: flex;
  justify-content: space-between;
  padding: 9px 12px;
  border: 0;
  border-radius: 9px;
  color: var(--text);
  background: var(--surface-soft);
  cursor: pointer;
  text-align: left;
}

.drawer-categories small {
  color: var(--muted);
}

@media (max-width: 1080px) {
  .search-box {
    width: 168px;
  }

  .desktop-nav {
    margin-left: 0;
  }
}

@media (max-width: 900px) {
  .desktop-nav,
  .search-box,
  .theme-button {
    display: none;
  }

  .mobile-menu {
    display: inline-grid;
  }

  .header-inner {
    gap: 12px;
  }

  .brand-text {
    font-size: 19px;
  }
}
</style>
