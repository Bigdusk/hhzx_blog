<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { initialOf, qqAvatarUrl, safeHttpUrl } from '@/utils/format'

const props = withDefaults(
  defineProps<{
    src?: string | null
    qq?: string | null
    name?: string | null
    size?: number
  }>(),
  { size: 40, src: null, qq: null, name: '' },
)

const failed = ref(false)
watch(
  () => [props.src, props.qq],
  () => {
    failed.value = false
  },
)

const avatarUrl = computed(() => {
  if (failed.value) return undefined
  return safeHttpUrl(props.src) || qqAvatarUrl(props.qq)
})
</script>

<template>
  <span
    class="user-avatar"
    :style="{ width: `${size}px`, height: `${size}px`, fontSize: `${Math.max(12, size * 0.36)}px` }"
  >
    <img
      v-if="avatarUrl"
      :src="avatarUrl"
      :alt="name ? `${name}的头像` : '用户头像'"
      loading="lazy"
      referrerpolicy="no-referrer"
      @error="failed = true"
    />
    <span v-else>{{ initialOf(name || qq) }}</span>
  </span>
</template>

<style scoped>
.user-avatar {
  display: inline-grid;
  flex: 0 0 auto;
  place-items: center;
  overflow: hidden;
  border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--line));
  border-radius: 50%;
  color: var(--accent-contrast);
  background: linear-gradient(145deg, var(--accent-bright), var(--accent));
  font-weight: 800;
  line-height: 1;
  box-shadow: 0 4px 12px rgba(111, 86, 20, 0.14);
}

.user-avatar img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
</style>
