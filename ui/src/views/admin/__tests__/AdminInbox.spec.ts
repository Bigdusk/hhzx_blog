import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import type {
  InboxPage,
  SentMessageDetail,
  SentMessageSummary,
  SentPage,
  UserMailboxView,
} from '@/types'

const mocks = vi.hoisted(() => ({
  list: vi.fn(),
  get: vi.fn(),
  remove: vi.fn(),
  readAll: vi.fn(),
  adminList: vi.fn(),
  adminGet: vi.fn(),
  adminRemove: vi.fn(),
  adminReadAll: vi.fn(),
  send: vi.fn(),
  sentList: vi.fn(),
  sentGet: vi.fn(),
  sentRemove: vi.fn(),
  sentRetry: vi.fn(),
  push: vi.fn(),
  route: null as unknown as { query: Record<string, unknown> },
  auth: {
    permissions: ['*'] as string[],
    hasPermission(permission?: string) {
      if (!permission) return true
      return mocks.auth.permissions.includes('*') || mocks.auth.permissions.includes(permission)
    },
  },
  message: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
  dialogWarning: vi.fn(),
}))

vi.mock('@/api', () => ({
  inboxApi: {
    list: mocks.list,
    get: mocks.get,
    remove: mocks.remove,
    readAll: mocks.readAll,
    adminList: mocks.adminList,
    adminGet: mocks.adminGet,
    adminRemove: mocks.adminRemove,
    adminReadAll: mocks.adminReadAll,
    send: mocks.send,
    sentList: mocks.sentList,
    sentGet: mocks.sentGet,
    sentRemove: mocks.sentRemove,
    sentRetry: mocks.sentRetry,
  },
}))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => mocks.auth }))
vi.mock('@/utils/feedback', () => ({
  message: mocks.message,
  dialog: { warning: mocks.dialogWarning },
}))
vi.mock('vue-router', async () => {
  const actual = await vi.importActual<typeof import('vue-router')>('vue-router')
  const { reactive } = await import('vue')
  mocks.route = reactive({ query: {} as Record<string, unknown> })
  return { ...actual, useRoute: () => mocks.route, useRouter: () => ({ push: mocks.push }) }
})

import AdminInbox from '../AdminInbox.vue'

const ButtonStub = {
  inheritAttrs: false,
  props: ['disabled', 'loading', 'title'],
  emits: ['click'],
  template:
    '<button type="button" :disabled="disabled || loading" :title="title" @click="$emit(\'click\')"><slot /></button>',
}
const SpaceStub = { template: '<div><slot /></div>' }
const TagStub = { props: ['type'], template: '<span class="tag-stub"><slot /></span>' }
const InputStub = {
  props: ['value', 'disabled', 'type', 'placeholder', 'inputProps'],
  emits: ['update:value', 'keyup'],
  template: [
    '<textarea v-if="type === \'textarea\'" class="stub-textarea" v-bind="inputProps" :value="value" :disabled="disabled" :placeholder="placeholder"',
    '  @input="$emit(\'update:value\', $event.target.value)" @keyup="$emit(\'keyup\', $event)"></textarea>',
    '<input v-else class="stub-input" v-bind="inputProps" :value="value" :disabled="disabled" :placeholder="placeholder"',
    '  @input="$emit(\'update:value\', $event.target.value)" @keyup="$emit(\'keyup\', $event)" />',
  ].join('\n'),
}
const SelectStub = {
  props: ['value', 'options', 'disabled'],
  emits: ['update:value'],
  template:
    '<select :disabled="disabled" :value="value" @change="$emit(\'update:value\', $event.target.value)"><option v-for="option in options" :key="option.value" :value="option.value">{{ option.label }}</option></select>',
}
const CheckboxStub = {
  props: ['checked'],
  emits: ['update:checked'],
  template:
    '<label><input type="checkbox" :checked="checked" @change="$emit(\'update:checked\', $event.target.checked)" /><slot /></label>',
}
const DataTableStub = {
  props: ['data', 'loading', 'columns', 'pagination', 'scrollX'],
  emits: ['update:page'],
  template: [
    '<div class="table-stub">',
    '  <div v-for="row in data" :key="row.id" class="row-stub">',
    '    <span class="row-subject">{{ row.subject }}</span><span class="row-status">{{ row.status }}</span>',
    '  </div>',
    '  <slot v-if="!data || data.length === 0" name="empty" />',
    '</div>',
  ].join('\n'),
}
const ModalStub = {
  props: ['show', 'title'],
  emits: ['update:show'],
  template:
    '<div v-if="show" class="modal-stub"><div class="modal-title">{{ title }}</div><slot /><slot name="footer" /></div>',
}

