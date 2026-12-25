import net from 'node:net'
import { expect, test, type APIRequestContext } from '@playwright/test'

const API = process.env.E2E_API_URL || 'http://127.0.0.1:8888'
const SMTP_PORT = Number(process.env.E2E_INBOUND_SMTP_PORT || 2525)

async function adminToken(request: APIRequestContext): Promise<string> {
  const response = await request.post(`${API}/api/auth/login`, {
    data: { username: 'hhzx', password: 'Admin@123456' },
  })
  expect(response.ok()).toBeTruthy()
  const payload = await response.json()
  return payload.data.token as string
}

/** Minimal SMTP client used to exercise the real built-in inbound listener during E2E. */
function deliverSmtpMail(recipient: string, rawMessage: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection({ host: '127.0.0.1', port: SMTP_PORT })
    let buffer = ''
    let stage = 0
    const fail = (reason: string) => {
      socket.destroy()
      reject(new Error(reason))
    }
    socket.setTimeout(10_000, () => fail('SMTP test client timed out'))
    socket.setEncoding('utf8')
    socket.on('error', reject)
    const advance = (line: string) => {
      const code = line.slice(0, 3)
      if (stage === 0 && code === '220') {
        stage = 1
        socket.write('EHLO e2e.example.test\r\n')
      } else if (stage === 1 && code === '250') {
        stage = 2
        socket.write('MAIL FROM:<e2e@example.com>\r\n')
      } else if (stage === 2 && code === '250') {
        stage = 3
        socket.write(`RCPT TO:<${recipient}>\r\n`)
      } else if (stage === 3 && code === '250') {
        stage = 4
        socket.write('DATA\r\n')
      } else if (stage === 4 && code === '354') {
        stage = 5
        socket.write(`${rawMessage}\r\n.\r\n`)
      } else if (stage === 5 && code === '250') {
        stage = 6
        socket.write('QUIT\r\n')
      } else if (stage === 6 && code === '221') {
        socket.end()
        resolve()
      } else {
        fail(`Unexpected SMTP reply at stage ${stage}: ${line}`)
      }
    }
    socket.on('data', (chunk: string) => {
      buffer += chunk
      let newline = buffer.indexOf('\r\n')
      while (newline >= 0) {
        const line = buffer.slice(0, newline)
        buffer = buffer.slice(newline + 2)
        if (line.length >= 4 && line[3] === '-') {
          newline = buffer.indexOf('\r\n')
          continue
        }
        if (line.length >= 3) advance(line)
        newline = buffer.indexOf('\r\n')
      }
    })
  })
}

test('inbound email is stored and readable in the sanitized inbox views', async ({ page, request }) => {
  const token = await adminToken(request)
  const suffix = Date.now().toString(36)
  const subject = `E2E Inbox Check ${suffix}`
  const raw = [
    'From: E2E Sender <e2e@example.com>',
    'To: hhzx@hhzx.local',
    `Subject: ${subject}`,
    `Message-ID: <e2e-${suffix}@example.com>`,
    'MIME-Version: 1.0',
    'Content-Type: text/html; charset=utf-8',
    '',
    '<html><body><h2>收件箱端到端测试</h2><p>Hello <b>inbox</b></p>',
    '<script>window.__mail_xss=1</script>',
    '<img src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==" onerror="window.__mail_xss=2">',
    '<a href="https://example.com/">safe link</a></body></html>',
  ].join('\r\n')
  await deliverSmtpMail('hhzx@hhzx.local', raw)

  await page.addInitScript((value) => localStorage.setItem('hhzx_blog_token', value), token)
  await page.goto('/admin/inbox')
  await expect(page.locator('.inbox-page h1')).toHaveText('我的收件箱')
  await expect(page.locator('.inbox-banner')).toContainText('hhzx@hhzx.local')

  // Only search by the unique subject so other test messages cannot interfere.
  const search = page.getByPlaceholder('搜索发件人、主题、摘要或正文')
  await search.fill(subject)
  await page.getByRole('button', { name: '搜索', exact: true }).click()
  const row = page.locator('.n-data-table-tr').filter({ hasText: subject })
  await expect(row).toBeVisible()
  await expect(row).toContainText('未读')
  await expect(row).toContainText('E2E Sender')
  await expect(row).toContainText('e2e@example.com')
  await expect(row).toContainText('收件箱端到端测试')

  await row.getByRole('button', { name: '阅读', exact: true }).click()
  const modal = page.locator('.n-modal').filter({ hasText: subject })
  await expect(modal).toBeVisible()
  await expect(modal).toContainText('E2E Sender <e2e@example.com>')
  await expect(modal).toContainText('hhzx@hhzx.local')
  // Plain-text view is derived from the HTML part, excluding scripts and style blocks.
  await expect(modal.locator('.mail-text-body')).toContainText('收件箱端到端测试')
  await expect(modal.locator('.mail-text-body')).toContainText('Hello inbox')
  await expect(modal.locator('.mail-text-body')).not.toContainText('window.__mail_xss')
  expect(await page.evaluate(() => (window as unknown as Record<string, unknown>).__mail_xss)).toBeUndefined()

  // The optional HTML view is sanitized before rendering.
  await modal.getByRole('button', { name: '网页视图' }).click()
  const htmlBody = modal.locator('.mail-html-body')
  await expect(htmlBody).toBeVisible()
  await expect(htmlBody).toContainText('收件箱端到端测试')
  await expect(htmlBody.locator('b')).toHaveText('inbox')
  await expect(htmlBody.locator('a')).toHaveAttribute('href', 'https://example.com/')
  expect(await htmlBody.locator('script').count()).toBe(0)
  expect(await htmlBody.locator('img').count()).toBe(0)
  expect(await page.evaluate(() => (window as unknown as Record<string, unknown>).__mail_xss)).toBeUndefined()
  await expect(modal.locator('.mail-safety-note')).toContainText('不会自动加载远程图片或跟踪像素')

  await modal.getByRole('button', { name: '关闭', exact: true }).click()
  await expect(modal).toBeHidden()
  // Opening the message refreshed the list and marked this mailbox's copy as read.
  await expect(row).toContainText('已读')

  // Delete from the list and verify the filtered table becomes empty.
  await row.getByRole('button', { name: '删除', exact: true }).click()
  const confirm = page.locator('.n-dialog').filter({ hasText: '删除邮件' })
  await expect(confirm).toBeVisible()
  await confirm.getByRole('button', { name: '确认删除' }).click()
  await expect(confirm).toBeHidden()
  await expect(page.locator('.n-data-table')).not.toContainText(subject)
  await expect(page.locator('.table-empty')).toContainText('没有符合条件的邮件')
})

test('admin mailbox row opens the administrator inbox scope for that address', async ({ page, request }) => {
  const token = await adminToken(request)
  await page.addInitScript((value) => localStorage.setItem('hhzx_blog_token', value), token)
  await page.goto('/admin/mailboxes')
  const row = page.locator('.n-data-table-tr').filter({ hasText: 'hhzx@hhzx.local' })
  await expect(row).toBeVisible()
  await row.getByRole('button', { name: '收件', exact: true }).click()
  await page.waitForURL('**/admin/inbox?mailbox_id=*')
  await expect(page.locator('.inbox-page h1')).toHaveText('邮箱收件箱')
  await expect(page.locator('.inbox-banner')).toContainText('hhzx@hhzx.local')
  await expect(page.locator('.inbox-page')).toContainText('管理员正在查看')
  await expect(page.getByRole('button', { name: '返回邮箱管理' })).toBeVisible()
})
