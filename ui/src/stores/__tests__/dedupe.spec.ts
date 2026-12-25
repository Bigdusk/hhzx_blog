import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'

const mocks = vi.hoisted(() => ({
  settingsGet: vi.fn(),
  setupStatus: vi.fn(),
  me: vi.fn(),
}))

vi.mock('@/api', () => ({
  settingsApi: { get: mocks.settingsGet },
  setupApi: { status: mocks.setupStatus },
  authApi: { me: mocks.me },
}))

import { useAppStore } from '../app'
import { useAuthStore } from '../auth'

describe('store request deduplication', () => {
  beforeEach(() => {
    localStorage.clear()
    setActivePinia(createPinia())
    vi.clearAllMocks()
  })

  it('shares one in-flight settings request between concurrent callers and reuses the result', async () => {
    let resolveSettings!: (value: Record<string, unknown>) => void
    mocks.settingsGet.mockImplementationOnce(() => new Promise((resolve) => { resolveSettings = resolve }))
    const store = useAppStore()
    const first = store.fetchSettings()
    const second = store.fetchSettings()
    expect(mocks.settingsGet).toHaveBeenCalledTimes(1)
    resolveSettings({ site_name: '并发合并测试', theme_color: '#267c75' })
    const [a, b] = await Promise.all([first, second])
    expect(a.site_name).toBe('并发合并测试')
    expect(b.site_name).toBe('并发合并测试')
    await store.fetchSettings()
    expect(mocks.settingsGet).toHaveBeenCalledTimes(1)
    expect(mocks.setupStatus).not.toHaveBeenCalled()
  })

  it('shares one in-flight /auth/me request and caches the loaded profile', async () => {
    localStorage.setItem('hhzx_blog_token', 'test-token')
    let resolveMe!: (value: Record<string, unknown>) => void
    mocks.me.mockImplementationOnce(() => new Promise((resolve) => { resolveMe = resolve }))
    const store = useAuthStore()
    const first = store.fetchMe()
    const second = store.fetchMe()
    expect(mocks.me).toHaveBeenCalledTimes(1)
    resolveMe({
      user: { id: 1, username: 'demo', nickname: 'Demo', email: null, avatar: null, email_verified: true, created_at: null, updated_at: null },
      roles: ['管理员'],
      permissions: ['*'],
      mailbox: {
        id: 7,
        address: 'demo@hhzx.local',
        local_part: 'demo',
        domain: 'hhzx.local',
        display_name: 'Demo',
        status: 'active',
        source: 'auto',
        created_at: null,
      },
    })
    const [a, b] = await Promise.all([first, second])
    expect(a).toBe(true)
    expect(b).toBe(true)
    expect(store.displayName).toBe('Demo')
    expect(store.mailbox?.address).toBe('demo@hhzx.local')
    expect(store.hasPermission('settings:manage')).toBe(true)
    await store.fetchMe()
    expect(mocks.me).toHaveBeenCalledTimes(1)
  })
})
