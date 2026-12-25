import { computed, ref, watch } from 'vue'
import { defineStore } from 'pinia'
import { settingsApi, setupApi } from '@/api'
import type { SiteSettings } from '@/types'
import { DEFAULT_THEME_COLOR, buildThemePalette, normalizeHex } from '@/utils/themeColor'

const THEME_KEY = 'hhzx_blog_theme'
const LEGACY_THEME_COLOR_KEY = 'hhzx_blog_theme_color'

export const defaultSettings: SiteSettings = {
  site_name: 'Hhzx Blog',
  site_description: '记录代码与生活，也记录一个毕业设计的成长。',
  hero_badge: 'A PERSONAL BLOG · SINCE 2024',
  hero_title: 'Hello world',
  hero_quote: '无根树，花正幽，贪恋荣华谁肯休。\n浮生事，苦海舟，荡去飘来不自由。',
  hero_description: '记录代码与生活，也记录一个毕业设计的成长。',
  hero_button_text: '开始阅读',
  hero_background_image: '',
  hero_left_image: '',
  hero_right_image: '',
  author_name: 'Hhzx',
  author_avatar: '',
  author_bio: '一个正在把毕业设计认真做完的开发者。',
  footer_text: 'Hhzx Blog · 用文字记录成长',
  footer_html: '',
  icp: '',
  comment_require_approval: false,
  theme_color: DEFAULT_THEME_COLOR,
}

export const useAppStore = defineStore('app', () => {
  const savedTheme = localStorage.getItem(THEME_KEY)
  const theme = ref<'light' | 'dark'>(savedTheme === 'dark' ? 'dark' : 'light')
  // Theme colors are managed globally by administrators in site settings.
  // Remove any preference saved by the short-lived visitor-level picker.
  localStorage.removeItem(LEGACY_THEME_COLOR_KEY)
  const settings = ref<SiteSettings>({ ...defaultSettings })
  const settingsLoaded = ref(false)
  const needsSetup = ref<boolean | null>(null)
  let settingsRequest: Promise<SiteSettings> | null = null
  const effectiveThemeColor = computed(
    () => normalizeHex(settings.value.theme_color) || DEFAULT_THEME_COLOR,
  )

  function applyTheme() {
    const root = document.documentElement
    const palette = buildThemePalette(effectiveThemeColor.value, theme.value)
    root.dataset.theme = theme.value
    root.style.colorScheme = theme.value
    root.style.setProperty('--accent', palette.accent)
    root.style.setProperty('--accent-strong', palette.accentStrong)
    root.style.setProperty('--accent-soft', palette.accentSoft)
    root.style.setProperty('--accent-bright', palette.accentBright)
    root.style.setProperty('--accent-contrast', palette.accentContrast)
    root.style.setProperty('--accent-rgb', palette.accentRgb)
    root.style.setProperty('--shadow-accent', palette.shadow)
  }

  watch(
    [theme, effectiveThemeColor],
    ([value]) => {
      localStorage.setItem(THEME_KEY, value)
      applyTheme()
    },
    { immediate: true },
  )

  function toggleTheme() {
    theme.value = theme.value === 'light' ? 'dark' : 'light'
  }

  async function fetchSettings(force = false) {
    if (settingsLoaded.value && !force) return settings.value
    if (settingsRequest) return settingsRequest
    // Router guards, header and pages often ask for settings in the same tick; share one request.
    const request = settingsApi
      .get()
      .then((loaded) => {
        settings.value = { ...defaultSettings, ...loaded }
        settingsLoaded.value = true
        return settings.value
      })
      .catch(() => settings.value)
      .finally(() => {
        if (settingsRequest === request) settingsRequest = null
      })
    settingsRequest = request
    return request
  }

  function setSettings(value: SiteSettings) {
    settings.value = { ...defaultSettings, ...value }
    settingsLoaded.value = true
  }

  async function fetchSetup(force = false): Promise<boolean> {
    if (!force && needsSetup.value !== null) return needsSetup.value
    try {
      const result = await setupApi.status()
      needsSetup.value = result.needs_setup
    } catch {
      needsSetup.value = false
    }
    return needsSetup.value
  }

  function setNeedsSetup(value: boolean) {
    needsSetup.value = value
  }

  return {
    theme,
    effectiveThemeColor,
    settings,
    settingsLoaded,
    needsSetup,
    toggleTheme,
    fetchSettings,
    setSettings,
    applyTheme,
    fetchSetup,
    setNeedsSetup,
  }
})
