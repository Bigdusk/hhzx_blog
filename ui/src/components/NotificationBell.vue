<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { CheckmarkDoneOutline, NotificationsOutline } from '@vicons/ionicons5'
import { notificationApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import type { NotificationItem } from '@/types'
import { formatDateTime } from '@/utils/format'

const router = useRouter()
const auth = useAuthStore()
const items = ref<NotificationItem[]>([])
const unread = ref(0)
const loading = ref(false)
const show = ref(false)
let timer: number | undefined

async function loadNotifications() {
  if (!auth.isAuthenticated) return
  loading.value = true
  try {
    const page = await notificationApi.list({ page: 1, size: 8 })
    items.value = page.items
    unread.value = page.unread
  } catch {
    // Keep previous notifications if fetching fails.
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  loadNotifications()
  timer = window.setInterval(loadNotifications, 30000)
})
onUnmounted(() => {
  if (timer) window.clearInterval(timer)
})

async function openNotification(item: NotificationItem) {
  if (!item.read) {
    try {
      await notificationApi.read(item.id)
    } catch {
      // Keep the local unread state untouched when the server did not acknowledge the read.
      return
    }
    item.read = true
    unread.value = Math.max(0, unread.value - 1)
  }
  show.value = false
  if (item.link && item.link.startsWith('/')) router.push(item.link)
}

async function readAll() {
  try {
    await notificationApi.readAll()
  } catch {
    // Do not clear local unread state unless the server confirms it.
    return
  }
  items.value.forEach((item) => (item.read = true))
  unread.value = 0
}
</script>

<template>
  <n-popover v-model:show="show" trigger="click" placement="bottom-end" :show-arrow="false" raw>
    <template #trigger>
      <button type="button" class="notification-trigger icon-button" aria-label="通知中心">
        <n-badge :value="unread" :max="99" :show="unread > 0" :offset="[3, -1]">
          <n-icon :size="19" :component="NotificationsOutline" />
        </n-badge>
      </button>
    </template>
    <div class="notification-panel">
      <div class="panel-head">
        <strong>通知</strong>
        <button v-if="unread > 0" type="button" @click="readAll"><n-icon :component="CheckmarkDoneOutline" /> 全部已读</button>
      </div>
      <n-spin :show="loading">
        <div v-if="items.length" class="notification-list">
          <button
            v-for="item in items"
            :key="item.id"
            type="button"
            class="notification-item"
            :class="{ unread: !item.read }"
            @click="openNotification(item)"
          >
            <span class="dot"></span>
            <span class="content">
              <strong>{{ item.title }}</strong>
              <span>{{ item.content }}</span>
              <small>{{ formatDateTime(item.created_at) }}</small>
            </span>
          </button>
        </div>
        <div v-else class="empty-notifications">暂时没有新通知</div>
      </n-spin>
    </div>
  </n-popover>
</template>

<style scoped>
.notification-trigger {
  position: relative;
  width: 38px;
  height: 38px;
}

.notification-panel {
  width: 330px;
  max-width: calc(100vw - 24px);
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 15px;
  background: var(--surface);
  box-shadow: var(--shadow-md);
}

.panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 13px 15px;
  border-bottom: 1px solid var(--line);
}

.panel-head button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0;
  border: 0;
  color: var(--accent-strong);
  background: transparent;
  font-size: 12px;
  cursor: pointer;
}

.notification-list {
  max-height: 380px;
  overflow-y: auto;
}

.notification-item {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  width: 100%;
  padding: 12px 14px;
  border: 0;
  border-bottom: 1px solid var(--line);
  color: inherit;
  background: transparent;
  cursor: pointer;
  text-align: left;
}

.notification-item:last-child {
  border-bottom: 0;
}

.notification-item:hover {
  background: var(--surface-soft);
}

.notification-item .dot {
  flex: 0 0 auto;
  width: 7px;
  height: 7px;
  margin-top: 6px;
  border-radius: 50%;
  background: var(--line-strong);
}

.notification-item.unread .dot {
  background: var(--accent);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 20%, transparent);
}

.notification-item .content {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.notification-item strong {
  font-size: 13px;
}

.notification-item .content > span {
  display: -webkit-box;
  overflow: hidden;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.55;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.notification-item small {
  color: var(--muted);
  font-size: 10.5px;
}

.empty-notifications {
  padding: 32px 16px;
  color: var(--muted);
  font-size: 13px;
  text-align: center;
}
</style>
