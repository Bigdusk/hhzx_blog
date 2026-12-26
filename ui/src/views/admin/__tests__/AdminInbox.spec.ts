import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import MailComposer from '@/components/MailComposer.vue'
import { DEFAULT_MAIL_LIMITS, FONT_FAMILY_OPTIONS, fileToBase64, readEditableText } from '@/utils/mail'
import type {
  ComposerDraft,
  DiagnosticReport,
  InboxMessageDetail,
  InboxMessageSummary,
  InboxPage,
  MailAttachment,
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
  diagnose: vi.fn(),
  downloadInboxAttachment: vi.fn(),
  downloadSentAttachment: vi.fn(),
  adminDownloadAttachment: vi.fn(),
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
    diagnose: mocks.diagnose,
    downloadInboxAttachment: mocks.downloadInboxAttachment,
    downloadSentAttachment: mocks.downloadSentAttachment,
    adminDownloadAttachment: mocks.adminDownloadAttachment,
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
  inheritAttrs: false,
  props: [
    'show',
    'title',
    'preset',
    'bordered',
    'closable',
    'maskClosable',
    'closeOnEsc',
    'style',
    'headerStyle',
    'contentStyle',
    'footerStyle',
  ],
  emits: ['update:show'],
  template:
    '<div v-if="show" class="modal-stub"><div class="modal-title">{{ title }}</div><slot /><slot name="footer" /></div>',
}

function mountInbox() {
  return mount(AdminInbox, {
    attachTo: document.body,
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
    limits: { ...DEFAULT_MAIL_LIMITS },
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
  attachments: [],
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

const inboxAttachment: MailAttachment = {
  id: 5,
  filename: '报价单 2026.pdf',
  content_type: 'application/pdf',
  size_bytes: 2048,
}

function inboxDetail(overrides: Partial<InboxMessageDetail> = {}): InboxMessageDetail {
  return {
    id: 21,
    mailbox_id: 1,
    sender: 'sender@example.org',
    from_name: '外部发件人',
    from_email: 'sender@example.org',
    subject: '富文本外部来信',
    preview: '这是一封带排版与附件的来信',
    size_bytes: 4096,
    received_at: '2026-01-01T08:00:00Z',
    read_at: null,
    is_read: false,
    to_email: 'alice@example.test',
    body_text: '纯文本回退正文',
    body_html: [
      '<h2 style="color: rgb(90, 70, 148); text-align: center;">排版标题</h2>',
      '<p style="font-weight: 700;">加粗段落 <span style="color: rgb(184, 77, 61); background-color: rgb(255, 241, 202);">彩色高亮</span></p>',
      '<script>window.__mail_xss = 1</script>',
      '<img src="https://tracker.example/pixel.png" onerror="window.__mail_xss = 2">',
    ].join(''),
    attachments: [inboxAttachment],
    ...overrides,
  }
}

const inboxRow: InboxMessageSummary = {
  id: 21,
  mailbox_id: 1,
  sender: 'sender@example.org',
  from_name: '外部发件人',
  from_email: 'sender@example.org',
  subject: '富文本外部来信',
  preview: '这是一封带排版与附件的来信',
  size_bytes: 4096,
  received_at: '2026-01-01T08:00:00Z',
  read_at: null,
  is_read: false,
}

function diagnosticReport(overrides: Partial<DiagnosticReport> = {}): DiagnosticReport {
  return {
    status: 'ok',
    summary: '收发信链路全部通过真实探测',
    checked_at: '2026-12-26T10:00:00Z',
    duration_ms: 2345,
    mailbox,
    delivery_mode: 'direct',
    checks: [
      { id: 'mailbox', label: '本机 ESMTP', status: 'pass', summary: '25 端口应答正常', detail: '220 mail.example.test ESMTP' },
      { id: 'inbound', label: '入站收信', status: 'pass', summary: '动态查询邮箱目录正常', detail: '收件人校验通过' },
    ],
    test_message_id: 42,
    test_subject: '[收发信自检] 2026-12-26 18:00',
    ...overrides,
  }
}

function setupState(wrapper: ReturnType<typeof mountInbox>) {
  return (wrapper.vm as any).$.setupState
}

type ComposerExposed = {
  addFiles: (files: File[]) => Promise<void>
  readDraft: () => ComposerDraft
  reset: () => void
  focusStart: () => Promise<void>
}

function composer(wrapper: ReturnType<typeof mountInbox>): ComposerExposed {
  const component = wrapper.findComponent(MailComposer)
  const internal = component.vm as unknown as { $?: { exposed?: ComposerExposed } }
  return internal.$?.exposed || (component.vm as unknown as ComposerExposed)
}

function editorElement(wrapper: ReturnType<typeof mountInbox>): HTMLElement {
  return wrapper.find('#compose-editor').element as HTMLElement
}

async function setEditorHtml(wrapper: ReturnType<typeof mountInbox>, html: string) {
  const editor = editorElement(wrapper)
  editor.innerHTML = html
  await wrapper.find('#compose-editor').trigger('input')
  await nextTick()
}

async function openComposer(wrapper: ReturnType<typeof mountInbox>) {
  const composeButton = wrapper.findAll('.head-actions button').find((button) => button.text().includes('写邮件'))
  expect(composeButton).toBeTruthy()
  await composeButton!.trigger('click')
  await nextTick()
  await flushPromises()
}

async function clickModalButton(wrapper: ReturnType<typeof mountInbox>, text: string) {
  const button = wrapper.findAll('.mail-composer button').find((candidate) => candidate.text().trim() === text)
  expect(button, `找不到按钮：${text}`).toBeTruthy()
  await button!.trigger('click')
  await nextTick()
}

async function fillCompose(
  wrapper: ReturnType<typeof mountInbox>,
  options: { to?: string; cc?: string; bcc?: string; subject?: string; html?: string },
) {
  if (options.to !== undefined) await wrapper.find('input[aria-label="收件人"]').setValue(options.to)
  if (options.cc !== undefined) {
    if (!wrapper.find('#compose-cc-row').isVisible()) await wrapper.find('button[aria-label="添加抄送"]').trigger('click')
    await wrapper.find('input[aria-label="抄送"]').setValue(options.cc)
  }
  if (options.bcc !== undefined) {
    if (!wrapper.find('#compose-bcc-row').isVisible()) await wrapper.find('button[aria-label="添加密送"]').trigger('click')
    await wrapper.find('input[aria-label="密送"]').setValue(options.bcc)
  }
  if (options.subject !== undefined) await wrapper.find('input[aria-label="主题"]').setValue(options.subject)
  if (options.html !== undefined) await setEditorHtml(wrapper, options.html)
}

function selectTextInEditor(wrapper: ReturnType<typeof mountInbox>, text: string, collapseToEnd = false) {
  const editor = editorElement(wrapper)
  const walker = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT)
  let node = walker.nextNode() as Text | null
  while (node) {
    const index = (node.textContent || '').indexOf(text)
    if (index >= 0) {
      const range = document.createRange()
      if (collapseToEnd) {
        range.setStart(node, index + text.length)
        range.collapse(true)
      } else {
        range.setStart(node, index)
        range.setEnd(node, index + text.length)
      }
      const selection = window.getSelection()
      expect(selection).toBeTruthy()
      selection!.removeAllRanges()
      selection!.addRange(range)
      return { node, index, range }
    }
    node = walker.nextNode() as Text | null
  }
  throw new Error(`编辑器里找不到文字：${text}`)
}

/** 把折叠光标放到某段文字末尾，并触发选区/工具栏状态同步。 */
async function placeCaretAtTextEnd(wrapper: ReturnType<typeof mountInbox>, node: Text) {
  const range = document.createRange()
  range.setStart(node, (node.textContent || '').length)
  range.collapse(true)
  const selection = window.getSelection()
  expect(selection).toBeTruthy()
  selection!.removeAllRanges()
  selection!.addRange(range)
  await wrapper.find('#compose-editor').trigger('mouseup')
  await nextTick()
}

/**
 * 模拟浏览器在折叠光标处输入：在选区端点插入文字并触发 input。
 * 折叠格式哨兵是纯 DOM 机制，因此 jsdom 也能验证后续文字是否落在正确的格式节点内外。
 */
async function typeAtActiveCaret(wrapper: ReturnType<typeof mountInbox>, text: string) {
  const selection = window.getSelection()
  expect(selection?.rangeCount).toBe(1)
  const range = selection!.getRangeAt(0)
  const anchor = range.startContainer
  if (anchor.nodeType === Node.TEXT_NODE) {
    const node = anchor as Text
    const offset = range.startOffset
    node.insertData(offset, text)
    selection!.collapse(node, offset + text.length)
  } else {
    const node = document.createTextNode(text)
    anchor.insertBefore(node, anchor.childNodes[range.startOffset] || null)
    selection!.collapse(node, text.length)
  }
  await wrapper.find('#compose-editor').trigger('input')
  await nextTick()
}

function stubDownloadEnvironment() {
  const originalCreate = Object.getOwnPropertyDescriptor(URL, 'createObjectURL')
  const originalRevoke = Object.getOwnPropertyDescriptor(URL, 'revokeObjectURL')
  const downloads: Array<{ href: string; download: string }> = []
  const createObjectURL = vi.fn(() => 'blob:mock-download-url')
  const revokeObjectURL = vi.fn()
  Object.defineProperty(URL, 'createObjectURL', { value: createObjectURL, configurable: true, writable: true })
  Object.defineProperty(URL, 'revokeObjectURL', { value: revokeObjectURL, configurable: true, writable: true })
  const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    downloads.push({ href: this.href, download: this.download })
  })
  return {
    downloads,
    createObjectURL,
    revokeObjectURL,
    restore() {
      clickSpy.mockRestore()
      if (originalCreate) Object.defineProperty(URL, 'createObjectURL', originalCreate)
      else delete (URL as unknown as Record<string, unknown>).createObjectURL
      if (originalRevoke) Object.defineProperty(URL, 'revokeObjectURL', originalRevoke)
      else delete (URL as unknown as Record<string, unknown>).revokeObjectURL
    },
  }
}

