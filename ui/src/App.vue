<script setup lang="ts">
import { computed } from 'vue'
import { RouterView } from 'vue-router'
import { darkTheme, dateZhCN, zhCN, type GlobalThemeOverrides } from 'naive-ui'
import { useAppStore } from '@/stores/app'
import { buildThemePalette } from '@/utils/themeColor'

const appStore = useAppStore()
const activeTheme = computed(() => (appStore.theme === 'dark' ? darkTheme : null))
const palette = computed(() => buildThemePalette(appStore.effectiveThemeColor, appStore.theme))
const themeOverrides = computed<GlobalThemeOverrides>(() => ({
  common: {
    primaryColor: palette.value.accent,
    primaryColorHover: palette.value.hover,
    primaryColorPressed: palette.value.pressed,
    primaryColorSuppl: palette.value.accent,
    infoColor: '#4d8b83',
    successColor: '#4d8b5d',
    warningColor: '#d9a51f',
    errorColor: '#c65d4b',
    borderRadius: '10px',
    fontFamily: 'Lato, "PingFang SC", "Microsoft YaHei", system-ui, sans-serif',
    fontFamilyMono: 'Fira Code, ui-monospace, SFMono-Regular, Consolas, monospace',
  },
  Card: {
    borderRadius: '16px',
  },
  Button: {
    borderRadiusMedium: '10px',
    borderRadiusSmall: '8px',
    textColorPrimary: palette.value.accentContrast,
    textColorPrimaryHover: palette.value.accentContrast,
    textColorPrimaryPressed: palette.value.accentContrast,
    textColorPrimaryFocus: palette.value.accentContrast,
  },
  Input: {
    borderRadius: '10px',
  },
}))
</script>

<template>
  <n-config-provider
    :theme="activeTheme"
    :theme-overrides="themeOverrides"
    :locale="zhCN"
    :date-locale="dateZhCN"
  >
    <RouterView />
  </n-config-provider>
</template>
