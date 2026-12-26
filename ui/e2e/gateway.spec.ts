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

test('admin mail gateway edits pure Rust ESMTP inbound settings without TLS upload controls or env vars', async ({ page, request }) => {
  const token = await adminToken(request)
  const headers = { authorization: `Bearer ${token}` }
  const beforeResponse = await request.get(`${API}/api/admin/mailboxes/inbound-config`, { headers })
  expect(beforeResponse.ok()).toBeTruthy()
  const before = (await beforeResponse.json()).data

  await page.addInitScript((value) => localStorage.setItem('hhzx_blog_token', value), token)
  await page.goto('/admin/mail-gateway')

  await expect(page.locator('.gateway-page h1')).toHaveText('收信网关')
  const hero = page.locator('.gateway-hero')
  await expect(hero).toContainText('外部 MTA')
  await expect(hero).toContainText('内置 ESMTP:25（明文）')
  await expect(hero).toContainText('动态查询邮箱目录')
  await expect(hero).toContainText('Lettre')
  await expect(hero).toContainText('端口 25 明文 ESMTP')
  await expect(hero).toContainText('收信已启用')

  const guide = page.locator('.guide-panel')
  await expect(guide).toContainText('上线检查清单')
  await expect(guide).toContainText('TCP 25 → 内置 ESMTP 收信服务')
  await expect(guide).toContainText('Lettre')
  await expect(guide).toContainText('动态查询邮箱目录')

  // STARTTLS is not implemented by the plaintext Rust listener: the old upload controls are removed.
  const pageRoot = page.locator('.gateway-page')
  await expect(pageRoot).toContainText('当前版本端口25为明文ESMTP收信，TLS配置为后续能力')
  await expect(pageRoot.locator('#mta-cert')).toHaveCount(0)
  await expect(pageRoot.locator('#mta-key')).toHaveCount(0)
  await expect(pageRoot.locator('#mta-tls-mode')).toHaveCount(0)
  await expect(pageRoot.getByRole('button', { name: /上传|证书/ })).toHaveCount(0)

  // Edit hostname, recipient limit and timeout through the real UI controls.
  await page.getByPlaceholder('mail.example.com').fill('mx.gateway.test')
  const recipientsCard = page.locator('.limit-card').filter({ hasText: '单封邮件最多收件人' })
  await recipientsCard.locator('input').fill('33')
  await recipientsCard.locator('input').press('Tab')
  const timeoutCard = page.locator('.limit-card').filter({ hasText: 'SMTP 会话超时' })
  await timeoutCard.locator('input').fill('75')
  await timeoutCard.locator('input').press('Tab')

  await page.getByRole('button', { name: '保存并应用', exact: true }).click()
  await expect(page.locator('.n-message').last()).toContainText('收信设置已保存')
  await page.reload()

  await expect(page.getByPlaceholder('mail.example.com')).toHaveValue('mx.gateway.test')
  await expect(page.locator('.limit-card').filter({ hasText: '单封邮件最多收件人' }).locator('input')).toHaveValue('33')
  await expect(page.locator('.limit-card').filter({ hasText: 'SMTP 会话超时' }).locator('input')).toHaveValue('75')
  await expect(page.locator('.guide-panel')).toContainText('mx.gateway.test')
  await expect(page.locator('.gateway-hero')).toContainText('收信已启用')
  await expect(page.locator('.gateway-hero')).toContainText('端口 25 明文 ESMTP')

  // Values are persisted in the backend API (database), not in a container environment file.
  const configResponse = await request.get(`${API}/api/admin/mailboxes/inbound-config`, { headers })
  expect(configResponse.ok()).toBeTruthy()
  const config = (await configResponse.json()).data
  expect(config.hostname).toBe('mx.gateway.test')
  expect(config.max_recipients).toBe(33)
  expect(config.timeout_secs).toBe(75)
  expect(config.enabled).toBe(true)
  // The UI no longer offers TLS/certificate editing, so saving preserves what was already stored.
  expect(config.tls_mode).toBe(before.tls_mode)
  expect(config.tls_cert_configured).toBe(before.tls_cert_configured)
  expect(config.tls_key_configured).toBe(before.tls_key_configured)
})
