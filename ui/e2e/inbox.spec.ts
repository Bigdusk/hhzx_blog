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
  await expect(page.locator('.inbox-banner')).toContainText('投递模式')
  await expect(page.getByRole('tab', { name: '收件箱', exact: true })).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByRole('tab', { name: '已发送', exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: '写邮件', exact: true })).toBeVisible()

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
  // Rich HTML is the default view when body_html exists and is sanitized before rendering.
  const htmlBody = modal.locator('.mail-html-body')
  await expect(htmlBody).toBeVisible()
  await expect(htmlBody).toContainText('收件箱端到端测试')
  await expect(htmlBody.locator('b')).toHaveText('inbox')
  await expect(htmlBody.locator('a')).toHaveAttribute('href', 'https://example.com/')
  expect(await htmlBody.locator('script').count()).toBe(0)
  expect(await htmlBody.locator('img').count()).toBe(0)
  expect(await page.evaluate(() => (window as unknown as Record<string, unknown>).__mail_xss)).toBeUndefined()
  await expect(modal.locator('.mail-safety-note')).toContainText('不会自动加载远程资源或跟踪像素')

  // The original plain-text / HTML switch is kept; plain-text view still excludes scripts and style blocks.
  await modal.getByRole('button', { name: '纯文本', exact: true }).click()
  const textBody = modal.locator('.mail-text-body')
  await expect(textBody).toBeVisible()
  await expect(textBody).toContainText('收件箱端到端测试')
  await expect(textBody).toContainText('Hello inbox')
  await expect(textBody).not.toContainText('window.__mail_xss')
  await modal.getByRole('button', { name: '网页视图', exact: true }).click()
  await expect(modal.locator('.mail-html-body')).toBeVisible()
  expect(await page.evaluate(() => (window as unknown as Record<string, unknown>).__mail_xss)).toBeUndefined()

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
  await expect(page.locator('.inbox-banner')).toContainText('投递模式')
  await expect(page.locator('.inbox-page')).toContainText('管理员正在查看')
  await expect(page.getByRole('button', { name: '返回邮箱管理' })).toBeVisible()
  // The admin mint scope stays read-only for someone else's mailbox: no own Sent folder, no compose.
  await expect(page.locator('.inbox-page [role="tab"]')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '写邮件', exact: true })).toHaveCount(0)
  await expect(page.locator('.inbox-page')).not.toContainText('已发送文件夹')
})