function clearBrowserSelection() {
  window.getSelection()?.removeAllRanges()
}

describe('AdminInbox webmail experience', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    clearBrowserSelection()
    mocks.auth.permissions = ['*']
    mocks.route.query = {}
    mocks.list.mockResolvedValue(inboxPage())
    mocks.adminList.mockResolvedValue(inboxPage())
    mocks.sentList.mockResolvedValue(sentPage())
    mocks.sentGet.mockReset()
    mocks.get.mockReset()
    mocks.diagnose.mockReset()
    mocks.downloadInboxAttachment.mockReset()
    mocks.downloadSentAttachment.mockReset()
    mocks.adminDownloadAttachment.mockReset()
  })

  afterEach(() => {
    clearBrowserSelection()
    document.querySelectorAll('body > a[download]').forEach((node) => node.remove())
    document.body.innerHTML = ''
  })

  it('shows the real address, delivery mode, tabs, compose and diagnose actions for the own mailbox', async () => {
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
    expect(wrapper.find('.head-actions').text()).toContain('检测收发信')
    expect(wrapper.find('.diagnose-button').exists()).toBe(true)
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

  it('keeps the admin mint scope for other mailboxes read-only without own Sent folder, compose or diagnostics', async () => {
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
    expect(wrapper.find('.head-actions').text()).not.toContain('检测收发信')
    expect(wrapper.find('.diagnose-button').exists()).toBe(false)
    expect(wrapper.text()).toContain('管理员正在查看')
    expect(wrapper.text()).toContain('other@example.test')
    expect(wrapper.find('.inbox-banner').text()).toContain('SMTP中继')
    expect(wrapper.find('.table-empty').text()).toContain('other@example.test')

    await state.switchTab('sent')
    await flushPromises()
    expect(mocks.sentList).not.toHaveBeenCalled()
    expect(state.activeTab).toBe('inbox')
    expect(mocks.diagnose).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('opens a rich-text Thunderbird-style composer, preserves Cc/Bcc toggles and sends innerHTML plus innerText', async () => {
    mocks.send.mockResolvedValueOnce({
      ...sentDetail,
      status: 'sent',
      attempts: 1,
      sent_at: '2026-01-01T00:00:05Z',
      to_emails: ['Bob@Example.org', 'carol@example.net', 'dave@example.com', 'eve@example.org'],
      cc_emails: ['cc1@example.org', 'cc2@example.org'],
      bcc_emails: ['bcc1@example.org', 'bcc2@example.org'],
      subject: 'Quarterly update',
      attachments: [],
    })
    mocks.sentList.mockResolvedValueOnce(
      sentPage({ items: [{ ...sentRow, status: 'sent', subject: 'Quarterly update' }], total: 1 }),
    )
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    await openComposer(wrapper)

    expect(state.showCompose).toBe(true)
    expect(wrapper.find('.mail-composer .compose-title').text()).toBe('新邮件')
    const senderRow = wrapper.find('.compose-sender-row').text()
    expect(senderRow).toContain('发件人：')
    expect(senderRow).toContain('alice@example.test')
    expect(wrapper.find('.compose-footer').text()).toContain('附件 0 个 · 合计 0 B / 8 MB')

    // 富文本工具栏：标题、下拉、颜色、链接、分隔线、Emoji、附件都要真实存在。
    for (const label of [
      '撤销',
      '重做',
      '加粗',
      '斜体',
      '下划线',
      '删除线',
      '无序列表',
      '有序列表',
      '减少缩进',
      '增加缩进',
      '左对齐',
      '居中对齐',
      '右对齐',
      '两端对齐',
      '插入或编辑链接',
      '移除链接',
      '插入水平分隔线',
      '清除格式',
      '插入表情',
      '添加附件',
    ]) {
      const tool = wrapper.find(`.editor-toolbar button[aria-label="${label}"]`)
      expect(tool.exists(), `缺少工具按钮：${label}`).toBe(true)
      expect(tool.attributes('type')).toBe('button')
      expect(tool.attributes('title')).toBeTruthy()
    }
    expect(wrapper.find('.editor-toolbar button[aria-label="移除链接"]').attributes('disabled')).toBeDefined()
    const blockSelect = wrapper.find('select[aria-label="段落样式"]')
    expect(blockSelect.findAll('option').map((option) => option.text())).toEqual([
      '正文',
      '标题 1',
      '标题 2',
      '标题 3',
      '引用',
      '代码块',
    ])
    expect(wrapper.find('select[aria-label="字体"]').findAll('option').map((option) => option.text())).toEqual(
      expect.arrayContaining(['默认', '微软雅黑', '宋体', '黑体', 'Arial', 'Times New Roman', '等宽']),
    )
    expect(wrapper.find('select[aria-label="字号"]').findAll('option').map((option) => option.text())).toEqual(
      expect.arrayContaining(['默认', '12 px', '14 px', '16 px', '18 px', '24 px', '32 px']),
    )
    expect(wrapper.find('input[type="color"][aria-label="文字颜色"]').exists()).toBe(true)
    expect(wrapper.find('input[type="color"][aria-label="背景高亮"]').exists()).toBe(true)
    const fileInput = wrapper.find('.compose-file-input')
    expect(fileInput.exists()).toBe(true)
    expect(fileInput.attributes('type')).toBe('file')
    expect(fileInput.attributes('multiple')).toBeDefined()
    const editor = wrapper.find('#compose-editor')
    expect(editor.attributes('contenteditable')).toBe('true')
    expect(editor.attributes('role')).toBe('textbox')
    expect(editor.attributes('aria-label')).toBe('正文')
    expect(editorElement(wrapper).innerHTML).toBe('')

    // 抄送/密送默认折叠，隐藏后再显示仍保留已填写内容。
    expect(wrapper.find('#compose-cc-row').isVisible()).toBe(false)
    expect(wrapper.find('#compose-bcc-row').isVisible()).toBe(false)
    await wrapper.find('input[aria-label="收件人"]').setValue(' Bob@Example.org, carol@example.net; dave@example.com  eve@example.org ')
    await wrapper.find('button[aria-label="添加抄送"]').trigger('click')
    expect(wrapper.find('#compose-cc-row').isVisible()).toBe(true)
    await wrapper.find('input[aria-label="抄送"]').setValue('cc1@example.org; cc2@example.org')
    await wrapper.find('button[aria-label="隐藏抄送"]').trigger('click')
    expect(wrapper.find('#compose-cc-row').isVisible()).toBe(false)
    expect((wrapper.find('input[aria-label="抄送"]').element as HTMLInputElement).value).toBe('cc1@example.org; cc2@example.org')
    await wrapper.find('button[aria-label="添加抄送"]').trigger('click')
    expect((wrapper.find('input[aria-label="抄送"]').element as HTMLInputElement).value).toBe('cc1@example.org; cc2@example.org')
    await wrapper.find('button[aria-label="添加密送"]').trigger('click')
    await wrapper.find('input[aria-label="密送"]').setValue('bcc1@example.org bcc2@example.org')
    await wrapper.find('button[aria-label="隐藏密送"]').trigger('click')
    expect(wrapper.find('#compose-bcc-row').isVisible()).toBe(false)
    expect((wrapper.find('input[aria-label="密送"]').element as HTMLInputElement).value).toBe('bcc1@example.org bcc2@example.org')
    await wrapper.find('input[aria-label="主题"]').setValue('  Quarterly update  ')

    const richHtml = [
      '<h1 style="color: rgb(90, 70, 148); text-align: center;">季度更新</h1>',
      '<p>Hello <b>team</b>，<span style="font-size: 18px; background-color: rgb(255, 241, 202);">请查收</span>。</p>',
      '<blockquote>引用内容</blockquote>',
      '<pre><code>const a = 1 &lt; 2</code></pre>',
      '<ol><li>第一项</li><li>第二项</li></ol>',
      '<hr>',
      '<p style="text-align: right;"><a href="https://example.com/report">季度报告</a></p>',
    ].join('')
    await setEditorHtml(wrapper, richHtml)
    const expectedHtml = editorElement(wrapper).innerHTML
    const expectedText = readEditableText(editorElement(wrapper))
    expect(expectedHtml).toBe(richHtml)
    expect(expectedText).toContain('季度更新')
    expect(expectedText).toContain('Hello team')
    expect(expectedText).toContain('引用内容')

    // 页面可见的发送按钮（带发送图标插槽）也要有中文可访问名称/标题。
    const sendButton = wrapper.findAll('.mail-composer button').find((button) => button.text().trim() === '发送')
    expect(sendButton).toBeTruthy()
    await sendButton!.trigger('click')
    await flushPromises()

    expect(mocks.send).toHaveBeenCalledTimes(1)
    expect(mocks.send).toHaveBeenCalledWith({
      to: ['Bob@Example.org', 'carol@example.net', 'dave@example.com', 'eve@example.org'],
      cc: ['cc1@example.org', 'cc2@example.org'],
      bcc: ['bcc1@example.org', 'bcc2@example.org'],
      subject: 'Quarterly update',
      body_text: expectedText,
      body_html: expectedHtml,
      attachments: [],
    })
    expect(state.activeTab).toBe('sent')
    expect(mocks.sentList).toHaveBeenCalledTimes(1)
    expect(mocks.sentList).toHaveBeenCalledWith({ page: 1, size: 15, keyword: undefined, status: undefined })
    expect(state.sendResultInfo).toMatchObject({ title: '已发送', tone: 'success' })

    const result = wrapper.find('.compose-result')
    expect(result.exists()).toBe(true)
    expect(result.text()).toContain('已发送')
    expect(result.text()).toContain('Quarterly update')
    expect(result.text()).toContain('附件 0 个')
    expect(result.text()).toContain('cc1@example.org')
    expect(result.text()).toContain('bcc1@example.org')
    expect(result.text()).not.toContain('服务器未配置外发通道')
    expect(wrapper.find('.send-result-banner').text()).toContain('已发送：Quarterly update')
    expect(wrapper.find('[role="tab"][aria-selected="true"]').text()).toBe('已发送')
    expect(wrapper.find('.table-stub').text()).toContain('Quarterly update')

    // 「再写一封」清空所有字段、编辑器和抄送/密送展开状态。
    await clickModalButton(wrapper, '再写一封')
    expect(state.sendResult).toBeNull()
    expect(wrapper.find('.compose-form').exists()).toBe(true)
    expect((wrapper.find('input[aria-label="收件人"]').element as HTMLInputElement).value).toBe('')
    expect((wrapper.find('input[aria-label="主题"]').element as HTMLInputElement).value).toBe('')
    expect(editorElement(wrapper).innerHTML).toBe('')
    expect(wrapper.find('#compose-cc-row').isVisible()).toBe(false)
    expect(wrapper.find('#compose-bcc-row').isVisible()).toBe(false)
    expect(wrapper.find('.compose-footer').text()).toContain('附件 0 个 · 合计 0 B / 8 MB')

    // 取消关闭写信窗口，已发送列表上的持久回执仍然保留。
    await clickModalButton(wrapper, '取消')
    await flushPromises()
    expect(state.showCompose).toBe(false)
    expect(wrapper.find('.compose-result').exists()).toBe(false)
    expect(wrapper.find('.send-result-banner').exists()).toBe(true)
    expect(state.lastSendResult?.subject).toBe('Quarterly update')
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
        await state.continueCompose()
        await nextTick()
      }
      await fillCompose(wrapper, {
        to: 'recipient@example.org',
        cc: '',
        bcc: '',
        subject: `Subject ${scenario.status}`,
        html: `<p>Body ${scenario.status}</p>`,
      })
      mocks.send.mockResolvedValueOnce({
        ...sentDetail,
        id: 20,
        status: scenario.status,
        error: scenario.error,
        subject: `Subject ${scenario.status}`,
        to_emails: ['recipient@example.org'],
        attachments: [],
      })
      mocks.sentList.mockResolvedValueOnce(
        sentPage({ items: [{ ...sentRow, id: 20, status: scenario.status, error: scenario.error }], total: 1 }),
      )
      await state.submitCompose()
      await flushPromises()
      await nextTick()

      expect(state.sendResultInfo).toMatchObject({ title: scenario.title, tone: scenario.tone })
      const resultText = wrapper.find('.compose-result').text()
      expect(resultText).toContain(scenario.title)
      expect(resultText).toContain('附件 0 个')
      for (const part of scenario.includes) expect(resultText).toContain(part)
      if (scenario.error) expect(resultText).toContain('错误原因')
      expect(state.sending).toBe(false)
    }

    expect(mocks.send).toHaveBeenCalledTimes(3)
    expect(mocks.send).toHaveBeenCalledWith(
      expect.objectContaining({ body_html: '<p>Body outbox</p>', body_text: 'Body outbox', attachments: [] }),
    )
    expect(mocks.sentList).toHaveBeenCalledTimes(3)

    await clickModalButton(wrapper, '关闭')
    await flushPromises()
    expect(state.showCompose).toBe(false)
    expect(state.sendResult).toBeNull()
    expect(wrapper.find('.send-result-banner').text()).toContain('已退信：Subject bounced')
    wrapper.unmount()
  })

  it('validates recipients and truly empty rich content, and keeps the draft when the API rejects the send', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    await openComposer(wrapper)

    await fillCompose(wrapper, { to: ' ,; ', cc: '', bcc: '', subject: 'x', html: '' })
    await state.submitCompose()
    expect(mocks.send).not.toHaveBeenCalled()
    expect(state.composeError).toBe('请至少填写一个收件人地址')
    expect(mocks.message.warning).toHaveBeenCalledWith('请至少填写一个收件人地址')
    expect(wrapper.find('.compose-error').text()).toContain('请至少填写一个收件人地址')

    await fillCompose(wrapper, { to: 'bad@example.org', html: '<p>   &nbsp;  </p>' })
    await state.submitCompose()
    expect(mocks.send).not.toHaveBeenCalled()
    expect(state.composeError).toBe('请填写邮件正文或添加附件')
    expect(mocks.message.warning).toHaveBeenCalledWith('请填写邮件正文或添加附件')

    await setEditorHtml(wrapper, '<p>Body</p>')
    mocks.send.mockRejectedValueOnce(new Error('收件人地址格式不正确：bad@example.org'))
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
    // 发送失败时草稿完整保留，便于用户修改后重试。
    expect((wrapper.find('input[aria-label="收件人"]').element as HTMLInputElement).value).toBe('bad@example.org')
    expect(editorElement(wrapper).innerHTML).toBe('<p>Body</p>')
    wrapper.unmount()
  })

  it('drives toolbar active states, block/font/size/color commands through execCommand', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    await openComposer(wrapper)
    await setEditorHtml(wrapper, '<h2>标题文本</h2><p>正文文本</p>')
    const originalExec = Object.getOwnPropertyDescriptor(document, 'execCommand')
    const originalState = Object.getOwnPropertyDescriptor(document, 'queryCommandState')
    const originalValue = Object.getOwnPropertyDescriptor(document, 'queryCommandValue')
    const execMock = vi.fn(() => true)
    const stateMock = vi.fn((command: string) => command === 'bold' || command === 'insertOrderedList')
    const valueMock = vi.fn((command: string) => (command === 'formatBlock' ? 'h2' : ''))
    Object.defineProperty(document, 'execCommand', { value: execMock, configurable: true, writable: true })
    Object.defineProperty(document, 'queryCommandState', { value: stateMock, configurable: true, writable: true })
    Object.defineProperty(document, 'queryCommandValue', { value: valueMock, configurable: true, writable: true })
    try {
      selectTextInEditor(wrapper, '正文文本')
      await wrapper.find('#compose-editor').trigger('mouseup')
      await nextTick()

      const bold = wrapper.find('.editor-toolbar button[aria-label="加粗"]')
      const italic = wrapper.find('.editor-toolbar button[aria-label="斜体"]')
      const ordered = wrapper.find('.editor-toolbar button[aria-label="有序列表"]')
      expect(bold.classes()).toContain('active')
      expect(bold.attributes('aria-pressed')).toBe('true')
      expect(italic.classes()).not.toContain('active')
      expect(italic.attributes('aria-pressed')).toBe('false')
      expect(ordered.classes()).toContain('active')
      expect((wrapper.find('select[aria-label="段落样式"]').element as HTMLSelectElement).value).toBe('h2')

      await bold.trigger('click')
      expect(execMock).toHaveBeenCalledWith('bold', false)
      await italic.trigger('click')
      expect(execMock).toHaveBeenCalledWith('italic', false)
      await ordered.trigger('click')
      expect(execMock).toHaveBeenCalledWith('insertOrderedList', false)
      await wrapper.find('.editor-toolbar button[aria-label="居中对齐"]').trigger('click')
      expect(execMock).toHaveBeenCalledWith('justifyCenter', false)

      const blockSelect = wrapper.find('select[aria-label="段落样式"]')
      await blockSelect.setValue('h3')
      expect(execMock).toHaveBeenCalledWith('formatBlock', false, '<h3>')
      const familySelect = wrapper.find('select[aria-label="字体"]')
      const familyValue = familySelect.findAll('option')[1].element.value
      await familySelect.setValue(familyValue)
      expect(execMock).toHaveBeenCalledWith('fontName', false, familyValue)
      const sizeSelect = wrapper.find('select[aria-label="字号"]')
      await sizeSelect.setValue('24')
      expect(execMock).toHaveBeenCalledWith('fontSize', false, '5')

      const colorInput = wrapper.find('input[type="color"][aria-label="文字颜色"]')
      await colorInput.setValue('#b84d3d')
      expect(execMock).toHaveBeenCalledWith('foreColor', false, '#b84d3d')
      const highlightInput = wrapper.find('input[type="color"][aria-label="背景高亮"]')
      await highlightInput.setValue('#fff1ca')
      expect(execMock).toHaveBeenCalledWith('hiliteColor', false, '#fff1ca')
      await wrapper.find('.editor-toolbar button[aria-label="插入水平分隔线"]').trigger('click')
      expect(execMock).toHaveBeenCalledWith('insertHorizontalRule', false)
      await wrapper.find('.editor-toolbar button[aria-label="撤销"]').trigger('click')
      expect(execMock).toHaveBeenCalledWith('undo', false)
    } finally {
      if (originalExec) Object.defineProperty(document, 'execCommand', originalExec)
      else delete (document as unknown as Record<string, unknown>).execCommand
      if (originalState) Object.defineProperty(document, 'queryCommandState', originalState)
      else delete (document as unknown as Record<string, unknown>).queryCommandState
      if (originalValue) Object.defineProperty(document, 'queryCommandValue', originalValue)
      else delete (document as unknown as Record<string, unknown>).queryCommandValue
    }
    wrapper.unmount()
  })

  it('keeps collapsed-caret B/I/U/S and size/family styles effective for subsequent typing without touching existing text', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    await openComposer(wrapper)
    const editor = editorElement(wrapper)
    const editorWrapper = wrapper.find('#compose-editor')

    // 光标在新段落开头点击加粗：先有哨兵，输入后变成真正的 <b>。
    await setEditorHtml(wrapper, '<div>P1 normal</div><div><br></div>')
    let second = editor.querySelectorAll('div')[1] as HTMLElement
    let range = document.createRange()
    range.setStart(second, 0)
    range.collapse(true)
    window.getSelection()!.removeAllRanges()
    window.getSelection()!.addRange(range)
    await editorWrapper.trigger('mouseup')
    await nextTick()

    const bold = wrapper.find('.editor-toolbar button[aria-label="加粗"]')
    await bold.trigger('click')
    await nextTick()
    expect(bold.attributes('aria-pressed')).toBe('true')
    const pendingBold = second.querySelector('b span[data-mail-sentinel="1"]') as HTMLElement
    expect(pendingBold).toBeTruthy()
    expect(pendingBold.textContent).toBe('\u200b')
    // 光标位于零宽占位符之后，Chromium/Edge 的 IME/insertText 才会把文字写进哨兵 span。
    expect(window.getSelection()!.anchorNode?.parentElement).toBe(pendingBold)
    expect(window.getSelection()!.anchorOffset).toBe(1)
    await typeAtActiveCaret(wrapper, 'P2 bold')
    expect(second.innerHTML).toBe('<b>P2 bold</b>')
    expect(second.querySelector('[data-mail-sentinel]')).toBeNull()
    expect(bold.attributes('aria-pressed')).toBe('true')

    // 在粗体末尾关闭：光标显式移出 b，后续输入是普通文本，原粗体不变。
    await bold.trigger('click')
    await nextTick()
    expect(bold.attributes('aria-pressed')).toBe('false')
    const pendingAfterBoldOff = second.querySelector('span[data-mail-sentinel="1"]') as HTMLElement
    expect(pendingAfterBoldOff).toBeTruthy()
    expect(pendingAfterBoldOff.previousElementSibling).toBe(second.querySelector('b'))
    expect(pendingAfterBoldOff.closest('b')).toBeNull()
    await typeAtActiveCaret(wrapper, ' still same line?')
    expect(second.innerHTML).toBe('<b>P2 bold</b> still same line?')
    expect(second.querySelector('b')?.textContent).toBe('P2 bold')
    expect(second.querySelector('[data-mail-sentinel]')).toBeNull()
    expect(bold.attributes('aria-pressed')).toBe('false')

    // 斜体、下划线、删除线同样：关闭后新输入不再包进旧格式，旧文字格式保留。
    const italic = wrapper.find('.editor-toolbar button[aria-label="斜体"]')
    await italic.trigger('click')
    await typeAtActiveCaret(wrapper, 'it')
    expect(second.querySelector('i')?.textContent).toBe('it')
    expect(italic.attributes('aria-pressed')).toBe('true')
    await italic.trigger('click')
    await typeAtActiveCaret(wrapper, ' plain')
    expect(second.innerHTML).toBe('<b>P2 bold</b> still same line?<i>it</i> plain')
    expect(second.querySelector('i')?.textContent).toBe('it')
    expect(italic.attributes('aria-pressed')).toBe('false')

    for (const [label, typed, tag] of [
      ['下划线', 'under', 'u'],
      ['删除线', 'strike', 'strike'],
    ] as const) {
      const tool = wrapper.find(`.editor-toolbar button[aria-label="${label}"]`)
      await tool.trigger('click')
      await typeAtActiveCaret(wrapper, typed)
      expect(second.querySelector(tag)?.textContent).toBe(typed)
      expect(tool.attributes('aria-pressed')).toBe('true')
      await tool.trigger('click')
      await typeAtActiveCaret(wrapper, ` ${typed} tail`)
      expect(second.querySelector(tag)?.textContent).toBe(typed)
      expect(tool.attributes('aria-pressed')).toBe('false')
      expect(second.textContent).toContain(`${typed} tail`)
    }
    expect(second.querySelector('[data-mail-sentinel]')).toBeNull()

    // 字号：折叠光标先选 24px 再输入，应直接得到 span font-size:24px（不是遗留 <font size="7">）。
    await setEditorHtml(wrapper, '<div>P1 normal</div><div><br></div>')
    second = editor.querySelectorAll('div')[1] as HTMLElement
    range = document.createRange()
    range.setStart(second, 0)
    range.collapse(true)
    window.getSelection()!.removeAllRanges()
    window.getSelection()!.addRange(range)
    await editorWrapper.trigger('mouseup')
    await nextTick()
    const sizeSelect = wrapper.find('select[aria-label="字号"]')
    await sizeSelect.setValue('24')
    await nextTick()
    expect((sizeSelect.element as HTMLSelectElement).value).toBe('24')
    const pendingSize = second.querySelector('span[data-mail-sentinel="1"]') as HTMLElement
    expect(pendingSize).toBeTruthy()
    expect(pendingSize.style.fontSize).toBe('24px')
    await typeAtActiveCaret(wrapper, 'P6 24px')
    const oldSizeSpan = second.querySelector('span') as HTMLElement
    expect(oldSizeSpan.textContent).toBe('P6 24px')
    expect(oldSizeSpan.style.fontSize).toBe('24px')
    expect(second.querySelector('font')).toBeNull()
    expect(second.querySelector('[data-mail-sentinel]')).toBeNull()
    expect((sizeSelect.element as HTMLSelectElement).value).toBe('24')

    // 选回“默认”：旧 24px 文字原样保留，后续输入回到 16px/默认字号。
    await sizeSelect.setValue('default')
    await nextTick()
    expect((sizeSelect.element as HTMLSelectElement).value).toBe('default')
    expect(oldSizeSpan.textContent).toBe('P6 24px')
    expect(oldSizeSpan.style.fontSize).toBe('24px')
    const pendingDefault = second.querySelector('span[data-mail-sentinel="1"]') as HTMLElement
    expect(pendingDefault).toBeTruthy()
    expect(pendingDefault.hasAttribute('style')).toBe(false)
    expect(pendingDefault.previousElementSibling).toBe(oldSizeSpan)
    await typeAtActiveCaret(wrapper, ' back default')
    expect(second.textContent).toBe('P6 24px back default')
    expect(oldSizeSpan.textContent).toBe('P6 24px')
    expect(oldSizeSpan.style.fontSize).toBe('24px')
    expect((sizeSelect.element as HTMLSelectElement).value).toBe('default')

    // 字体族：先选宋体再输入，新文字包进 span；选回默认后旧宋体不改，新文字落在 span 外。
    const songti = FONT_FAMILY_OPTIONS.find((option) => option.label === '宋体')!
    const familySelect = wrapper.find('select[aria-label="字体"]')
    await familySelect.setValue(songti.value)
    await nextTick()
    expect((familySelect.element as HTMLSelectElement).value).toBe(songti.value)
    const pendingFamily = second.querySelector('span[data-mail-sentinel="1"]') as HTMLElement
    expect(pendingFamily).toBeTruthy()
    expect(pendingFamily.style.fontFamily.toLowerCase()).toContain('simsun')
    await typeAtActiveCaret(wrapper, ' 宋体')
    const songtiSpan = Array.from(second.querySelectorAll('span')).find((span) =>
      span.style.fontFamily.toLowerCase().includes('simsun'),
    )
    expect(songtiSpan?.textContent).toBe(' 宋体')
    expect((familySelect.element as HTMLSelectElement).value).toBe(songti.value)
    await familySelect.setValue('')
    await nextTick()
    expect((familySelect.element as HTMLSelectElement).value).toBe('')
    await typeAtActiveCaret(wrapper, ' 默认')
    expect((familySelect.element as HTMLSelectElement).value).toBe('')
    expect(songtiSpan?.textContent).toBe(' 宋体')
    expect(oldSizeSpan.style.fontSize).toBe('24px')
    expect(second.textContent).toBe('P6 24px back default 宋体 默认')
    expect(second.querySelector('[data-mail-sentinel]')).toBeNull()

    // 选了格式但还没输入就提交：读草稿时清理空哨兵，不把零宽字符/标记写入 body_html/body_text。
    await placeCaretAtTextEnd(wrapper, second.lastChild as Text)
    await sizeSelect.setValue('18')
    await nextTick()
    const draft = composer(wrapper).readDraft()
    expect(draft.bodyHtml).not.toContain('data-mail-sentinel')
    expect(draft.bodyHtml).not.toContain('\u200b')
    expect(draft.bodyText).not.toContain('\u200b')
    expect(draft.bodyText).toContain('P6 24px back default 宋体 默认')
    wrapper.unmount()
  })

  it('validates links in a popover, inserts and removes links without window.prompt, and inserts emoji from the panel', async () => {
    const promptSpy = vi.spyOn(window, 'prompt').mockImplementation(() => null)
    const wrapper = mountInbox()
    await flushPromises()
    await openComposer(wrapper)
    try {
      await setEditorHtml(wrapper, '<p>Visit example docs today</p>')
      selectTextInEditor(wrapper, 'example docs')
      await wrapper.find('#compose-editor').trigger('mouseup')
      await wrapper.find('.editor-toolbar button[aria-label="插入或编辑链接"]').trigger('click')
      await nextTick()
      expect(wrapper.find('.link-popover').exists()).toBe(true)
      expect(wrapper.find('.link-popover input[aria-label="链接文字"]').element.value).toBe('example docs')
      expect(wrapper.find('.link-popover input[aria-label="链接地址"]').element.value).toBe('')

      await wrapper.find('.link-popover input[aria-label="链接文字"]').setValue('示例站点')
      await wrapper.find('.link-popover input[aria-label="链接地址"]').setValue('javascript:alert(1)')
      await wrapper.findAll('.link-popover .popover-btn').find((button) => button.text() === '确定')!.trigger('click')
      await nextTick()
      expect(wrapper.find('.link-error').text()).toContain('仅支持 http://、https://、mailto:、tel: 链接')
      expect(editorElement(wrapper).querySelector('a')).toBeNull()
      expect(wrapper.find('.link-popover').exists()).toBe(true)

      // 回车确认；无协议地址自动补 https://。
      await wrapper.find('.link-popover input[aria-label="链接地址"]').setValue('example.com/docs')
      await wrapper.find('.link-popover input[aria-label="链接地址"]').trigger('keydown', { key: 'Enter' })
      await nextTick()
      expect(wrapper.find('.link-popover').exists()).toBe(false)
      const anchor = editorElement(wrapper).querySelector('a') as HTMLAnchorElement | null
      expect(anchor).toBeTruthy()
      expect(anchor!.getAttribute('href')).toBe('https://example.com/docs')
      expect(anchor!.textContent).toBe('示例站点')
      expect(editorElement(wrapper).textContent).toContain('Visit 示例站点 today')

      // 光标进入链接后可移除链接，文字保留为普通文本。
      const textNode = anchor!.firstChild as Text
      const linkRange = document.createRange()
      linkRange.setStart(textNode, 1)
      linkRange.collapse(true)
      window.getSelection()!.removeAllRanges()
      window.getSelection()!.addRange(linkRange)
      await wrapper.find('#compose-editor').trigger('mouseup')
      await nextTick()
      const unlinkButton = wrapper.find('.editor-toolbar button[aria-label="移除链接"]')
      expect(unlinkButton.attributes('disabled')).toBeUndefined()
      await unlinkButton.trigger('click')
      await nextTick()
      expect(editorElement(wrapper).querySelector('a')).toBeNull()
      expect(editorElement(wrapper).textContent).toContain('Visit 示例站点 today')

      // Esc 可取消链接面板。
      selectTextInEditor(wrapper, 'today')
      await wrapper.find('#compose-editor').trigger('mouseup')
      await wrapper.find('.editor-toolbar button[aria-label="插入或编辑链接"]').trigger('click')
      await nextTick()
      await wrapper.find('.link-popover input[aria-label="链接地址"]').trigger('keydown', { key: 'Escape' })
      await nextTick()
      expect(wrapper.find('.link-popover').exists()).toBe(false)

      // Emoji 面板：>= 24 个，点击后插入到当前选区并关闭面板。
      selectTextInEditor(wrapper, 'today', true)
      await wrapper.find('#compose-editor').trigger('mouseup')
      await wrapper.find('.editor-toolbar button[aria-label="插入表情"]').trigger('click')
      await nextTick()
      const emojiButtons = wrapper.findAll('.emoji-popover .emoji-btn')
      expect(emojiButtons.length).toBeGreaterThanOrEqual(24)
      const emoji = emojiButtons[0].text()
      await emojiButtons[0].trigger('click')
      await nextTick()
      expect(wrapper.find('.emoji-popover').exists()).toBe(false)
      expect(editorElement(wrapper).textContent).toContain(`today${emoji}`)
      expect(promptSpy).not.toHaveBeenCalled()
    } finally {
      promptSpy.mockRestore()
      wrapper.unmount()
    }
  })

  it('uploads attachments as pure base64, allows attachment-only mail, removes items and clears everything on reset', async () => {
    mocks.send.mockResolvedValueOnce({
      ...sentDetail,
      id: 31,
      status: 'sent',
      subject: '附件-only',
      to_emails: ['alice@example.test'],
      body_text: '',
      body_html: '',
      attachments: [
        { id: 71, filename: '季度 报告.txt', content_type: 'text/plain', size_bytes: 14 },
        { id: 72, filename: 'raw.bin', content_type: 'application/octet-stream', size_bytes: 4 },
      ],
    })
    mocks.sentList.mockResolvedValueOnce(sentPage({ items: [{ ...sentRow, id: 31, status: 'sent' }], total: 1 }))
    const wrapper = mountInbox()
    await flushPromises()
    await openComposer(wrapper)
    await fillCompose(wrapper, { to: 'alice@example.test', subject: '附件-only', html: '' })
    expect(editorElement(wrapper).innerHTML).toBe('')

    const textFile = new File(['Hello 附件'], '季度 报告.txt', { type: 'text/plain' })
    const rawFile = new File([new Uint8Array([1, 2, 3, 4])], 'raw.bin', { type: '' })
    const removable = new File(['remove me'], '待移除.md', { type: 'text/markdown' })
    const fileInput = wrapper.find('.compose-file-input')
    Object.defineProperty(fileInput.element, 'files', { value: [textFile], configurable: true })
    await fileInput.trigger('change')
    await vi.waitFor(() => {
      expect(wrapper.findAll('.attachment-item')).toHaveLength(1)
      expect(wrapper.find('.attachment-reading').text()).toContain('已就绪')
    })
    expect((fileInput.element as HTMLInputElement).value).toBe('')

    Object.defineProperty(fileInput.element, 'files', { value: [rawFile], configurable: true })
    await fileInput.trigger('change')
    await vi.waitFor(() => {
      expect(wrapper.findAll('.attachment-item')).toHaveLength(2)
      expect(wrapper.findAll('.attachment-reading.done')).toHaveLength(2)
    })
    await composer(wrapper).addFiles([removable])
    await vi.waitFor(() => expect(wrapper.findAll('.attachment-item')).toHaveLength(3))
    expect(wrapper.findAll('.attachment-name').map((item) => item.text())).toEqual(['季度 报告.txt', 'raw.bin', '待移除.md'])
    expect(wrapper.findAll('.attachment-name')[0].attributes('title')).toBe('季度 报告.txt')
    expect(wrapper.find('.attachments-count').text()).toMatch(/附件 3 个 · 合计 .* \/ 8 MB/)
    await wrapper.findAll('.attachment-remove')[2].trigger('click')
    await nextTick()
    expect(wrapper.findAll('.attachment-item')).toHaveLength(2)
    expect(wrapper.find('.attachments-count').text()).toMatch(/附件 2 个 · 合计 .* \/ 8 MB/)
    expect(wrapper.find('.compose-footer').text()).toMatch(/附件 2 个 · 合计 .* \/ 8 MB/)

    const expectedTextBase64 = await fileToBase64(textFile)
    mocks.send.mockClear()
    await clickModalButton(wrapper, '发送')
    await flushPromises()
    expect(mocks.send).toHaveBeenCalledTimes(1)
    const payload = mocks.send.mock.calls[0][0]
    expect(payload.to).toEqual(['alice@example.test'])
    expect(payload.subject).toBe('附件-only')
    expect(payload.body_text).toBe('')
    expect(payload.body_html).toBe('')
    expect(payload.attachments).toEqual([
      { filename: '季度 报告.txt', content_type: 'text/plain', data_base64: expectedTextBase64 },
      { filename: 'raw.bin', content_type: 'application/octet-stream', data_base64: 'AQIDBA==' },
    ])
    const resultText = wrapper.find('.compose-result').text()
    expect(resultText).toContain('已发送')
    expect(resultText).toContain('附件 2 个')
    expect(resultText).toContain('季度 报告.txt')
    expect(resultText).toContain('raw.bin')

    await clickModalButton(wrapper, '再写一封')
    expect(wrapper.findAll('.attachment-item')).toHaveLength(0)
    expect(wrapper.find('.compose-footer').text()).toContain('附件 0 个 · 合计 0 B / 8 MB')
    expect((wrapper.find('.compose-file-input').element as HTMLInputElement).value).toBe('')
    wrapper.unmount()
  })

  it('rejects attachments beyond 10 files or 8 MB with explicit warnings while keeping valid ones', async () => {
    const wrapper = mountInbox()
    await flushPromises()
    await openComposer(wrapper)

    const twelve = Array.from({ length: 12 }, (_, index) => new File([`file-${index + 1}`], `附件-${index + 1}.txt`, { type: 'text/plain' }))
    await composer(wrapper).addFiles(twelve)
    await vi.waitFor(() => {
      expect(wrapper.findAll('.attachment-item')).toHaveLength(10)
      expect(wrapper.findAll('.attachment-reading.done')).toHaveLength(10)
    })
    expect(wrapper.findAll('.attachment-name').map((item) => item.text())).toEqual(
      Array.from({ length: 10 }, (_, index) => `附件-${index + 1}.txt`),
    )
    expect(wrapper.text()).not.toContain('附件-11.txt')
    expect(mocks.message.warning).toHaveBeenCalledWith(expect.stringContaining('最多添加 10 个附件'))

    // A fresh composer rejects a file over the 8 MB total while still accepting a small sibling.
    const second = mountInbox()
    await flushPromises()
    await openComposer(second)
    mocks.message.warning.mockClear()
    const tooBig = new File(['x'], '超大附件.bin', { type: 'application/octet-stream' })
    Object.defineProperty(tooBig, 'size', { value: 8 * 1024 * 1024 + 1 })
    const small = new File(['ok'], '小文件.txt', { type: 'text/plain' })
    await composer(second).addFiles([tooBig, small])
    await vi.waitFor(() => expect(second.findAll('.attachment-item')).toHaveLength(1))
    expect(second.find('.attachment-name').text()).toBe('小文件.txt')
    expect(second.text()).not.toContain('超大附件.bin')
    expect(mocks.message.warning).toHaveBeenCalledWith(expect.stringContaining('附件合计不能超过 8 MB'))
    second.unmount()
    wrapper.unmount()
  })

  it('passes backend-provided outbound limits into the composer for display, warnings and rejection', async () => {
    const customLimits = {
      ...DEFAULT_MAIL_LIMITS,
      outbound_max_attachments: 2,
      outbound_max_total_mb: 1,
    }
    mocks.list.mockResolvedValueOnce(inboxPage({ limits: customLimits }))
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)

    expect(state.composeMaxAttachments).toBe(2)
    expect(state.composeMaxTotalBytes).toBe(1024 * 1024)
    await openComposer(wrapper)
    expect(wrapper.find('.compose-footer').text()).toContain('附件 0 个 · 合计 0 B / 1 MB')
    expect(wrapper.find('.attachments-count').text()).toBe('附件 0 个 · 合计 0 B / 1 MB')
    expect(wrapper.find('.attachments-add-button').attributes('title')).toContain('最多 2 个，合计不超过 1 MB')
    expect(wrapper.find('.attachments-empty').text()).toContain('最多 2 个，合计不超过 1 MB')
    expect(wrapper.find('.compose-footer').text()).not.toContain('/ 8 MB')

    const makeSizedFile = (name: string, content: string, size: number) => {
      const file = new File([content], name, { type: 'application/octet-stream' })
      Object.defineProperty(file, 'size', { value: size })
      return file
    }
    const first = makeSizedFile('已占 600K.bin', 'a', 600 * 1024)
    const tooLarge = makeSizedFile('超出 1MB 上限.bin', 'b', 600 * 1024)
    const small = makeSizedFile('小文件.txt', 'c', 10 * 1024)
    const tooMany = makeSizedFile('第三个.txt', 'd', 1)
    await composer(wrapper).addFiles([first, tooLarge, small, tooMany])
    await vi.waitFor(() => {
      expect(wrapper.findAll('.attachment-item')).toHaveLength(2)
      expect(wrapper.findAll('.attachment-reading.done')).toHaveLength(2)
    })

    expect(wrapper.findAll('.attachment-name').map((item) => item.text())).toEqual(['已占 600K.bin', '小文件.txt'])
    expect(wrapper.text()).not.toContain('超出 1MB 上限.bin')
    expect(wrapper.text()).not.toContain('第三个.txt')
    expect(mocks.message.warning).toHaveBeenCalledWith('最多添加 2 个附件，已忽略：第三个.txt')
    expect(mocks.message.warning).toHaveBeenCalledWith('附件合计不能超过 1 MB，已忽略：超出 1MB 上限.bin')
    expect(wrapper.find('.attachments-count').text()).toBe('附件 2 个 · 合计 610.0 KB / 1 MB')
    expect(wrapper.find('.compose-footer').text()).toContain('附件 2 个 · 合计 610.0 KB / 1 MB')
    wrapper.unmount()
  })

  it('opens sent detail with sanitized rich HTML by default, retries failed/outbox records and deletes with refresh', async () => {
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
      body_html: [
        '<p style="color: rgb(90, 70, 148); text-align: center;">Hello <b>HTML</b></p>',
        '<script>window.__mail_xss = 1</script>',
        '<img src="x" onerror="window.__mail_xss = 2">',
        '<a href="https://example.com/">link</a>',
        '<p style="background-image: url(https://evil.example/pixel); font-weight: 700">safe bold</p>',
      ].join(''),
      attachments: [],
    }
    mocks.sentGet.mockResolvedValueOnce(outboxDetail)
    await state.openSentDetail(outboxRow)
    await flushPromises()
    expect(mocks.sentGet).toHaveBeenCalledWith(11)
    expect(state.showSentDetail).toBe(true)
    // 有 body_html 时默认按 HTML 展示，不再先落到纯文本。
    expect(state.showSentHtml).toBe(true)
    expect(state.sentSanitizedHtml).toContain('Hello')
    expect(state.sentSanitizedHtml).not.toContain('<script')
    expect(state.sentSanitizedHtml).not.toContain('<img')
    expect(state.sentSanitizedHtml).not.toContain('onerror')
    expect(state.sentSanitizedHtml).not.toContain('background-image')
    expect(state.sentSanitizedHtml).not.toContain('evil.example')

    const detailText = wrapper.find('.sent-detail').text()
    expect(detailText).toContain('Alice <alice@example.test>')
    expect(detailText).toContain('bob@example.org')
    expect(detailText).toContain('carol@example.org')
    expect(detailText).toContain('dave@example.org')
    expect(detailText).toContain('已写入发件箱/待投递')
    expect(detailText).toContain('服务器未配置外发通道，仅本站用户可收到')
    expect(detailText).toContain('<sent-11@example.test>')

    const html = wrapper.find('.sent-detail .mail-html-body')
    expect(html.exists()).toBe(true)
    expect(wrapper.find('.sent-detail .mail-text-body').exists()).toBe(false)
    expect(html.text()).toContain('Hello HTML')
    expect(html.text()).toContain('safe bold')
    expect(html.find('script').exists()).toBe(false)
    expect(html.find('img').exists()).toBe(false)
    expect(html.html()).not.toContain('onerror')
    const styledParagraph = html.find('p')
    expect(styledParagraph.attributes('style')).toContain('color: rgb(90, 70, 148)')
    expect(styledParagraph.attributes('style')).toContain('text-align: center')
    expect(html.findAll('p')[1].attributes('style')).toContain('font-weight: 700')

    // 保留 HTML / 纯文本切换。
    await wrapper.findAll('.sent-detail .view-switch button').find((button) => button.text() === '纯文本')!.trigger('click')
    await nextTick()
    expect(state.showSentHtml).toBe(false)
    expect(wrapper.find('.sent-detail .mail-text-body').text()).toContain('Plain body')
    expect(wrapper.find('.sent-detail .mail-html-body').exists()).toBe(false)
    await wrapper.findAll('.sent-detail .view-switch button').find((button) => button.text() === '网页视图')!.trigger('click')
    await nextTick()
    expect(state.showSentHtml).toBe(true)
    expect(wrapper.find('.sent-detail .mail-html-body').exists()).toBe(true)

    // Failed detail shows the status, error reason and attempts, still defaulting to HTML when available.
    mocks.sentGet.mockResolvedValueOnce({
      ...outboxDetail,
      ...failedRow,
      body_html: '<div>failed body</div>',
    })
    await state.openSentDetail(failedRow)
    await flushPromises()
    expect(state.showSentHtml).toBe(true)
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

    // A legacy plain-text-only mail falls back to the text body.
    mocks.sentGet.mockResolvedValueOnce({ ...sentDetail, id: 15, body_text: '旧纯文本邮件', body_html: null })
    await state.openSentDetail({ ...sentRow, id: 15 })
    await flushPromises()
    expect(state.showSentHtml).toBe(false)
    expect(wrapper.find('.sent-detail .mail-text-body').text()).toContain('旧纯文本邮件')
    wrapper.unmount()
  })

  it('renders inbox rich HTML by default and routes personal attachment downloads through the owner API', async () => {
    const env = stubDownloadEnvironment()
    try {
      const wrapper = mountInbox()
      await flushPromises()
      const state = setupState(wrapper)
      mocks.get.mockResolvedValueOnce(inboxDetail())
      await state.openDetail(inboxRow)
      await flushPromises()

      expect(mocks.get).toHaveBeenCalledWith(21)
      expect(state.showDetail).toBe(true)
      expect(state.showHtml).toBe(true)
      expect(mocks.list).toHaveBeenCalledTimes(2)
      const html = wrapper.find('.mail-detail .mail-html-body')
      expect(html.exists()).toBe(true)
      expect(wrapper.find('.mail-detail .mail-text-body').exists()).toBe(false)
      expect(html.find('h2').attributes('style')).toContain('color: rgb(90, 70, 148)')
      expect(html.find('h2').attributes('style')).toContain('text-align: center')
      expect(html.find('p').attributes('style')).toContain('font-weight: 700')
      const coloredSpan = html.find('p span')
      expect(coloredSpan.attributes('style')).toContain('color: rgb(184, 77, 61)')
      expect(coloredSpan.attributes('style')).toContain('background-color: rgb(255, 241, 202)')
      expect(html.find('script').exists()).toBe(false)
      expect(html.find('img').exists()).toBe(false)
      expect(html.html()).not.toContain('onerror')

      await wrapper.findAll('.mail-detail .view-switch button').find((button) => button.text() === '纯文本')!.trigger('click')
      await nextTick()
      expect(state.showHtml).toBe(false)
      expect(wrapper.find('.mail-detail .mail-text-body').text()).toContain('纯文本回退正文')
      await wrapper.findAll('.mail-detail .view-switch button').find((button) => button.text() === '网页视图')!.trigger('click')
      await nextTick()
      expect(state.showHtml).toBe(true)

      const attachmentButtons = wrapper.findAll('.mail-detail .mail-attachment')
      expect(attachmentButtons).toHaveLength(1)
      expect(attachmentButtons[0].text()).toContain('报价单 2026.pdf')
      expect(attachmentButtons[0].text()).toContain('2.0 KB')
      expect(attachmentButtons[0].attributes('title')).toBe('下载附件 报价单 2026.pdf')
      expect(attachmentButtons[0].attributes('type')).toBe('button')

      const blob = new Blob(['pdf-bytes'], { type: 'application/pdf' })
      mocks.downloadInboxAttachment.mockResolvedValueOnce(blob)
      await attachmentButtons[0].trigger('click')
      await flushPromises()
      expect(mocks.downloadInboxAttachment).toHaveBeenCalledWith(21, 5)
      expect(mocks.downloadSentAttachment).not.toHaveBeenCalled()
      expect(mocks.adminDownloadAttachment).not.toHaveBeenCalled()
      expect(env.createObjectURL).toHaveBeenCalledWith(blob)
      expect(env.downloads).toHaveLength(1)
      expect(env.downloads[0].download).toBe('报价单 2026.pdf')
      await vi.waitFor(() => expect(env.revokeObjectURL).toHaveBeenCalledWith('blob:mock-download-url'))
      expect(document.querySelectorAll('a[download]').length).toBe(0)

      // Download failures are surfaced by the HTTP interceptor; the component resets its loading state quietly.
      mocks.downloadInboxAttachment.mockRejectedValueOnce(new Error('附件不存在'))
      await wrapper.find('.mail-detail .mail-attachment').trigger('click')
      await flushPromises()
      expect(state.downloadingAttachment).toBeNull()
      expect(env.downloads).toHaveLength(1)
      expect(wrapper.find('.mail-detail .mail-attachment').attributes('disabled')).toBeUndefined()
      wrapper.unmount()
    } finally {
      env.restore()
    }
  })

  it('uses the admin attachment endpoint and sent attachment endpoint for their respective scopes', async () => {
    const env = stubDownloadEnvironment()
    const adminWrapper = mountInbox()
    const sentWrapper = mountInbox()
    try {
      // Admin scope: other mailbox messages must be downloaded through /admin/mailboxes/:id/messages/:messageId/...
      mocks.route.query = { mailbox_id: '7' }
      mocks.adminList.mockResolvedValue(
        inboxPage({ mailbox: { ...mailbox, id: 7, address: 'other@example.test' } }),
      )
      mocks.adminGet.mockResolvedValueOnce({ ...inboxDetail({ mailbox_id: 7 }), attachments: [inboxAttachment] })
      const adminState = setupState(adminWrapper)
      await adminState.loadMessages()
      await flushPromises()
      await adminState.openDetail({ id: 21 })
      await flushPromises()
      expect(adminState.isAdminScope).toBe(true)
      expect(adminWrapper.find('.mail-detail .mail-html-body').exists()).toBe(true)
      const adminBlob = new Blob(['admin-pdf'], { type: 'application/pdf' })
      mocks.adminDownloadAttachment.mockResolvedValueOnce(adminBlob)
      await adminWrapper.find('.mail-detail .mail-attachment').trigger('click')
      await flushPromises()
      expect(mocks.adminDownloadAttachment).toHaveBeenCalledWith(7, 21, 5)
      expect(mocks.downloadInboxAttachment).not.toHaveBeenCalled()
      expect(mocks.downloadSentAttachment).not.toHaveBeenCalled()
      expect(env.createObjectURL).toHaveBeenCalledWith(adminBlob)
      expect(env.downloads[0].download).toBe('报价单 2026.pdf')
      adminState.showDetail = false
      adminWrapper.unmount()

      // Personal Sent folder: use /inbox/sent/:sentId/attachments/:attachmentId.
      mocks.route.query = {}
      await sentWrapper.vm.$forceUpdate()
      await flushPromises()
      const sentState = setupState(sentWrapper)
      sentState.switchTab('sent')
      await flushPromises()
      const sentAttachment: MailAttachment = {
        id: 9,
        filename: '发送附件.zip',
        content_type: 'application/zip',
        size_bytes: 1024,
      }
      mocks.sentGet.mockResolvedValueOnce({ ...sentDetail, status: 'sent', attachments: [sentAttachment] })
      await sentState.openSentDetail(sentRow)
      await flushPromises()
      expect(sentState.showSentHtml).toBe(true)
      const sentAttachmentButton = sentWrapper.find('.sent-detail .mail-attachment')
      expect(sentAttachmentButton.exists()).toBe(true)
      expect(sentAttachmentButton.text()).toContain('发送附件.zip')
      expect(sentAttachmentButton.text()).toContain('1.0 KB')
      const sentBlob = new Blob(['zip-bytes'], { type: 'application/zip' })
      mocks.downloadSentAttachment.mockResolvedValueOnce(sentBlob)
      await sentAttachmentButton.trigger('click')
      await flushPromises()
      expect(mocks.downloadSentAttachment).toHaveBeenCalledWith(11, 9)
      expect(mocks.downloadInboxAttachment).not.toHaveBeenCalled()
      expect(mocks.adminDownloadAttachment).toHaveBeenCalledTimes(1)
      expect(env.createObjectURL).toHaveBeenCalledWith(sentBlob)
      expect(env.downloads.some((download) => download.download === '发送附件.zip')).toBe(true)
      sentWrapper.unmount()
    } finally {
      if (adminWrapper.exists()) adminWrapper.unmount()
      env.restore()
    }
  })

  it('runs real diagnostics, renders warning styles and check details, refreshes inbox and opens the test message', async () => {
    const reportDeferred = deferred<DiagnosticReport>()
    const warningReport = diagnosticReport({
      status: 'warning',
      summary: '收信正常，但公网 MX 抽样存在告警',
      duration_ms: 3210,
      checks: [
        { id: 'mailbox', label: '本机 ESMTP', status: 'pass', summary: '25 端口应答正常', detail: '220 mail.example.test ESMTP' },
        { id: 'inbound', label: '入站收信', status: 'pass', summary: '收信目录校验通过', detail: '邮箱 alice@example.test 可收信' },
        {
          id: 'external_route',
          label: '公网 MX 抽样',
          status: 'warn',
          summary: '部分公网 MX 不可达',
          detail: '抽样探测 qq.com:25 超时 3000ms，可能被云厂商封禁 25 端口',
        },
        { id: 'roundtrip', label: '回环测试邮件', status: 'skip', summary: '未执行额外回环', detail: '本轮跳过原因：仅做样例展示' },
      ],
      test_message_id: 42,
      test_subject: '[收发信自检] 2026-12-26 18:00',
    })
    mocks.diagnose.mockReturnValueOnce(reportDeferred.promise)
    mocks.list.mockResolvedValue(inboxPage({ items: [{ ...inboxRow, subject: '原有邮件' }], total: 1, unread: 1 }))
    mocks.get.mockResolvedValueOnce({
      ...inboxDetail({
        id: 42,
        subject: '[收发信自检] 2026-12-26 18:00',
        from_name: 'Alice',
        from_email: 'alice@example.test',
        body_html: '<h2 style="color: rgb(90, 70, 148); text-align: center;">自检通过</h2><p>这是一封真实的测试邮件。</p>',
        attachments: [],
      }),
    })
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    state.switchTab('sent')
    await flushPromises()
    expect(state.activeTab).toBe('sent')
    const listCallsBefore = mocks.list.mock.calls.length

    const diagnoseButton = wrapper.findAll('.head-actions button').find((button) => button.text().includes('检测收发信'))
    expect(diagnoseButton).toBeTruthy()
    await diagnoseButton!.trigger('click')
    await nextTick()
    expect(mocks.diagnose).toHaveBeenCalledTimes(1)
    expect(state.showDiagnostics).toBe(true)
    expect(state.diagnosing).toBe(true)
    const modal = wrapper.find('.modal-stub')
    expect(modal.find('.modal-title').text()).toBe('收发信诊断')
    expect(modal.find('.diag-running').text()).toContain('正在真实探测 SMTP 并发送测试邮件')
    expect(modal.find('.diag-spinner').attributes('aria-hidden')).toBe('true')
    expect(wrapper.find('.diag-open-test-button').exists()).toBe(false)
    // 运行期间重复触发入口或重新检测都被拒绝。
    state.openDiagnostics()
    await state.runDiagnose()
    expect(mocks.diagnose).toHaveBeenCalledTimes(1)
    expect(diagnoseButton!.attributes('disabled')).toBeDefined()

    reportDeferred.resolve(warningReport)
    await flushPromises()
    await nextTick()
    expect(state.diagnosing).toBe(false)
    expect(state.diagnosticReport).toEqual(warningReport)
    expect(state.activeTab).toBe('inbox')
    expect(mocks.list.mock.calls.length).toBe(listCallsBefore + 1)

    const diagModal = wrapper.find('.modal-stub')
    const diagnostic = diagModal.find('.diagnostic-modal')
    expect(diagnostic.classes()).toContain('diag-tone-warning')
    const summary = diagModal.find('.diag-summary')
    expect(summary.classes()).toContain('diag-tone-warning')
    expect(summary.text()).toContain('存在警告')
    expect(summary.text()).not.toContain('收发检测通过')
    expect(summary.text()).toContain('收信正常，但公网 MX 抽样存在告警')
    const meta = diagModal.find('.diag-meta').text()
    expect(meta).toContain('alice@example.test')
    expect(meta).toContain('Lettre MX直投')
    expect(meta).toContain('3210 ms')
    expect(meta).toMatch(/\d{4}-\d{2}-\d{2} \d{2}:\d{2}/)
    expect(diagModal.text()).toContain('[收发信自检] 2026-12-26 18:00')

    const checks = diagModal.findAll('.diag-check')
    expect(checks).toHaveLength(4)
    expect(checks[0].classes()).toContain('diag-check-success')
    expect(checks[0].text()).toContain('本机 ESMTP')
    expect(checks[0].text()).toContain('通过')
    expect(checks[0].text()).toContain('25 端口应答正常')
    expect(checks[0].text()).toContain('220 mail.example.test ESMTP')
    expect(checks[2].classes()).toContain('diag-check-warning')
    expect(checks[2].text()).toContain('公网 MX 抽样')
    expect(checks[2].text()).toContain('警告')
    expect(checks[2].text()).toContain('部分公网 MX 不可达')
    expect(checks[2].text()).toContain('抽样探测 qq.com:25 超时 3000ms，可能被云厂商封禁 25 端口')
    expect(checks[3].classes()).toContain('diag-check-neutral')
    expect(checks[3].text()).toContain('已跳过')
    expect(diagModal.find('.diag-check-warning .diag-check-detail').text()).toContain('封禁 25 端口')

    const openTestButton = diagModal.findAll('button').find((button) => button.text().trim() === '打开测试邮件')
    expect(openTestButton).toBeTruthy()
    await openTestButton!.trigger('click')
    await flushPromises()
    expect(state.showDiagnostics).toBe(false)
    expect(state.diagnosticReport).toBeNull()
    expect(state.diagnosing).toBe(false)
    expect(mocks.get).toHaveBeenCalledWith(42)
    expect(state.showDetail).toBe(true)
    expect(state.detail?.id).toBe(42)
    expect(state.showHtml).toBe(true)
    expect(mocks.list.mock.calls.length).toBe(listCallsBefore + 2)
    const detailHtml = wrapper.find('.mail-detail .mail-html-body')
    expect(detailHtml.text()).toContain('自检通过')
    expect(detailHtml.find('h2').attributes('style')).toContain('color: rgb(90, 70, 148)')
    wrapper.unmount()
  })

  it('never disguises error / HTTP-failed diagnostics as success and recovers on retry', async () => {
    const errorReport = diagnosticReport({
      status: 'error',
      summary: '外发通道不可用，测试邮件未送达',
      delivery_mode: 'outbox',
      checks: [
        { id: 'outbound_channel', label: '外发通道', status: 'fail', summary: 'SMTP 中继认证失败', detail: '535 authentication failed: invalid relay credentials' },
        { id: 'roundtrip', label: '回环测试邮件', status: 'skip', summary: '未发送测试邮件', detail: '外发通道不可用，无法生成可阅读的测试邮件' },
      ],
      test_message_id: null,
      test_subject: null,
    })
    mocks.diagnose.mockResolvedValueOnce(errorReport)
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    const listCallsBefore = mocks.list.mock.calls.length
    await wrapper.find('.diagnose-button').trigger('click')
    await flushPromises()
    await nextTick()

    const diagnostic = wrapper.find('.diagnostic-modal')
    expect(state.diagnosing).toBe(false)
    expect(diagnostic.classes()).toContain('diag-tone-error')
    expect(diagnostic.find('.diag-summary').classes()).toContain('diag-tone-error')
    expect(diagnostic.find('.diag-summary').text()).toContain('检测未通过')
    expect(diagnostic.find('.diag-summary').text()).not.toContain('收发检测通过')
    expect(diagnostic.find('.diag-check-error').text()).toContain('外发通道')
    expect(diagnostic.find('.diag-check-error').text()).toContain('失败')
    expect(diagnostic.find('.diag-check-error').text()).toContain('535 authentication failed: invalid relay credentials')
    expect(diagnostic.find('.diag-check-neutral').text()).toContain('已跳过')
    expect(diagnostic.find('.diag-no-test').text()).toContain('本次未生成可打开的测试邮件')
    expect(wrapper.find('.diag-open-test-button').exists()).toBe(false)
    expect(mocks.list.mock.calls.length).toBe(listCallsBefore + 1)

    // HTTP failure: loading must stop, error is shown inside the modal with role=alert.
    mocks.diagnose.mockRejectedValueOnce(new Error('请求超时，请稍后重试'))
    await wrapper.find('.diag-rerun-button').trigger('click')
    await flushPromises()
    await nextTick()
    expect(state.diagnosing).toBe(false)
    expect(state.diagnosticReport).toBeNull()
    expect(state.diagnosticError).toBe('请求超时，请稍后重试')
    const errorPanel = wrapper.find('.diagnostic-modal .diag-error')
    expect(errorPanel.exists()).toBe(true)
    expect(errorPanel.attributes('role')).toBe('alert')
    expect(errorPanel.text()).toContain('诊断请求失败')
    expect(errorPanel.text()).toContain('请求超时，请稍后重试')
    expect(wrapper.find('.diagnostic-modal .diag-summary').exists()).toBe(false)

    // Retry recovers with a genuine pass report.
    mocks.diagnose.mockResolvedValueOnce(diagnosticReport({ status: 'ok', summary: '全部通过', test_message_id: 43, test_subject: '[收发信自检] 重试成功' }))
    await wrapper.find('.diag-rerun-button').trigger('click')
    await flushPromises()
    await nextTick()
    expect(state.diagnosing).toBe(false)
    expect(state.diagnosticError).toBe('')
    expect(wrapper.find('.diagnostic-modal').classes()).toContain('diag-tone-success')
    expect(wrapper.find('.diag-summary').text()).toContain('收发检测通过')
    expect(wrapper.find('.diag-open-test-button').exists()).toBe(true)

    // Closing resets the report/running state so reopening always starts a fresh probe.
    await wrapper.find('.diag-close-button').trigger('click')
    await nextTick()
    expect(state.showDiagnostics).toBe(false)
    expect(state.diagnosticReport).toBeNull()
    expect(state.diagnosticError).toBe('')
    expect(state.diagnosing).toBe(false)
    wrapper.unmount()
  })

  it('offers diagnostics for a disabled personal mailbox and ignores stale responses after closing or switching scope', async () => {
    mocks.list.mockResolvedValueOnce(
      inboxPage({ mailbox: { ...mailbox, status: 'disabled' }, delivery_mode: 'outbox', delivery_available: false }),
    )
    mocks.diagnose.mockResolvedValueOnce(
      diagnosticReport({
        status: 'error',
        summary: '邮箱已停用，无法完成回环',
        checks: [{ id: 'mailbox', label: '邮箱状态', status: 'fail', summary: '当前邮箱已停用', detail: '请在邮箱管理中启用后再检测' }],
        test_message_id: null,
        test_subject: null,
      }),
    )
    const wrapper = mountInbox()
    await flushPromises()
    const state = setupState(wrapper)
    const composeButton = wrapper.findAll('.head-actions button').find((button) => button.text().includes('写邮件'))
    expect(composeButton!.attributes('disabled')).toBeDefined()
    const diagnoseButton = wrapper.find('.diagnose-button')
    expect(diagnoseButton.exists()).toBe(true)
    expect(diagnoseButton.attributes('disabled')).toBeUndefined()
    await diagnoseButton.trigger('click')
    await flushPromises()
    await nextTick()
    expect(mocks.diagnose).toHaveBeenCalledTimes(1)
    expect(wrapper.find('.diagnostic-modal').classes()).toContain('diag-tone-error')
    expect(wrapper.find('.diag-check-error').text()).toContain('当前邮箱已停用')
    wrapper.unmount()

    // Closing while a probe is in flight ignores the late response.
    const slow = deferred<DiagnosticReport>()
    mocks.diagnose.mockReturnValueOnce(slow.promise)
    const second = mountInbox()
    await flushPromises()
    const secondState = setupState(second)
    secondState.openDiagnostics()
    await nextTick()
    expect(secondState.diagnosing).toBe(true)
    secondState.closeDiagnostics()
    await nextTick()
    expect(secondState.showDiagnostics).toBe(false)
    expect(secondState.diagnosing).toBe(false)
    const listCallsAfterClose = mocks.list.mock.calls.length
    slow.resolve(diagnosticReport({ test_message_id: 99, test_subject: '迟到的测试邮件' }))
    await flushPromises()
    await nextTick()
    expect(secondState.diagnosticReport).toBeNull()
    expect(secondState.diagnosing).toBe(false)
    expect(mocks.list.mock.calls.length).toBe(listCallsAfterClose)
    expect(mocks.get).not.toHaveBeenCalledWith(99)

    // Switching to an admin mailbox scope closes the modal and discards the old mailbox's async report.
    const stale = deferred<DiagnosticReport>()
    mocks.diagnose.mockReturnValueOnce(stale.promise)
    secondState.openDiagnostics()
    await nextTick()
    expect(secondState.diagnosing).toBe(true)
    mocks.adminList.mockResolvedValueOnce(
      inboxPage({ mailbox: { ...mailbox, id: 9, address: 'other@example.test' }, delivery_mode: 'relay', delivery_available: true }),
    )
    mocks.route.query = { mailbox_id: '9' }
    await nextTick()
    await flushPromises()
    expect(secondState.isAdminScope).toBe(true)
    expect(secondState.showDiagnostics).toBe(false)
    expect(secondState.diagnosing).toBe(false)
    expect(secondState.diagnosticReport).toBeNull()
    stale.resolve(diagnosticReport({ test_message_id: 77, test_subject: '旧邮箱测试邮件', mailbox: { ...mailbox, id: 1, address: 'alice@example.test' } }))
    await flushPromises()
    await nextTick()
    expect(secondState.showDiagnostics).toBe(false)
    expect(secondState.diagnosticReport).toBeNull()
    expect(secondState.diagnosticError).toBe('')
    expect(secondState.diagnosing).toBe(false)
    expect(mocks.get).not.toHaveBeenCalledWith(77)
    expect(mocks.adminList).toHaveBeenCalledWith(9, expect.objectContaining({ page: 1, size: 15 }))
    second.unmount()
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
    expect(state.showSentHtml).toBe(true)
    detailA.resolve({ ...sentDetail, id: 1, subject: 'Detail A' })
    await openA
    await flushPromises()
    expect(state.sentDetail?.id).toBe(2)
    expect(state.sentDetail?.subject).toBe('Detail B')

    // A send that resolves after switching to an admin mailbox scope must not touch the new view.
    state.showSentDetail = false
    state.openCompose()
    await nextTick()
    await fillCompose(wrapper, { to: 'bob@example.org', subject: 'Slow send', html: '<p>Body</p>' })
    const slowSend = deferred<SentMessageDetail>()
    mocks.send.mockReturnValueOnce(slowSend.promise)
    const submit = state.submitCompose()
    await nextTick()
    expect(state.sending).toBe(true)
    // 发送期间：取消、发送、格式工具、编辑器与关闭（closable=false）全部不可用。
    const sendingButtons = wrapper.findAll('.mail-composer button')
    const cancelButton = sendingButtons.find((button) => button.text().trim() === '取消')!
    const sendingButton = sendingButtons.find((button) => button.text().trim() === '发送中…')!
    expect(cancelButton.attributes('disabled')).toBeDefined()
    expect(sendingButton.attributes('disabled')).toBeDefined()
    expect(wrapper.find('.editor-toolbar button[aria-label="加粗"]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('select[aria-label="段落样式"]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('input[type="color"][aria-label="文字颜色"]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('.attachments-add-button').attributes('disabled')).toBeDefined()
    expect(wrapper.find('.compose-file-input').attributes('disabled')).toBeDefined()
    expect(wrapper.find('#compose-editor').attributes('contenteditable')).toBe('false')
    // Even a programmatic close/cancel while sending is refused by the parent guard.
    state.closeCompose()
    expect(state.showCompose).toBe(true)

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
