import { expect, test } from '@playwright/test'

const API = process.env.E2E_API_URL || 'http://127.0.0.1:8888'

async function adminToken(request: import('@playwright/test').APIRequestContext): Promise<string> {
  const response = await request.post(`${API}/api/auth/login`, {
    data: { username: 'hhzx', password: 'Admin@123456' },
  })
  expect(response.ok()).toBeTruthy()
  const payload = await response.json()
  return payload.data.token as string
}

test('admin outbox and SEO pages expose retry and batch recheck controls', async ({ page, request }) => {
  const token = await adminToken(request)
  await request.post(`${API}/api/subscriptions`, {
    data: { email: `e2e-${Date.now()}@example.com`, name: 'E2E 测试' },
  })
  await page.addInitScript((value) => localStorage.setItem('hhzx_blog_token', value), token)
  await page.goto('/admin/audit')
  const emailTab = page.locator('.n-tabs-tab').filter({ hasText: '邮件发件箱' })
  await expect(emailTab).toBeVisible()
  await emailTab.click()
  await expect(page.locator('.n-data-table')).toBeVisible()
  await expect(page.locator('.n-data-table').getByRole('button', { name: '重试发送' }).first()).toBeVisible()

  await page.goto('/admin/seo')
  await expect(page.getByRole('button', { name: '批量复检' })).toBeVisible()
  await expect(page.getByRole('button', { name: '保存配置' })).toBeVisible()
})
