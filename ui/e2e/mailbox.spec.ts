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

test('registration page previews and assigns a managed mailbox without a contact email', async ({ page, request }) => {
  const policyResponse = await request.get(`${API}/api/mailboxes/policy`)
  expect(policyResponse.ok()).toBeTruthy()
  const policy = (await policyResponse.json()).data as { domain: string; auto_assign: boolean }
  expect(policy.auto_assign).toBe(true)

  const username = `ui${Date.now().toString(36)}`
  const password = 'UiMailbox@123456'
  const expectedAddress = `${username}@${policy.domain}`
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(String(error)))
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text())
  })

  await page.goto('/login')
  await page.locator('.n-tabs-tab').filter({ hasText: '注册' }).click()
  await page.getByPlaceholder('3-30 位字母/数字').fill(username)
  await expect(page.locator('.mailbox-hint')).toContainText(expectedAddress)
  await expect(page.getByText('注册后自动分配站内邮箱')).toBeVisible()
  await page.getByPlaceholder('用于验证与找回密码，可留空').fill('')
  await page.getByPlaceholder('至少 8 位，包含字母和数字').fill(password)
  await page.getByPlaceholder('再次输入密码').fill(password)
  await page.getByRole('button', { name: /注册并登录/ }).click()
  await page.waitForURL('**/admin')
  await expect(page.locator('.n-message')).toContainText(expectedAddress)

  // The assigned address is persisted and shown in the profile.
  await page.goto('/admin/profile')
  const mailboxCard = page.locator('.my-mailbox')
  await expect(mailboxCard).toContainText('我的邮箱地址')
  await expect(mailboxCard.locator('strong')).toHaveText(expectedAddress)
  await expect(mailboxCard).toContainText('注册时由系统自动分配')

  // It also works as a real login identifier.
  const loginResponse = await request.post(`${API}/api/auth/login`, {
    data: { username: expectedAddress.toUpperCase(), password },
  })
  expect(loginResponse.status()).toBe(200)
  const registeredToken = await page.evaluate(() => localStorage.getItem('hhzx_blog_token'))
  expect(registeredToken).toBeTruthy()
  const meResponse = await request.get(`${API}/api/auth/me`, {
    headers: { authorization: `Bearer ${registeredToken}` },
  })
  expect(meResponse.ok()).toBeTruthy()
  const me = (await meResponse.json()).data
  expect(me.mailbox.address).toBe(expectedAddress)
  expect(me.user.email).toBeNull()

  // Cleanup test data so repeated local runs stay deterministic.
  const token = await adminToken(request)
  const headers = { authorization: `Bearer ${token}` }
  const mailboxId = me.mailbox.id as number
  const userId = me.user.id as number
  expect((await request.delete(`${API}/api/admin/users/${userId}`, { headers })).ok()).toBeTruthy()
  expect((await request.delete(`${API}/api/admin/mailboxes/${mailboxId}`, { headers })).ok()).toBeTruthy()
  expect(errors).toEqual([])
})

test('admin mailbox page creates, searches, edits, toggles and deletes an unbound address', async ({ page, request }) => {
  const token = await adminToken(request)
  const suffix = Date.now().toString(36)
  const address = `ui-${suffix}@ui.test`
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(String(error)))
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text())
  })
  await page.addInitScript((value) => localStorage.setItem('hhzx_blog_token', value), token)
  await page.goto('/admin/mailboxes')

  await expect(page.locator('.admin-content h1')).toHaveText('邮箱管理')
  await expect(page.locator('.mailbox-stats')).toContainText('邮箱地址总数')
  await expect(page.locator('.mailbox-stats')).toContainText('未绑定用户')
  await expect(page.locator('.n-data-table')).toContainText('hhzx@hhzx.local')
  await expect(page.locator('.n-data-table')).toContainText('注册自动分配')
  // Mailbox management points at the pure Rust ESMTP inbound service and Lettre outbound delivery.
  const configNote = page.locator('.config-note')
  await expect(configNote).toContainText('纯 Rust 内置 ESMTP 收信服务（端口 25，动态查询邮箱目录）')
  await expect(configNote).toContainText('外发邮件由 Lettre 负责投递')

  await page.locator('.head-actions').getByRole('button', { name: '创建邮箱' }).click()
  let modal = page.locator('.n-modal').filter({ hasText: '创建邮箱地址' })
  await expect(modal).toBeVisible()
  await modal.getByPlaceholder(/留空自动生成/).fill(address)
  await modal.getByPlaceholder('例如：客服邮箱、运维团队').fill('UI 自动化邮箱')
  await modal.getByRole('button', { name: '创建邮箱', exact: true }).click()
  await expect(modal).toBeHidden()

  const search = page.getByPlaceholder('搜索邮箱地址、用户或备注')
  await search.fill(address)
  await page.getByRole('button', { name: '筛选', exact: true }).click()
  const row = page.locator('.n-data-table-tr').filter({ hasText: address })
  await expect(row).toBeVisible()
  await expect(row).toContainText('未绑定用户')
  await expect(row).toContainText('管理员创建')
  await expect(row).toContainText('UI 自动化邮箱')

  // Edit metadata; the mailbox stays unbound.
  await row.getByRole('button', { name: '编辑', exact: true }).click()
  modal = page.locator('.n-modal').filter({ hasText: '编辑邮箱地址' })
  await expect(modal).toBeVisible()
  await expect(modal.getByPlaceholder('例如：客服邮箱、运维团队')).toHaveValue('UI 自动化邮箱')
  await modal.getByPlaceholder('例如：客服邮箱、运维团队').fill('UI 自动化邮箱（已编辑）')
  await modal.getByPlaceholder('仅管理员可见，用于记录用途或分配说明').fill('E2E 备注')
  await modal.getByRole('button', { name: '保存修改' }).click()
  await expect(modal).toBeHidden()
  await expect(row).toContainText('UI 自动化邮箱（已编辑）')
  await expect(row).toContainText('未绑定用户')
  await expect(row).toContainText('E2E 备注')

  // Disable and re-enable using the quick action.
  await row.getByRole('button', { name: '停用', exact: true }).click()
  await expect(row).toContainText('已停用')
  await expect(row.getByRole('button', { name: '启用', exact: true })).toBeVisible()
  await row.getByRole('button', { name: '启用', exact: true }).click()
  await expect(row).toContainText('正常')
  await expect(row.getByRole('button', { name: '停用', exact: true })).toBeVisible()

  // Delete through the confirmation dialog.
  await row.getByRole('button', { name: '删除', exact: true }).click()
  const confirm = page.locator('.n-dialog').filter({ hasText: '删除邮箱地址' })
  await expect(confirm).toBeVisible()
  await confirm.getByRole('button', { name: '确认删除' }).click()
  await expect(confirm).toBeHidden()
  await expect(page.locator('.n-data-table')).not.toContainText(address)
  await expect(page.locator('.table-empty')).toContainText('没有符合条件的邮箱')
  expect(errors).toEqual([])
})