function mountInbox() {
  return mount(AdminInbox, {
    global: {
      stubs: {
        NIcon: true,
        NButton: ButtonStub,
        NSpace: SpaceStub,
        NTag: TagStub,
        NInput: InputStub,
        NInputNumber: true,
        NSelect: SelectStub,
        NCheckbox: CheckboxStub,
        NModal: ModalStub,
        NDataTable: DataTableStub,
      },
    },
  })
}

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const mailbox: UserMailboxView = {
  id: 1,
  address: 'alice@example.test',
  local_part: 'alice',
  domain: 'example.test',
  display_name: 'Alice',
  status: 'active',
  source: 'admin',
  created_at: null,
}

function inboxPage(overrides: Partial<InboxPage> = {}): InboxPage {
  return {
    mailbox,
    items: [],
    total: 0,
    unread: 0,
    page: 1,
    size: 15,
    delivery_mode: 'direct',
    delivery_available: true,
    ...overrides,
  }
}

const sentRow: SentMessageSummary = {
  id: 11,
  mailbox_id: 1,
  from_email: 'alice@example.test',
  from_name: 'Alice',
  to_emails: ['bob@example.org'],
  cc_emails: [],
  bcc_emails: [],
  subject: 'Hello',
  preview: 'Hello body',
  status: 'outbox',
  error: null,
  attempts: 0,
  max_attempts: 5,
  created_at: '2026-01-01T00:00:00Z',
  last_attempt_at: null,
  sent_at: null,
}

const sentDetail: SentMessageDetail = {
  ...sentRow,
  message_id: '<sent-11@example.test>',
  body_text: 'Hello body',
  body_html: '<div>Hello body</div>',
}

function sentPage(overrides: Partial<SentPage> = {}): SentPage {
  return {
    items: [],
    total: 0,
    page: 1,
    size: 15,
    delivery_mode: 'outbox',
    delivery_available: false,
    ...overrides,
  }
}

function setupState(wrapper: ReturnType<typeof mountInbox>) {
  return (wrapper.vm as any).$.setupState
}

