import { computed, ref } from 'vue'
import { defineStore } from 'pinia'
import { authApi, setupApi } from '@/api'
import { getToken, removeToken, saveToken } from '@/api/http'
import type { AuthResponse, Profile, SetupPayload, UpdateProfilePayload, UserMailboxView, UserView } from '@/types'

export const useAuthStore = defineStore('auth', () => {
  const token = ref(getToken())
  const user = ref<UserView | null>(null)
  const roles = ref<string[]>([])
  const permissions = ref<string[]>([])
  const mailbox = ref<UserMailboxView | null>(null)
  const loaded = ref(false)
  let meRequest: Promise<boolean> | null = null

  const isAuthenticated = computed(() => Boolean(token.value))
  const isAdmin = computed(() => permissions.value.includes('*'))
  const displayName = computed(() => user.value?.nickname || user.value?.username || '')

  function applyProfile(profile: Profile) {
    user.value = profile.user
    roles.value = [...profile.roles]
    permissions.value = [...profile.permissions]
    mailbox.value = profile.mailbox ?? null
    loaded.value = true
  }

  function setSession(payload: AuthResponse) {
    token.value = payload.token
    saveToken(payload.token)
    applyProfile(payload)
  }

  function clearSession() {
    token.value = ''
    user.value = null
    roles.value = []
    permissions.value = []
    mailbox.value = null
    loaded.value = false
    removeToken()
  }

  async function login(payload: { username: string; password: string }) {
    const response = await authApi.login(payload)
    setSession(response)
    return response
  }

  async function register(payload: { username: string; email?: string; password: string; nickname?: string }) {
    const response = await authApi.register(payload)
    setSession(response)
    return response
  }

  async function setup(payload: SetupPayload) {
    const response = await setupApi.install(payload)
    setSession(response)
    return response
  }

  async function fetchMe(force = false): Promise<boolean> {
    if (!token.value) {
      loaded.value = true
      return false
    }
    if (loaded.value && !force) return true
    if (meRequest) return meRequest
    // Deduplicate concurrent /auth/me requests (guard, header and admin layout may all ask).
    const request = authApi
      .me()
      .then((profile) => {
        applyProfile(profile)
        return true
      })
      .catch(() => {
        clearSession()
        return false
      })
      .finally(() => {
        if (meRequest === request) meRequest = null
      })
    meRequest = request
    return request
  }

  function hasPermission(permission?: string): boolean {
    if (!permission) return true
    return permissions.value.includes('*') || permissions.value.includes(permission)
  }

  async function updateProfile(payload: UpdateProfilePayload) {
    const profile = await authApi.updateProfile(payload)
    applyProfile(profile)
    return profile
  }

  return {
    token,
    user,
    roles,
    permissions,
    mailbox,
    loaded,
    isAuthenticated,
    isAdmin,
    displayName,
    applyProfile,
    setSession,
    clearSession,
    login,
    register,
    setup,
    fetchMe,
    hasPermission,
    updateProfile,
  }
})
