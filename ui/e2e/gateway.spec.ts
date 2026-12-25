import { expect, test, type APIRequestContext } from '@playwright/test'

const API = process.env.E2E_API_URL || 'http://127.0.0.1:8888'

async function adminToken(request: APIRequestContext): Promise<string> {
  const response = await request.post(`${API}/api/auth/login`, {
    data: { username: 'hhzx', password: 'Admin@123456' },
  })
  expect(response.ok()).toBeTruthy()
  const payload = await response.json()
  return payload.data.token as string
}

test('admin mail gateway page saves all mail-facing settings without environment variables', async ({ page, request }) => {
  const token = await adminToken(request)
  await page.addInitScript((value) => localStorage.setItem('hhzx_blog_token', value), token)
  await page.goto('/admin/mail-gateway')

  await expect(page.locator('.gateway-page h1')).toHaveText('收信网关')
  await expect(page.locator('.gateway-hero')).toContainText('外部 MTA → Postfix:25')
  await expect(page.locator('.guide-panel')).toContainText('上线检查清单')
  await expect(page.getByText('证书：未配置')).toBeVisible()
  await expect(page.getByText('私钥：未配置')).toBeVisible()

  // Edit hostname, recipient limit, timeout and TLS mode through the real UI controls.
  await page.getByPlaceholder('mail.example.com').fill('mx.gateway.test')
  const recipientsCard = page.locator('.limit-card').filter({ hasText: '单封邮件最多收件人' })
  await recipientsCard.locator('input').fill('33')
  await recipientsCard.locator('input').press('Tab')
  const timeoutCard = page.locator('.limit-card').filter({ hasText: 'SMTP 会话超时' })
  await timeoutCard.locator('input').fill('75')
  await timeoutCard.locator('input').press('Tab')
  const tlsSelect = page.locator('.admin-panel').filter({ hasText: 'STARTTLS 与证书' }).locator('.n-select').first()
  await tlsSelect.click()
  await page.locator('.n-base-select-option').filter({ hasText: '强制 STARTTLS（拒绝明文投递）' }).click()

  await page.getByRole('button', { name: '保存并应用', exact: true }).click()
  await expect(page.locator('.n-message').last()).toContainText('收信设置已保存')
  await page.reload()

  await expect(page.getByPlaceholder('mail.example.com')).toHaveValue('mx.gateway.test')
  await expect(page.locator('.limit-card').filter({ hasText: '单封邮件最多收件人' }).locator('input')).toHaveValue('33')
  await expect(page.locator('.limit-card').filter({ hasText: 'SMTP 会话超时' }).locator('input')).toHaveValue('75')
  await expect(page.locator('.guide-panel')).toContainText('mx.gateway.test')
  await expect(page.locator('.gateway-hero')).toContainText('收信已启用')
  await expect(page.locator('.gateway-hero')).toContainText('强制 STARTTLS')

  // Values are persisted in the backend API (database), not in a container environment file.
  const configResponse = await request.get(`${API}/api/admin/mailboxes/inbound-config`, {
    headers: { authorization: `Bearer ${token}` },
  })
  expect(configResponse.ok()).toBeTruthy()
  const config = (await configResponse.json()).data
  expect(config.hostname).toBe('mx.gateway.test')
  expect(config.max_recipients).toBe(33)
  expect(config.timeout_secs).toBe(75)
  expect(config.tls_mode).toBe('mandatory')
  expect(config.enabled).toBe(true)
})