describe('AdminInbox webmail experience', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.auth.permissions = ['*']
    mocks.route.query = {}
    mocks.list.mockResolvedValue(inboxPage())
    mocks.adminList.mockResolvedValue(inboxPage())
    mocks.sentList.mockResolvedValue(sentPage())
  })

  it('shows the real address, delivery mode, tabs and compose action for the own mailbox', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)

    expect(mocks.list).toHaveBeenCalledTimes(1)
    expect(mocks.adminList).not.toHaveBeenCalled()
    const banner = wrapper.find('.inbox-banner').text()
    expect(banner).toContain('alice@example.test')
    expect(banner).toContain('投递模式')
    expect(banner).toContain('Lettre MX直投')
    const tabs = wrapper.findAll('[role="tab"]')
    expect(tabs.map((tab) => tab.text())).toEqual(['收件箱', '已发送'])
    expect(tabs[0].attributes('aria-selected')).toBe('true')
    expect(tabs[1].attributes('aria-selected')).toBe('false')
    expect(wrapper.find('.head-actions').text()).toContain('写邮件')
    expect(wrapper.find('.table-empty').text()).toContain('alice@example.test')

    mocks.list.mockResolvedValueOnce(inboxPage({ delivery_mode: 'relay', delivery_available: true }))
    await state.loadMessages()
    await flushPromises()
    expect(wrapper.find('.inbox-banner').text()).toContain('SMTP中继')

    mocks.list.mockResolvedValueOnce(inboxPage({ delivery_mode: 'outbox', delivery_available: false }))
    await state.loadMessages()
    await flushPromises()
    const outboxBanner = wrapper.find('.inbox-banner').text()
    expect(outboxBanner).toContain('仅记录')
    expect(outboxBanner).toContain('服务器未配置外发通道，仅本站用户可收到')
    wrapper.unmount()
  })

  it('keeps the admin mint scope for other mailboxes read-only without own Sent folder or compose', async () => {
    mocks.route.query = { mailbox_id: '7' }
    mocks.adminList.mockResolvedValueOnce(
      inboxPage({
        mailbox: { ...mailbox, id: 7, address: 'other@example.test' },
        delivery_mode: 'relay',
        delivery_available: true,
      }),
    )
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)

    expect(state.isAdminScope).toBe(true)
    expect(mocks.adminList).toHaveBeenCalledWith(7, expect.objectContaining({ page: 1, size: 15 }))
    expect(mocks.list).not.toHaveBeenCalled()
    expect(wrapper.findAll('[role="tab"]')).toHaveLength(0)
    expect(wrapper.find('.head-actions').text()).not.toContain('写邮件')
    expect(wrapper.text()).toContain('管理员正在查看')
    expect(wrapper.text()).toContain('other@example.test')
    expect(wrapper.find('.inbox-banner').text()).toContain('SMTP中继')
    expect(wrapper.find('.table-empty').text()).toContain('other@example.test')

    await state.switchTab('sent')
    await flushPromises()
    expect(mocks.sentList).not.toHaveBeenCalled()
    expect(state.activeTab).toBe('inbox')
    wrapper.unmount()
  })

  it('splits recipient lists into arrays, calls inboxApi.send and lands on the refreshed Sent tab', async () => {
    mocks.send.mockResolvedValueOnce({
      ...sentDetail,
      status: 'sent',
      attempts: 1,
      sent_at: '2026-01-01T00:00:05Z',
      to_emails: [
        'Bob@Example.org',
        'carol@example.net',
        'dave@example.com',
        'eve@example.org',
        'frank@example.org',
        'grace@example.org',
        'heidi@example.org',
        'ivan@example.org',
      ],
      cc_emails: ['cc1@example.org', 'cc2@example.org'],
      bcc_emails: ['bcc1@example.org', 'bcc2@example.org'],
      subject: 'Quarterly update',
    })
    mocks.sentList.mockResolvedValueOnce(
      sentPage({ items: [{ ...sentRow, status: 'sent', subject: 'Quarterly update' }], total: 1 }),
    )
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)

    const composeButton = wrapper.findAll('.head-actions button').find((button) => button.text().includes('写邮件'))
    expect(composeButton).toBeTruthy()
    await composeButton!.trigger('click')
    await nextTick()
    expect(state.showCompose).toBe(true)
    expect(wrapper.find('.modal-stub').text()).toContain('写邮件')

    await wrapper
      .find('input[aria-label="收件人"]')
      .setValue(
        ' Bob@Example.org, carol@example.net; dave@example.com  eve@example.org frank@example.org，grace@example.org；heidi@example.org、ivan@example.org ',
      )
    await wrapper.find('input[aria-label="抄送"]').setValue('cc1@example.org; cc2@example.org')
    await wrapper.find('input[aria-label="密送"]').setValue('bcc1@example.org bcc2@example.org')
    await wrapper.find('input[aria-label="主题"]').setValue('  Quarterly update  ')
    await wrapper.find('textarea[aria-label="正文"]').setValue('Hello team,\nBody text.')

    const sendButton = wrapper.findAll('.modal-stub button').find((button) => button.text() === '发送')
    expect(sendButton).toBeTruthy()
    await sendButton!.trigger('click')
    await flushPromises()

    expect(mocks.send).toHaveBeenCalledTimes(1)
    expect(mocks.send).toHaveBeenCalledWith({
      to: [
        'Bob@Example.org',
        'carol@example.net',
        'dave@example.com',
        'eve@example.org',
        'frank@example.org',
        'grace@example.org',
        'heidi@example.org',
        'ivan@example.org',
      ],
      cc: ['cc1@example.org', 'cc2@example.org'],
      bcc: ['bcc1@example.org', 'bcc2@example.org'],
      subject: 'Quarterly update',
      body_text: 'Hello team,\nBody text.',
    })
    expect(state.activeTab).toBe('sent')
    expect(mocks.sentList).toHaveBeenCalledTimes(1)
    expect(mocks.sentList).toHaveBeenCalledWith({ page: 1, size: 15, keyword: undefined, status: undefined })
    expect(state.sendResultInfo).toMatchObject({ title: '已发送', tone: 'success' })

    const result = wrapper.find('.compose-result')
    expect(result.exists()).toBe(true)
    expect(result.text()).toContain('已发送')
    expect(result.text()).toContain('Quarterly update')
    expect(result.text()).not.toContain('服务器未配置外发通道')
    expect(wrapper.find('.send-result-banner').text()).toContain('已发送：Quarterly update')
    expect(wrapper.find('[role="tab"][aria-selected="true"]').text()).toBe('已发送')
    expect(wrapper.find('.table-stub').text()).toContain('Quarterly update')

    // Closing the modal keeps the durable result banner on the Sent tab.
    const closeButton = wrapper.findAll('.modal-stub button').find((button) => button.text() === '关闭')
    await closeButton!.trigger('click')
    await flushPromises()
    expect(state.showCompose).toBe(false)
    expect(wrapper.find('.compose-result').exists()).toBe(false)
    expect(wrapper.find('.send-result-banner').exists()).toBe(true)
    expect(state.lastSendResult?.subject).toBe('Quarterly update')

    // "再写一封" resets the form and result panel for another message.
    state.continueCompose()
    await nextTick()
    expect(state.sendResult).toBeNull()
    expect(state.composeForm.to).toBe('')
    wrapper.unmount()
  })

  it('shows outbox guidance and failed/bounced error reasons in the compose result', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    state.openCompose()
    await nextTick()

    const scenarios = [
      {
        status: 'outbox',
        error: null,
        title: '已写入发件箱/待投递',
        tone: 'warning',
        includes: ['服务器未配置外发通道，仅本站用户可收到'],
      },
      {
        status: 'failed',
        error: '550 5.1.1 mailbox unavailable',
        title: '发送失败',
        tone: 'error',
        includes: ['550 5.1.1 mailbox unavailable'],
      },
      {
        status: 'bounced',
        error: '550 5.1.1 user unknown',
        title: '已退信',
        tone: 'error',
        includes: ['550 5.1.1 user unknown'],
      },
    ] as const

    for (const scenario of scenarios) {
      if (state.sendResult) {
        state.continueCompose()
        await nextTick()
      }
      Object.assign(state.composeForm, {
        to: 'recipient@example.org',
        cc: '',
        bcc: '',
        subject: `Subject ${scenario.status}`,
        body_text: 'Body',
      })
      mocks.send.mockResolvedValueOnce({
        ...sentDetail,
        id: 20,
        status: scenario.status,
        error: scenario.error,
        to_emails: ['recipient@example.org'],
      })
      mocks.sentList.mockResolvedValueOnce(
        sentPage({ items: [{ ...sentRow, id: 20, status: scenario.status, error: scenario.error }], total: 1 }),
      )
      await state.submitCompose()
      await flushPromises()

      expect(state.sendResultInfo).toMatchObject({ title: scenario.title, tone: scenario.tone })
      const resultText = wrapper.find('.compose-result').text()
      expect(resultText).toContain(scenario.title)
      for (const part of scenario.includes) expect(resultText).toContain(part)
      if (scenario.error) expect(resultText).toContain('错误原因')
      expect(state.sending).toBe(false)
    }

    expect(mocks.send).toHaveBeenCalledTimes(3)
    expect(mocks.sentList).toHaveBeenCalledTimes(3)
    wrapper.unmount()
  })

  it('validates recipients/body and keeps the draft when the API rejects the send', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    state.openCompose()
    await nextTick()

    Object.assign(state.composeForm, { to: ' ,; ', cc: '', bcc: '', subject: 'x', body_text: '' })
    await state.submitCompose()
    expect(mocks.send).not.toHaveBeenCalled()
    expect(state.composeError).toBe('请至少填写一个收件人地址')
    expect(mocks.message.warning).toHaveBeenCalledWith('请至少填写一个收件人地址')

    Object.assign(state.composeForm, { to: 'bad@example.org', body_text: '   ' })
    await state.submitCompose()
    expect(mocks.send).not.toHaveBeenCalled()
    expect(state.composeError).toBe('请填写邮件正文')

    mocks.send.mockRejectedValueOnce(new Error('收件人地址格式不正确：bad@example.org'))
    state.composeForm.body_text = 'Body'
    await state.submitCompose()
    await flushPromises()
    expect(mocks.send).toHaveBeenCalledTimes(1)
    expect(state.composeError).toBe('收件人地址格式不正确：bad@example.org')
    expect(wrapper.find('.compose-error').text()).toContain('收件人地址格式不正确')
    expect(state.showCompose).toBe(true)
    expect(state.sendResult).toBeNull()
    expect(state.lastSendResult).toBeNull()
    expect(state.activeTab).toBe('inbox')
    expect(state.sending).toBe(false)
    expect(mocks.sentList).not.toHaveBeenCalled()
    expect(wrapper.find('.compose-form').exists()).toBe(true)
    wrapper.unmount()
  })

  it('opens sent detail with sanitized HTML, retries failed/outbox records and deletes with refresh', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    const outboxRow: SentMessageSummary = {
      ...sentRow,
      id: 11,
      status: 'outbox',
      to_emails: ['bob@example.org'],
      cc_emails: ['carol@example.org'],
      bcc_emails: ['dave@example.org'],
      error: null,
    }
    const failedRow: SentMessageSummary = {
      ...sentRow,
      id: 12,
      status: 'failed',
      error: '550 mailbox unavailable',
      attempts: 2,
      subject: 'Failed subject',
    }
    const bouncedRow: SentMessageSummary = { ...sentRow, id: 13, status: 'bounced', error: '550 user unknown' }
    const sentRowDone: SentMessageSummary = { ...sentRow, id: 14, status: 'sent' }
    mocks.sentList.mockResolvedValueOnce(
      sentPage({
        items: [outboxRow, failedRow, bouncedRow, sentRowDone],
        total: 4,
        delivery_mode: 'outbox',
        delivery_available: false,
      }),
    )

    state.switchTab('sent')
    await flushPromises()
    expect(mocks.sentList).toHaveBeenCalledTimes(1)
    expect(state.viewingSent).toBe(true)
    expect(wrapper.find('.outbox-hint').text()).toContain('服务器未配置外发通道')
    expect(wrapper.find('.inbox-banner').text()).toContain('仅记录')

    const outboxDetail: SentMessageDetail = {
      ...sentDetail,
      ...outboxRow,
      body_text: 'Plain body',
      body_html:
        '<div>Hello <b>HTML</b><script>window.__mail_xss=1</script><img src=x onerror="window.__mail_xss=2"><a href="https://example.com/">link</a></div>',
    }
    mocks.sentGet.mockResolvedValueOnce(outboxDetail)
    await state.openSentDetail(outboxRow)
    await flushPromises()
    expect(mocks.sentGet).toHaveBeenCalledWith(11)
    expect(state.showSentDetail).toBe(true)
    expect(state.sentSanitizedHtml).toContain('Hello')
    expect(state.sentSanitizedHtml).not.toContain('<script')
    expect(state.sentSanitizedHtml).not.toContain('<img')
    expect(state.sentSanitizedHtml).not.toContain('onerror')

    const detailText = wrapper.find('.sent-detail').text()
    expect(detailText).toContain('Alice <alice@example.test>')
    expect(detailText).toContain('bob@example.org')
    expect(detailText).toContain('carol@example.org')
    expect(detailText).toContain('dave@example.org')
    expect(detailText).toContain('已写入发件箱/待投递')
    expect(detailText).toContain('服务器未配置外发通道，仅本站用户可收到')
    expect(detailText).toContain('<sent-11@example.test>')
    expect(wrapper.find('.sent-detail .mail-text-body').text()).toContain('Plain body')

    state.showSentHtml = true
    await nextTick()
    const html = wrapper.find('.sent-detail .mail-html-body')
    expect(html.exists()).toBe(true)
    expect(html.text()).toContain('Hello HTML')
    expect(html.find('script').exists()).toBe(false)
    expect(html.find('img').exists()).toBe(false)
    expect(html.html()).not.toContain('onerror')

    // Failed detail shows the status, error reason and attempts.
    mocks.sentGet.mockResolvedValueOnce({
      ...outboxDetail,
      ...failedRow,
      body_html: '<div>failed body</div>',
    })
    await state.openSentDetail(failedRow)
    await flushPromises()
    expect(state.showSentHtml).toBe(false)
    expect(state.sentDetail?.id).toBe(12)
    const failedText = wrapper.find('.sent-detail').text()
    expect(failedText).toContain('发送失败')
    expect(failedText).toContain('错误原因')
    expect(failedText).toContain('550 mailbox unavailable')
    expect(failedText).toContain('已尝试 2 / 5 次')

    // Retrying a failed message refreshes the detail and the list.
    mocks.sentRetry.mockResolvedValueOnce({
      ...outboxDetail,
      ...failedRow,
      status: 'sent',
      error: null,
      attempts: 3,
      sent_at: '2026-01-02T00:00:00Z',
    })
    mocks.sentList.mockResolvedValueOnce(
      sentPage({ items: [{ ...failedRow, status: 'sent', error: null }], total: 1 }),
    )
    await state.retrySent(failedRow)
    await flushPromises()
    expect(mocks.sentRetry).toHaveBeenCalledWith(12)
    expect(mocks.message.success).toHaveBeenCalledWith('邮件已发送')
    expect(state.sentDetail?.status).toBe('sent')
    expect(state.retryingId).toBeNull()
    expect(mocks.sentList).toHaveBeenCalledTimes(2)

    // Outbox retry is rejected while no channel is configured; UI state resets and nothing reloads.
    mocks.sentRetry.mockRejectedValueOnce(new Error('尚未配置外发通道（SMTP 中继或 MX 直投）'))
    await state.retrySent(outboxRow)
    await flushPromises()
    expect(mocks.sentRetry).toHaveBeenCalledWith(11)
    expect(state.retryingId).toBeNull()
    expect(mocks.sentList).toHaveBeenCalledTimes(2)

    // Sent and bounced records cannot be retried from the UI.
    await state.retrySent(sentRowDone)
    await state.retrySent(bouncedRow)
    expect(mocks.sentRetry).toHaveBeenCalledTimes(2)

    // Delete through the confirmation dialog refreshes the list and removes the record.
    mocks.dialogWarning.mockClear()
    mocks.sentRemove.mockResolvedValueOnce(true)
    mocks.sentList.mockResolvedValueOnce(sentPage({ items: [], total: 0 }))
    state.confirmDeleteSent(outboxRow)
    expect(mocks.dialogWarning).toHaveBeenCalledTimes(1)
    const options = mocks.dialogWarning.mock.calls[0][0]
    expect(options.title).toBe('删除发件记录')
    expect(options.content).toContain('bob@example.org')
    await options.onPositiveClick()
    await flushPromises()
    expect(mocks.sentRemove).toHaveBeenCalledWith(11)
    expect(mocks.message.success).toHaveBeenCalledWith('发件记录已删除')
    expect(mocks.sentList).toHaveBeenCalledTimes(3)
    wrapper.unmount()
  })

  it('ignores stale sent list/detail responses and a stale send result after a scope change', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)

    const firstList = deferred<SentPage>()
    const secondList = deferred<SentPage>()
    mocks.sentList.mockReturnValueOnce(firstList.promise).mockReturnValueOnce(secondList.promise)
    state.switchTab('sent')
    expect(state.sentLoading).toBe(true)
    const reload = state.loadSent()
    expect(mocks.sentList).toHaveBeenCalledTimes(2)

    secondList.resolve(sentPage({ items: [{ ...sentRow, id: 2, subject: 'Newest' }], total: 1 }))
    await flushPromises()
    expect(state.sentLoading).toBe(false)
    expect(state.sentData.items[0].id).toBe(2)

    firstList.resolve(sentPage({ items: [{ ...sentRow, id: 1, subject: 'Stale' }], total: 99 }))
    await reload
    await flushPromises()
    expect(state.sentData.items[0].id).toBe(2)
    expect(state.sentData.total).toBe(1)
    expect(state.sentLoading).toBe(false)

    const detailA = deferred<SentMessageDetail>()
    const detailB = deferred<SentMessageDetail>()
    mocks.sentGet.mockReturnValueOnce(detailA.promise).mockReturnValueOnce(detailB.promise)
    const openA = state.openSentDetail({ ...sentRow, id: 1 })
    const openB = state.openSentDetail({ ...sentRow, id: 2 })
    detailB.resolve({ ...sentDetail, id: 2, subject: 'Detail B' })
    await openB
    await flushPromises()
    expect(state.sentDetail?.id).toBe(2)
    expect(state.showSentDetail).toBe(true)
    detailA.resolve({ ...sentDetail, id: 1, subject: 'Detail A' })
    await openA
    await flushPromises()
    expect(state.sentDetail?.id).toBe(2)
    expect(state.sentDetail?.subject).toBe('Detail B')

    // A send that resolves after switching to an admin mailbox scope must not touch the new view.
    state.showSentDetail = false
    state.openCompose()
    await nextTick()
    Object.assign(state.composeForm, { to: 'bob@example.org', subject: 'Slow send', body_text: 'Body' })
    const slowSend = deferred<SentMessageDetail>()
    mocks.send.mockReturnValueOnce(slowSend.promise)
    const submit = state.submitCompose()
    expect(state.sending).toBe(true)

    mocks.adminList.mockResolvedValueOnce(
      inboxPage({
        mailbox: { ...mailbox, id: 9, address: 'other@example.test' },
        delivery_mode: 'relay',
        delivery_available: true,
      }),
    )
    mocks.route.query = { mailbox_id: '9' }
    await nextTick()
    await flushPromises()
    expect(state.isAdminScope).toBe(true)
    expect(state.sending).toBe(false)
    expect(state.showCompose).toBe(false)
    expect(state.activeTab).toBe('inbox')

    slowSend.resolve({ ...sentDetail, id: 99, subject: 'Slow send', status: 'sent' })
    await submit
    await flushPromises()
    expect(state.isAdminScope).toBe(true)
    expect(state.sendResult).toBeNull()
    expect(state.lastSendResult).toBeNull()
    expect(state.activeTab).toBe('inbox')
    expect(mocks.sentList).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })
})