test('a signed-in user can compose mail and manage the Sent folder', async ({ page, request }) => {
  const token = await adminToken(request)
  const headers = { authorization: `Bearer ${token}` }
  const suffix = Date.now().toString(36)
  const meResponse = await request.get(`${API}/api/inbox/messages?page=1&size=1`, { headers })
  expect(meResponse.ok()).toBeTruthy()
  const meData = (await meResponse.json()).data
  const address = meData.mailbox.address as string
  const deliveryMode = meData.delivery_mode as 'direct' | 'relay' | 'outbox'

  await page.addInitScript((value) => localStorage.setItem('hhzx_blog_token', value), token)
  await page.goto('/admin/inbox')

  await expect(page.locator('.inbox-page h1')).toHaveText('我的收件箱')
  const banner = page.locator('.inbox-banner')
  await expect(banner).toContainText(address)
  await expect(banner).toContainText('投递模式')
  await expect(banner).toContainText(
    deliveryMode === 'relay' ? 'SMTP中继' : deliveryMode === 'direct' ? 'Lettre MX直投' : '仅记录',
  )
  await expect(page.getByRole('tab', { name: '收件箱', exact: true })).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByRole('tab', { name: '已发送', exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: '写邮件', exact: true })).toBeVisible()

  const composeModal = page.locator('.mail-composer')
  const sentDetailModal = page.locator('.n-modal').filter({ has: page.locator('.sent-detail') })

  // Send to self: local delivery succeeds in every delivery mode.
  const localSubject = `E2E Local Compose ${suffix}`
  const localBody = `Hello from the compose window ${suffix}.`
  await page.getByRole('button', { name: '写邮件', exact: true }).click()
  await expect(composeModal).toBeVisible()
  await expect(composeModal.locator('.compose-title')).toHaveText('新邮件')
  await expect(composeModal.locator('.compose-sender-row')).toContainText(address)
  await composeModal.getByLabel('收件人', { exact: true }).fill(address)
  await composeModal.getByRole('button', { name: '添加抄送', exact: true }).click()
  await composeModal.getByRole('button', { name: '添加密送', exact: true }).click()
  await composeModal.getByLabel('抄送', { exact: true }).fill('')
  await composeModal.getByLabel('密送', { exact: true }).fill('')
  await composeModal.getByLabel('主题', { exact: true }).fill(localSubject)
  await composeModal.getByRole('textbox', { name: '正文', exact: true }).fill(localBody)
  await composeModal.getByRole('button', { name: '发送', exact: true }).click()

  await expect(composeModal.locator('.compose-result')).toContainText('已发送')
  await expect(composeModal.locator('.compose-result')).toContainText(localSubject)
  await expect(composeModal.locator('.compose-result')).not.toContainText('服务器未配置外发通道')
  await composeModal.getByRole('button', { name: '关闭', exact: true }).click()
  await expect(composeModal).toBeHidden()

  // Sending switched to the Sent tab and refreshed the list in the background.
  await expect(page.getByRole('tab', { name: '已发送', exact: true })).toHaveAttribute('aria-selected', 'true')
  await expect(page.locator('.send-result-banner')).toContainText('已发送')
  await expect(page.locator('.send-result-banner')).toContainText(localSubject)

  const sentRow = page.locator('.n-data-table-tr').filter({ hasText: localSubject })
  await expect(sentRow).toBeVisible()
  await expect(sentRow).toContainText(address)
  await expect(sentRow).toContainText('已发送')
  await expect(sentRow.getByRole('button', { name: '重试', exact: true })).toHaveCount(0)

  // View detail: from / to / cc / bcc, status and body are all displayed.
  await sentRow.getByRole('button', { name: '查看详情', exact: true }).click()
  await expect(sentDetailModal).toBeVisible()
  await expect(sentDetailModal).toContainText(localSubject)
  await expect(sentDetailModal).toContainText(address)
  await expect(sentDetailModal).toContainText('发件人')
  await expect(sentDetailModal).toContainText('收件人')
  await expect(sentDetailModal).toContainText('抄送')
  await expect(sentDetailModal).toContainText('密送')
  await expect(sentDetailModal).toContainText('状态')
  await expect(sentDetailModal).toContainText('已发送')
  await expect(sentDetailModal.locator('.mail-html-body')).toContainText(localBody)
  await sentDetailModal.getByRole('button', { name: '关闭', exact: true }).click()
  await expect(sentDetailModal).toBeHidden()

  // Delete the sent record through the confirmation dialog.
  await sentRow.getByRole('button', { name: '删除', exact: true }).click()
  const confirm = page.locator('.n-dialog').filter({ hasText: '删除发件记录' })
  await expect(confirm).toBeVisible()
  await confirm.getByRole('button', { name: '确认删除' }).click()
  await expect(confirm).toBeHidden()
  await expect(sentRow).toHaveCount(0)

  // Sending to self also stores a copy in the inbox; remove it so repeated runs stay tidy.
  const cleanup = await request.get(
    `${API}/api/inbox/messages?page=1&size=10&keyword=${encodeURIComponent(localSubject)}`,
    { headers },
  )
  if (cleanup.ok()) {
    const cleanupData = (await cleanup.json()).data
    for (const item of cleanupData.items as Array<{ id: number }>) {
      await request.delete(`${API}/api/inbox/messages/${item.id}`, { headers })
    }
  }

  // Outbox-only deployments: external recipients are recorded, flagged and retryable.
  if (deliveryMode === 'outbox') {
    const externalSubject = `E2E Outbox Compose ${suffix}`
    const to1 = `e2e-to1-${suffix}@example.com`
    const to2 = `e2e-to2-${suffix}@example.org`
    const cc1 = `e2e-cc1-${suffix}@example.net`
    const cc2 = `e2e-cc2-${suffix}@example.net`
    const bcc1 = `e2e-bcc1-${suffix}@example.com`
    const bcc2 = `e2e-bcc2-${suffix}@example.com`

    await page.getByRole('button', { name: '写邮件', exact: true }).click()
    await expect(composeModal).toBeVisible()
    await composeModal.getByLabel('收件人', { exact: true }).fill(`${to1}, ${to2}`)
    await composeModal.getByRole('button', { name: '添加抄送', exact: true }).click()
    await composeModal.getByRole('button', { name: '添加密送', exact: true }).click()
    await composeModal.getByLabel('抄送', { exact: true }).fill(`${cc1}; ${cc2}`)
    await composeModal.getByLabel('密送', { exact: true }).fill(`${bcc1} ${bcc2}`)
    await composeModal.getByLabel('主题', { exact: true }).fill(externalSubject)
    await composeModal.getByRole('textbox', { name: '正文', exact: true }).fill('Outbox-only delivery check.')
    await composeModal.getByRole('button', { name: '发送', exact: true }).click()

    const outboxResult = composeModal.locator('.compose-result')
    await expect(outboxResult).toContainText('已写入发件箱/待投递')
    await expect(outboxResult).toContainText('服务器未配置外发通道')
    await expect(outboxResult).toContainText('仅本站用户可收到')
    await expect(outboxResult).toContainText(to1)
    await expect(outboxResult).toContainText(cc1)
    await expect(outboxResult).toContainText(bcc1)
    await composeModal.getByRole('button', { name: '关闭', exact: true }).click()
    await expect(composeModal).toBeHidden()

    await expect(page.locator('.send-result-banner')).toContainText('已写入发件箱/待投递')
    await expect(page.locator('.send-result-banner')).toContainText('服务器未配置外发通道')
    await expect(page.locator('.outbox-hint')).toContainText('服务器未配置外发通道')

    const outboxRow = page.locator('.n-data-table-tr').filter({ hasText: externalSubject })
    await expect(outboxRow).toBeVisible()
    await expect(outboxRow).toContainText('已写入发件箱/待投递')
    await expect(outboxRow).toContainText(to1)
    await expect(outboxRow.getByRole('button', { name: '重试', exact: true })).toBeVisible()

    // The backend stores the parsed arrays for every recipient field.
    const sentResponse = await request.get(
      `${API}/api/inbox/sent?page=1&size=20&keyword=${encodeURIComponent(externalSubject)}`,
      { headers },
    )
    expect(sentResponse.ok()).toBeTruthy()
    const sentRecord = ((await sentResponse.json()).data.items as Array<Record<string, unknown>>).find(
      (item) => item.subject === externalSubject,
    )
    expect(sentRecord).toBeTruthy()
    expect(sentRecord?.status).toBe('outbox')
    expect(sentRecord?.to_emails).toEqual([to1, to2])
    expect(sentRecord?.cc_emails).toEqual([cc1, cc2])
    expect(sentRecord?.bcc_emails).toEqual([bcc1, bcc2])

    // Detail shows all recipient fields and the outbox explanation.
    await outboxRow.getByRole('button', { name: '查看详情', exact: true }).click()
    await expect(sentDetailModal).toBeVisible()
    await expect(sentDetailModal).toContainText(externalSubject)
    await expect(sentDetailModal).toContainText(to1)
    await expect(sentDetailModal).toContainText(to2)
    await expect(sentDetailModal).toContainText(cc1)
    await expect(sentDetailModal).toContainText(bcc1)
    await expect(sentDetailModal).toContainText('已写入发件箱/待投递')
    await expect(sentDetailModal).toContainText('服务器未配置外发通道，仅本站用户可收到')
    await expect(sentDetailModal.locator('.mail-html-body')).toContainText('Outbox-only delivery check.')
    await sentDetailModal.getByRole('button', { name: '关闭', exact: true }).click()
    await expect(sentDetailModal).toBeHidden()

    // Retrying without a channel is refused by the server and the reason is shown to the user.
    await outboxRow.getByRole('button', { name: '重试', exact: true }).click()
    await expect(page.locator('.n-message').last()).toContainText('尚未配置外发通道')
    await expect(outboxRow).toContainText('已写入发件箱/待投递')

    // Delete the outbox record and confirm it disappears from the UI and the API.
    await outboxRow.getByRole('button', { name: '删除', exact: true }).click()
    const outboxConfirm = page.locator('.n-dialog').filter({ hasText: '删除发件记录' })
    await expect(outboxConfirm).toBeVisible()
    await outboxConfirm.getByRole('button', { name: '确认删除' }).click()
    await expect(outboxConfirm).toBeHidden()
    await expect(outboxRow).toHaveCount(0)
    const afterDelete = await request.get(
      `${API}/api/inbox/sent?page=1&size=20&keyword=${encodeURIComponent(externalSubject)}`,
      { headers },
    )
    expect(afterDelete.ok()).toBeTruthy()
    expect((await afterDelete.json()).data.total).toBe(0)
  }
})
