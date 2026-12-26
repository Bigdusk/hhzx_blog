<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { NButton, NInput } from 'naive-ui'
import {
  ArrowRedoOutline,
  ArrowUndoOutline,
  AttachOutline,
  DocumentAttachOutline,
  LinkOutline,
  SendOutline,
  UnlinkOutline,
} from '@vicons/ionicons5'
import { message } from '@/utils/feedback'
import {
  BLOCK_FORMAT_OPTIONS,
  DEFAULT_EDITOR_FONT_FAMILY,
  EDITOR_FONT_SIZES,
  EMOJI_OPTIONS,
  FONT_FAMILY_OPTIONS,
  FONT_SIZE_OPTIONS,
  MAX_ATTACHMENTS,
  MAX_ATTACHMENT_TOTAL_BYTES,
  attachmentSummary,
  buildLinkHref,
  describeSentResult,
  fileToBase64,
  formatBytes,
  formatMegabyteLimit,
  planAttachmentAddition,
  readEditableText,
} from '@/utils/mail'
import type { ComposerAttachment, ComposerDraft, SentMessageDetail } from '@/types'

const props = withDefaults(
  defineProps<{
    show: boolean
    mailboxAddress: string
    sending: boolean
    error?: string
    result?: SentMessageDetail | null
    /** 后端 InboxPage.limits.outbound_max_attachments 下发；默认值仅作初始 fallback。 */
    maxAttachments?: number
    /** 后端 InboxPage.limits.outbound_max_total_mb * 1024 * 1024 下发。 */
    maxTotalBytes?: number
  }>(),
  { error: '', result: null, maxAttachments: MAX_ATTACHMENTS, maxTotalBytes: MAX_ATTACHMENT_TOTAL_BYTES },
)

const emit = defineEmits<{
  (e: 'update:show', value: boolean): void
  (e: 'send'): void
  (e: 'cancel'): void
  (e: 'close'): void
  (e: 'continue'): void
}>()

/* ------------------------------------------------------------------ */
/* 窗口与草稿                                                          */
/* ------------------------------------------------------------------ */

const to = ref('')
const cc = ref('')
const bcc = ref('')
const subject = ref('')
const showCc = ref(false)
const showBcc = ref(false)
const attachments = ref<ComposerAttachment[]>([])
const dragActive = ref(false)

const toInputRef = ref<InstanceType<typeof NInput> | null>(null)
const ccInputRef = ref<InstanceType<typeof NInput> | null>(null)
const bccInputRef = ref<InstanceType<typeof NInput> | null>(null)
const editorRef = ref<HTMLDivElement | null>(null)
const fileInputRef = ref<HTMLInputElement | null>(null)
const dialogRef = ref<HTMLElement | null>(null)

const effectiveMaxAttachments = computed(() => {
  const value = props.maxAttachments
  return typeof value === 'number' && Number.isFinite(value) && value >= 1 ? Math.floor(value) : MAX_ATTACHMENTS
})
const effectiveMaxTotalBytes = computed(() => {
  const value = props.maxTotalBytes
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? Math.floor(value) : MAX_ATTACHMENT_TOTAL_BYTES
})
const attachmentMaxMegabytesLabel = computed(() => formatMegabyteLimit(effectiveMaxTotalBytes.value))
const attachmentLimitHint = computed(
  () => `最多 ${effectiveMaxAttachments.value} 个，合计不超过 ${attachmentMaxMegabytesLabel.value}`,
)
const attachmentStatusText = computed(() =>
  attachmentSummary(attachments.value.length, attachmentTotalBytes.value, effectiveMaxTotalBytes.value),
)
const attachmentTotalBytes = computed(() => attachments.value.reduce((sum, item) => sum + item.size, 0))
const hasReadingAttachment = computed(() => attachments.value.some((item) => item.reading))
const sendDisabled = computed(() => props.sending || hasReadingAttachment.value)
const resultInfo = computed(() =>
  props.result ? describeSentResult(props.result.status, props.result.error) : null,
)
const resultAttachmentCount = computed(() => props.result?.attachments?.length ?? 0)
const resultAttachmentNames = computed(() =>
  (props.result?.attachments || [])
    .map((item) => item.filename)
    .filter(Boolean)
    .join('、'),
)

function focusControl(control: unknown): boolean {
  if (control && typeof (control as { focus?: unknown }).focus === 'function') {
    ;(control as { focus: () => void }).focus()
    return true
  }
  return false
}

async function focusStart() {
  await nextTick()
  if (!props.show) return
  if (!focusControl(toInputRef.value)) editorRef.value?.focus()
}

function toggleCc() {
  if (props.sending) return
  showCc.value = !showCc.value
  if (showCc.value) {
    nextTick(() => {
      focusControl(ccInputRef.value)
    })
  }
}

function toggleBcc() {
  if (props.sending) return
  showBcc.value = !showBcc.value
  if (showBcc.value) {
    nextTick(() => {
      focusControl(bccInputRef.value)
    })
  }
}

function readDraft(): ComposerDraft {
  const editor = editorRef.value
  // 发送/校验前清掉仍停留在正文里的零宽哨兵，确保 body_html / body_text 不含占位字符。
  cleanupSentinelSpans(true)
  return {
    to: to.value,
    cc: cc.value,
    bcc: bcc.value,
    subject: subject.value,
    bodyHtml: editor ? editor.innerHTML : '',
    bodyText: editor ? readEditableText(editor) : '',
    attachments: attachments.value.map((item) => ({ ...item })),
  }
}

function resetToolbarState() {
  for (const command of SIMPLE_COMMANDS) activeStates[command] = false
  blockValue.value = 'p'
  fontFamilyValue.value = ''
  fontSizeValue.value = 'default'
  inLink.value = false
}

function reset() {
  to.value = ''
  cc.value = ''
  bcc.value = ''
  subject.value = ''
  showCc.value = false
  showBcc.value = false
  attachments.value = []
  dragActive.value = false
  closeLinkPanel()
  emojiPanelOpen.value = false
  if (editorRef.value) editorRef.value.innerHTML = ''
  if (fileInputRef.value) fileInputRef.value.value = ''
  savedRange = null
  resetToolbarState()
}

/* ------------------------------------------------------------------ */
/* 富文本编辑器：execCommand 封装与选区状态                              */
/* ------------------------------------------------------------------ */

const SIMPLE_COMMANDS = [
  'bold',
  'italic',
  'underline',
  'strikeThrough',
  'justifyLeft',
  'justifyCenter',
  'justifyRight',
  'justifyFull',
  'insertUnorderedList',
  'insertOrderedList',
  'outdent',
  'indent',
] as const
type SimpleCommand = (typeof SIMPLE_COMMANDS)[number]

const activeStates = reactive<Record<SimpleCommand, boolean>>({
  bold: false,
  italic: false,
  underline: false,
  strikeThrough: false,
  justifyLeft: false,
  justifyCenter: false,
  justifyRight: false,
  justifyFull: false,
  insertUnorderedList: false,
  insertOrderedList: false,
  outdent: false,
  indent: false,
})
const blockValue = ref('p')
const fontFamilyValue = ref('')
const fontSizeValue = ref('default')
const textColor = ref('#2d2540')
const highlightColor = ref('#fff1ca')
const inLink = ref(false)
let isComposing = false

let savedRange: Range | null = null

function exec(command: string, value?: string | boolean): boolean {
  if (typeof document.execCommand !== 'function') return false
  try {
    return value === undefined
      ? document.execCommand(command, false)
      : document.execCommand(command, false, value as string)
  } catch {
    return false
  }
}

function queryState(command: string): boolean {
  if (typeof document.queryCommandState !== 'function') return false
  try {
    return document.queryCommandState(command)
  } catch {
    return false
  }
}

function queryValue(command: string): string {
  if (typeof document.queryCommandValue !== 'function') return ''
  try {
    return String(document.queryCommandValue(command) || '')
  } catch {
    return ''
  }
}

function selectionInsideEditor(): Selection | null {
  const editor = editorRef.value
  if (!editor) return null
  const selection = window.getSelection()
  if (!selection || selection.rangeCount === 0) return null
  const range = selection.getRangeAt(0)
  if (!editor.contains(range.commonAncestorContainer)) return null
  return selection
}

function saveSelection() {
  const selection = selectionInsideEditor()
  if (selection) savedRange = selection.getRangeAt(0).cloneRange()
}

/** 让编辑器重新获得焦点并尽量恢复到上次在正文中的选区（工具栏/颜色面板操作前调用）。 */
function restoreSelection(): Selection | null {
  const editor = editorRef.value
  if (!editor) return null
  editor.focus()
  const selection = window.getSelection()
  if (!selection) return null
  // 工具面板里的输入框/下拉框获得焦点时浏览器可能把选区折叠到开头，
  // 因此只要保存的选区仍属于编辑器，就恢复到上次的选区（含非折叠文字选中）。
  if (savedRange && editor.contains(savedRange.commonAncestorContainer)) {
    selection.removeAllRanges()
    selection.addRange(savedRange.cloneRange())
  }
  if (selection.rangeCount === 0 || !editor.contains(selection.getRangeAt(0).commonAncestorContainer)) return null
  return selection
}

function currentRange(): Range | null {
  const active = selectionInsideEditor()
  if (active) return active.getRangeAt(0)
  const editor = editorRef.value
  if (savedRange && editor && editor.contains(savedRange.commonAncestorContainer)) return savedRange
  return null
}

function closestInEditor(node: Node | null | undefined, selector: string): HTMLElement | null {
  const editor = editorRef.value
  let current: Node | null = node || null
  while (current && current !== editor) {
    if (current.nodeType === Node.ELEMENT_NODE) {
      const element = current as HTMLElement
      if (element.matches(selector)) return element
    }
    current = current.parentNode
  }
  return null
}

function findAnchorForRange(range: Range): HTMLAnchorElement | null {
  const found =
    closestInEditor(range.commonAncestorContainer, 'a') ||
    closestInEditor(range.startContainer, 'a') ||
    closestInEditor(range.endContainer, 'a')
  return found as HTMLAnchorElement | null
}

/* ------------------------------------------------------------------ */
/* 折叠光标下的格式：显式样式哨兵 + 脱离旧 inline 包装                    */
/* ------------------------------------------------------------------ */

type InlineStyleProperty = 'fontSize' | 'fontFamily' | 'color' | 'backgroundColor'

const ZERO_WIDTH_SPACE = '\u200b'
const SENTINEL_ATTR = 'data-mail-sentinel'
const SENTINEL_SELECTOR = `span[${SENTINEL_ATTR}]`

// execCommand fontSize 只接受 1–7；每个受支持的字号对应一个独立标记，输入/撤销后可按标记还原成 px。
const FONT_SIZE_MARKERS: Record<string, string> = {
  '12': '1',
  '14': '2',
  '16': '3',
  '18': '4',
  '24': '5',
  '32': '6',
}
const MARKER_TO_FONT_SIZE: Record<string, string> = {
  '1': '12',
  '2': '14',
  '3': '16',
  '4': '18',
  '5': '24',
  '6': '32',
  '7': '32',
}

const INLINE_FORMAT_SELECTORS: Record<string, string> = {
  bold: 'b,strong',
  italic: 'i,em',
  underline: 'u',
  strikeThrough: 's,strike,del',
}

function getInlineStyle(element: HTMLElement, property: InlineStyleProperty): string {
  return (element.style[property] || '').trim()
}

function setInlineStyle(element: HTMLElement, property: InlineStyleProperty, value: string) {
  if (property === 'fontSize') element.style.fontSize = value
  else if (property === 'fontFamily') element.style.fontFamily = value
  else if (property === 'color') element.style.color = value
  else element.style.backgroundColor = value
}

function removeInlineStyle(element: HTMLElement, property: InlineStyleProperty) {
  if (property === 'fontSize') element.style.fontSize = ''
  else if (property === 'fontFamily') element.style.fontFamily = ''
  else if (property === 'color') element.style.color = ''
  else element.style.backgroundColor = ''
  if (!(element.getAttribute('style') || '').trim()) element.removeAttribute('style')
}

function hasMeaningfulInlineAttributes(element: HTMLElement): boolean {
  return Array.from(element.attributes).some(
    (attribute) => attribute.name !== SENTINEL_ATTR && !(attribute.name === 'style' && !attribute.value.trim()),
  )
}

function createSentinelSpan(property?: InlineStyleProperty, value?: string): HTMLSpanElement {
  const span = document.createElement('span')
  span.setAttribute(SENTINEL_ATTR, '1')
  if (property && value) setInlineStyle(span, property, value)
  span.appendChild(document.createTextNode(ZERO_WIDTH_SPACE))
  return span
}

function isPendingSentinel(span: HTMLElement): boolean {
  if (!span.hasAttribute(SENTINEL_ATTR)) return false
  const visibleText = (span.textContent || '').split(ZERO_WIDTH_SPACE).join('')
  return visibleText.length === 0 && !span.querySelector('br,img,hr')
}

function findPendingSentinelAtCaret(range: Range, stopAt?: HTMLElement | null): HTMLSpanElement | null {
  const editor = editorRef.value
  if (!editor) return null
  let element: HTMLElement | null =
    range.startContainer.nodeType === Node.ELEMENT_NODE
      ? (range.startContainer as HTMLElement)
      : range.startContainer.parentElement
  while (element && element !== editor) {
    if (element.hasAttribute(SENTINEL_ATTR) && isPendingSentinel(element)) return element as HTMLSpanElement
    if (stopAt && element === stopAt) break
    element = element.parentElement
  }
  return null
}

function placeCaretInSentinel(sentinel: HTMLElement, offset?: number) {
  const selection = window.getSelection()
  if (!selection) return
  const range = document.createRange()
  const text = sentinel.firstChild
  if (text && text.nodeType === Node.TEXT_NODE) {
    // 关键：折叠光标放在零宽占位符“之后”。Chromium/Edge 的 IME/insertText 在位于文本流中间的
    // 空 span（只有 ZWSP）开头输入时会把文字塞进前一个文本节点/span，放在 ZWSP 之后才会稳定进入本 span。
    const target = offset === undefined ? (text as Text).length : Math.min(offset, (text as Text).length)
    range.setStart(text, target)
  } else range.setStart(sentinel, 0)
  range.collapse(true)
  selection.removeAllRanges()
  selection.addRange(range)
}

function setCollapsedCaret(node: Node, offset: number) {
  const selection = window.getSelection()
  if (!selection) return
  const range = document.createRange()
  range.setStart(node, Math.max(0, Math.min(offset, node.nodeType === Node.TEXT_NODE ? (node as Text).length : node.childNodes.length)))
  range.collapse(true)
  selection.removeAllRanges()
  selection.addRange(range)
}

function unwrapElement(element: HTMLElement) {
  const parent = element.parentNode
  if (!parent) return
  const fragment = document.createDocumentFragment()
  while (element.firstChild) fragment.appendChild(element.firstChild)
  parent.replaceChild(fragment, element)
}

function stripZeroWidthFromTextNode(node: Text) {
  const data = node.data
  if (!data.includes(ZERO_WIDTH_SPACE)) return
  const selection = window.getSelection()
  const anchorNode = selection?.anchorNode || null
  const focusNode = selection?.focusNode || null
  const anchorOffset = selection?.anchorOffset ?? 0
  const focusOffset = selection?.focusOffset ?? 0
  const zerosBefore = (offset: number) => data.slice(0, offset).split(ZERO_WIDTH_SPACE).length - 1
  const cleaned = data.split(ZERO_WIDTH_SPACE).join('')
  node.data = cleaned
  if (!selection || !anchorNode || !focusNode) return
  const nextAnchor = anchorNode === node ? Math.max(0, Math.min(cleaned.length, anchorOffset - zerosBefore(anchorOffset))) : anchorOffset
  const nextFocus = focusNode === node ? Math.max(0, Math.min(cleaned.length, focusOffset - zerosBefore(focusOffset))) : focusOffset
  try {
    const range = document.createRange()
    // 光标位于哨兵零宽字符之前时偏移不变；若浏览器把光标放到其后，这里同步左移。
    range.setStart(anchorNode, nextAnchor)
    range.setEnd(focusNode, nextFocus)
    selection.removeAllRanges()
    selection.addRange(range)
  } catch {
    // 选区因 DOM 清理暂时失效时交给下一次点击/输入重新建立。
  }
}

/**
 * 清理哨兵 span：
 * - 正常输入后：删掉零宽占位符，保留带格式的 span；无样式的纯哨兵展开为普通文本节点；
 * - 仍在等待输入的空哨兵原样保留；
 * - force=true（读取草稿/提交前）时连空哨兵也一并移除，保证 body_html/body_text 不含占位符。
 */
function cleanupSentinelSpans(force = false) {
  const editor = editorRef.value
  if (!editor) return
  const spans = Array.from(editor.querySelectorAll<HTMLElement>(SENTINEL_SELECTOR))
  for (const span of spans) {
    if (!span.isConnected) continue
    const hasUserContent =
      (span.textContent || '').split(ZERO_WIDTH_SPACE).join('').length > 0 || Boolean(span.querySelector('br,img,hr'))
    if (!hasUserContent && !force) continue
    const walker = document.createTreeWalker(span, NodeFilter.SHOW_TEXT)
    let textNode = walker.nextNode() as Text | null
    while (textNode) {
      stripZeroWidthFromTextNode(textNode)
      textNode = walker.nextNode() as Text | null
    }
    span.removeAttribute(SENTINEL_ATTR)
    const stillHasContent =
      (span.textContent || '').split(ZERO_WIDTH_SPACE).join('').length > 0 || Boolean(span.querySelector('br,img,hr'))
    if (!stillHasContent) {
      span.remove()
      continue
    }
    const hasStyle = Boolean((span.getAttribute('style') || '').trim())
    if (!hasStyle) {
      // unwrap 会把文本节点移出 span，浏览器会把选区重置到父节点开头；先记下已修正的端点，移完再恢复。
      const activeSelection = window.getSelection()
      const anchorNode = activeSelection?.anchorNode || null
      const focusNode = activeSelection?.focusNode || null
      const anchorOffset = activeSelection?.anchorOffset ?? 0
      const focusOffset = activeSelection?.focusOffset ?? 0
      unwrapElement(span)
      if (activeSelection && anchorNode && focusNode && anchorNode.isConnected && focusNode.isConnected) {
        try {
          const restored = document.createRange()
          restored.setStart(anchorNode, anchorOffset)
          restored.setEnd(focusNode, focusOffset)
          activeSelection.removeAllRanges()
          activeSelection.addRange(restored)
        } catch {
          // 选区端点不在已移动的文本节点上时无需恢复。
        }
      }
    }
  }
}

/** 光标离开某个尚未输入内容的哨兵时移除它，避免正文留下空占位节点。 */
function removeAbandonedSentinels() {
  const editor = editorRef.value
  if (!editor) return
  const selection = selectionInsideEditor()
  const anchor = selection?.anchorNode || null
  for (const span of Array.from(editor.querySelectorAll<HTMLElement>(SENTINEL_SELECTOR))) {
    if (!isPendingSentinel(span)) continue
    if (anchor && (anchor === span || span.contains(anchor))) continue
    span.remove()
  }
}

/** 把浏览器遗留/撤销恢复的 <font size|face|color> 归一成 span inline style。 */
function normalizeLegacyFontTags() {
  const editor = editorRef.value
  if (!editor) return
  const fonts = Array.from(editor.querySelectorAll<HTMLElement>('font'))
  if (fonts.length === 0) return
  for (const font of fonts) {
    if (!font.isConnected) continue
    const span = document.createElement('span')
    let styled = false
    const size = (font.getAttribute('size') || '').trim()
    const pixels = MARKER_TO_FONT_SIZE[size]
    if (pixels) {
      span.style.fontSize = `${pixels}px`
      styled = true
    }
    const face = (font.getAttribute('face') || '').trim()
    if (face) {
      span.style.fontFamily = face
      styled = true
    }
    const color = (font.getAttribute('color') || '').trim()
    if (color) {
      span.style.color = color
      styled = true
    }
    while (font.firstChild) span.appendChild(font.firstChild)
    if (styled) {
      if (font.hasAttribute(SENTINEL_ATTR)) span.setAttribute(SENTINEL_ATTR, font.getAttribute(SENTINEL_ATTR) || '1')
      font.replaceWith(span)
    } else {
      unwrapElement(font)
    }
  }
}

function insertNodeAtCollapsedRange(range: Range, node: Node) {
  // 空段落里的占位 <br> 会和新插入的哨兵形成额外空行，插入前先移除它。
  const editor = editorRef.value
  let block: HTMLElement | null =
    range.startContainer.nodeType === Node.ELEMENT_NODE
      ? (range.startContainer as HTMLElement)
      : range.startContainer.parentElement
  while (block && block !== editor && !/^(DIV|P|LI|H[1-6]|BLOCKQUOTE|PRE)$/.test(block.tagName)) {
    block = block.parentElement
  }
  if (block && block !== editor && block.childNodes.length === 1 && block.firstChild?.nodeName === 'BR') {
    block.removeChild(block.firstChild as Node)
    const fresh = document.createRange()
    fresh.setStart(block, 0)
    fresh.collapse(true)
    fresh.insertNode(node)
    return
  }
  range.insertNode(node)
}

function rangeIsAtBoundary(range: Range, element: HTMLElement, atEnd: boolean): boolean {
  const probe = document.createRange()
  try {
    if (atEnd) {
      probe.setStart(range.endContainer, range.endOffset)
      probe.setEnd(element, element.childNodes.length)
    } else {
      probe.setStart(element, 0)
      probe.setEnd(range.startContainer, range.startOffset)
    }
    return probe.toString() === ''
  } catch {
    return false
  }
}

/**
 * 折叠光标下设置/重设字号、字体族、前景色或高亮：
 * - 先脱离带同一 CSS 属性的旧祖先（末尾/开头移出，中间拆分），旧文字格式保持不变；
 * - 在光标处插入带样式的零宽哨兵 span，让“先选格式、后输入”真正落在该 span 内；
 * - 选择“默认”时只移除后续输入的该属性，不把已有 24px/宋体旧文字降级。
 */
function applyCollapsedStyle(property: InlineStyleProperty, value: string | null) {
  const editor = editorRef.value
  if (!editor) return
  normalizeLegacyFontTags()
  const selection = restoreSelection()
  if (!selection || selection.rangeCount === 0) return
  const range = selection.getRangeAt(0)
  if (!range.collapsed) return

  // 连续调整多个属性（或刚选好格式又改主意）时，直接更新光标所在的空哨兵，不产生嵌套空节点。
  const activeSentinel = findPendingSentinelAtCaret(range)
  if (activeSentinel) {
    if (value === null) removeInlineStyle(activeSentinel, property)
    else setInlineStyle(activeSentinel, property, value)
    if (hasMeaningfulInlineAttributes(activeSentinel)) {
      placeCaretInSentinel(activeSentinel)
    } else {
      const parent = activeSentinel.parentNode
      if (parent) {
        const index = Array.prototype.indexOf.call(parent.childNodes, activeSentinel)
        activeSentinel.remove()
        setCollapsedCaret(parent, Math.min(index, parent.childNodes.length))
      }
    }
    return
  }

  let caretElement: HTMLElement | null =
    range.startContainer.nodeType === Node.ELEMENT_NODE
      ? (range.startContainer as HTMLElement)
      : range.startContainer.parentElement

  // 找到离编辑器最近（最外层）的、带该 inline 属性的祖先。
  let formatAncestor: HTMLElement | null = null
  let cursor: HTMLElement | null = caretElement
  while (cursor && cursor !== editor) {
    if (getInlineStyle(cursor, property)) formatAncestor = cursor
    cursor = cursor.parentElement
  }

  if (!formatAncestor) {
    if (value === null) return
    const sentinel = createSentinelSpan(property, value)
    insertNodeAtCollapsedRange(range, sentinel)
    placeCaretInSentinel(sentinel)
    return
  }

  const parent = formatAncestor.parentNode
  if (!parent) return
  const sentinel = createSentinelSpan(property, value ?? undefined)

  // 保留被拆出祖先内部的其它格式（例如 <i>、颜色 span），只移除目标属性。
  const path: HTMLElement[] = []
  let pathCursor: HTMLElement | null = caretElement
  while (pathCursor && pathCursor !== formatAncestor && formatAncestor.contains(pathCursor)) {
    path.push(pathCursor)
    pathCursor = pathCursor.parentElement
  }
  let node: Node = sentinel
  for (const element of path) {
    const clone = element.cloneNode(false) as HTMLElement
    clone.removeAttribute(SENTINEL_ATTR)
    removeInlineStyle(clone, property)
    clone.appendChild(node)
    node = clone
  }
  const outerClone = formatAncestor.cloneNode(false) as HTMLElement
  outerClone.removeAttribute(SENTINEL_ATTR)
  removeInlineStyle(outerClone, property)
  let root: HTMLElement
  if (hasMeaningfulInlineAttributes(outerClone)) {
    outerClone.appendChild(node)
    root = outerClone
  } else {
    root = node as HTMLElement
  }

  const atStart = rangeIsAtBoundary(range, formatAncestor, false)
  const atEnd = rangeIsAtBoundary(range, formatAncestor, true)
  if (atStart && atEnd && (formatAncestor.textContent || '').split(ZERO_WIDTH_SPACE).join('').length === 0) {
    parent.insertBefore(root, formatAncestor)
    formatAncestor.remove()
  } else if (atStart) {
    parent.insertBefore(root, formatAncestor)
  } else if (atEnd) {
    parent.insertBefore(root, formatAncestor.nextSibling)
  } else {
    const leftRange = document.createRange()
    leftRange.setStart(formatAncestor, 0)
    leftRange.setEnd(range.startContainer, range.startOffset)
    const leftContents = leftRange.extractContents()
    const leftClone = formatAncestor.cloneNode(false) as HTMLElement
    leftClone.removeAttribute(SENTINEL_ATTR)
    leftClone.appendChild(leftContents)
    parent.insertBefore(leftClone, formatAncestor)
    parent.insertBefore(root, formatAncestor)
  }
  placeCaretInSentinel(sentinel)
}

/**
 * 折叠光标从 active inline 格式（B/I/U/S）关闭后，显式把光标移出格式祖先：
 * 末尾/开头插到祖先外；中间拆分祖先并把光标放在左右两段之间；
 * 用无样式哨兵承载后续输入，同时克隆祖先内部其它格式（例如粗体里的斜体）。
 */
function exitInlineFormatAtCaret(command: string) {
  const selector = INLINE_FORMAT_SELECTORS[command]
  const editor = editorRef.value
  if (!selector || !editor) return
  const selection = selectionInsideEditor()
  if (!selection || selection.rangeCount === 0) return
  const range = selection.getRangeAt(0)
  if (!range.collapsed) return
  const formatAncestor = closestInEditor(range.startContainer, selector)
  if (!formatAncestor || formatAncestor === editor) return
  const parent = formatAncestor.parentNode
  if (!parent) return

  const activeSentinel = findPendingSentinelAtCaret(range, formatAncestor)
  const sentinel = createSentinelSpan()
  if (activeSentinel) {
    const inheritedStyle = activeSentinel.getAttribute('style')
    if (inheritedStyle && inheritedStyle.trim()) sentinel.setAttribute('style', inheritedStyle)
  }

  let caretElement: HTMLElement | null = activeSentinel
  if (!caretElement) {
    caretElement =
      range.startContainer.nodeType === Node.ELEMENT_NODE
        ? (range.startContainer as HTMLElement)
        : range.startContainer.parentElement
  }
  const path: HTMLElement[] = []
  let pathCursor: HTMLElement | null = caretElement
  while (pathCursor && pathCursor !== formatAncestor && formatAncestor.contains(pathCursor)) {
    if (pathCursor !== activeSentinel) path.push(pathCursor)
    pathCursor = pathCursor.parentElement
  }
  let node: Node = sentinel
  for (const element of path) {
    const clone = element.cloneNode(false) as HTMLElement
    clone.removeAttribute(SENTINEL_ATTR)
    clone.appendChild(node)
    node = clone
  }
  const root = node as HTMLElement

  const atStart = rangeIsAtBoundary(range, formatAncestor, false)
  const atEnd = rangeIsAtBoundary(range, formatAncestor, true)
  const emptyFormat =
    (formatAncestor.textContent || '').split(ZERO_WIDTH_SPACE).join('').length === 0 &&
    !formatAncestor.querySelector('img,hr')
  if (emptyFormat) {
    parent.insertBefore(root, formatAncestor)
    formatAncestor.remove()
  } else if (atStart && !atEnd) {
    parent.insertBefore(root, formatAncestor)
  } else if (atEnd) {
    parent.insertBefore(root, formatAncestor.nextSibling)
  } else {
    const leftRange = document.createRange()
    leftRange.setStart(formatAncestor, 0)
    leftRange.setEnd(range.startContainer, range.startOffset)
    const leftContents = leftRange.extractContents()
    const leftClone = formatAncestor.cloneNode(false) as HTMLElement
    leftClone.removeAttribute(SENTINEL_ATTR)
    leftClone.appendChild(leftContents)
    parent.insertBefore(leftClone, formatAncestor)
    parent.insertBefore(root, formatAncestor)
  }
  if (activeSentinel && activeSentinel.isConnected) activeSentinel.remove()
  placeCaretInSentinel(sentinel)
}

function normalizeBlockName(raw: string): string {
  const value = raw.toLowerCase().replace(/[<>]/g, '').trim()
  if (!value || value === 'div' || value === 'p') return 'p'
  return BLOCK_FORMAT_OPTIONS.some((option) => option.value === value) ? value : 'p'
}

function syncToolbarState() {
  const editor = editorRef.value
  if (!editor) return
  const selection = selectionInsideEditor()
  if (!selection) {
    inLink.value = false
    return
  }
  const collapsed = selection.rangeCount > 0 && selection.getRangeAt(0).collapsed
  for (const command of SIMPLE_COMMANDS) {
    const inlineSelector = INLINE_FORMAT_SELECTORS[command]
    // 折叠光标时 B/I/U/S 的 active 状态以光标实际所在的语义标签为准（与后续输入去向一致）；
    // 有选区时仍用 queryCommandState 反映混合选择状态。
    activeStates[command] =
      collapsed && inlineSelector
        ? Boolean(closestInEditor(selection.anchorNode, inlineSelector) || closestInEditor(selection.focusNode, inlineSelector))
        : queryState(command)
  }
  blockValue.value = normalizeBlockName(queryValue('formatBlock'))

  const anchorElement =
    selection.anchorNode?.nodeType === Node.ELEMENT_NODE
      ? (selection.anchorNode as HTMLElement)
      : selection.anchorNode?.parentElement || null

  let detectedSize = 'default'
  let detectedFamily = ''
  let cursor: HTMLElement | null = anchorElement
  while (cursor && cursor !== editor) {
    const inlineSize = cursor.style?.fontSize || ''
    if (inlineSize.endsWith('px')) {
      const pixels = inlineSize.replace(/px$/i, '').trim()
      if ((EDITOR_FONT_SIZES as readonly number[]).includes(Number(pixels))) {
        detectedSize = pixels
        break
      }
    }
    cursor = cursor.parentElement
  }
  fontSizeValue.value = detectedSize

  let familyCursor: HTMLElement | null = anchorElement
  while (familyCursor && familyCursor !== editor) {
    const inlineFamily = familyCursor.style?.fontFamily || ''
    if (inlineFamily) {
      const normalized = inlineFamily.replace(/['"]/g, '').replace(/\s+/g, ' ').toLowerCase()
      const match = FONT_FAMILY_OPTIONS.find(
        (option) =>
          option.value &&
          option.value.replace(/['"]/g, '').replace(/\s+/g, ' ').toLowerCase() === normalized,
      )
      if (match) {
        detectedFamily = match.value
        break
      }
    }
    familyCursor = familyCursor.parentElement
  }
  fontFamilyValue.value = detectedFamily
  inLink.value = Boolean(closestInEditor(selection.anchorNode, 'a') || closestInEditor(selection.focusNode, 'a'))
}

function afterMutation() {
  saveSelection()
  syncToolbarState()
}

function onDocumentSelectionChange() {
  if (selectionInsideEditor()) {
    removeAbandonedSentinels()
    saveSelection()
    syncToolbarState()
  }
}

function onEditorInput(event?: Event) {
  if (props.sending) return
  // IME 组合输入期间不要移动/改写文本节点，等 compositionend 后再清理哨兵，避免打断中文输入。
  if (isComposing || (event as InputEvent | undefined)?.isComposing) {
    afterMutation()
    return
  }
  cleanupSentinelSpans(false)
  normalizeLegacyFontTags()
  afterMutation()
}

function onCompositionStart() {
  isComposing = true
}

function onCompositionEnd() {
  isComposing = false
  cleanupSentinelSpans(false)
  normalizeLegacyFontTags()
  afterMutation()
}

function onEditorKeyup() {
  removeAbandonedSentinels()
  afterMutation()
}

function onEditorMouseup() {
  removeAbandonedSentinels()
  afterMutation()
}

/**
 * 把浏览器 execCommand 生成的 <font> 标记替换为等价的 inline style <span>，
 * 这样后端白名单清洗和阅读端都能保留字号/字体/颜色。
 */
function replaceGeneratedFonts(
  selector: string,
  apply: (span: HTMLSpanElement, font: HTMLElement) => void,
) {
  const editor = editorRef.value
  if (!editor) return
  const fonts = Array.from(editor.querySelectorAll<HTMLElement>(selector))
  let lastSpan: HTMLSpanElement | null = null
  for (const font of fonts) {
    const span = document.createElement('span')
    apply(span, font)
    while (font.firstChild) span.appendChild(font.firstChild)
    font.replaceWith(span)
    lastSpan = span
  }
  // 节点替换后浏览器可能把选区丢到父级块上；只要光标不在被替换的样式片段里，
  // 就把它放到最后一个片段的末尾，保证后续输入沿用刚选的字号/字体且工具栏状态正确。
  const selection = window.getSelection()
  if (lastSpan && selection) {
    const anchor = selection.anchorNode
    const insideReplaced = Boolean(anchor && (anchor === lastSpan || lastSpan.contains(anchor)))
    if (!insideReplaced) {
      const range = document.createRange()
      range.selectNodeContents(lastSpan)
      range.collapse(false)
      selection.removeAllRanges()
      selection.addRange(range)
    }
  }
}

const INLINE_FORMAT_TAGS: Record<string, string> = {
  bold: 'b',
  italic: 'i',
  underline: 'u',
  strikeThrough: 'strike',
}

function inlineFormatActiveAtCaret(selector: string): boolean {
  const selection = selectionInsideEditor()
  if (!selection || selection.rangeCount === 0) return false
  const range = selection.getRangeAt(0)
  if (!range.collapsed) return false
  return Boolean(closestInEditor(range.startContainer, selector))
}

/**
 * 折叠光标开启 inline 格式：显式插入 <b>/<i>/<u>/<strike> 包裹的无样式哨兵，
 * 不再依赖 execCommand 的 pending typing style。输入后哨兵被清理，只留下语义标签和文字。
 */
function enterInlineFormatAtCaret(command: string) {
  const tag = INLINE_FORMAT_TAGS[command]
  const editor = editorRef.value
  if (!tag || !editor) return
  const selection = selectionInsideEditor()
  if (!selection || selection.rangeCount === 0) return
  const range = selection.getRangeAt(0)
  if (!range.collapsed) return
  const sentinel = createSentinelSpan()
  const wrapper = document.createElement(tag)
  wrapper.appendChild(sentinel)
  insertNodeAtCollapsedRange(range, wrapper)
  placeCaretInSentinel(sentinel)
}

function runCommand(command: string, value?: string) {
  if (props.sending) return
  closePanels()
  const selection = restoreSelection()
  const range = selection && selection.rangeCount > 0 ? selection.getRangeAt(0) : null
  const inlineSelector = INLINE_FORMAT_SELECTORS[command]
  if (inlineSelector && range) {
    if (range.collapsed) {
      // 折叠光标的 B/I/U/S 完全由 DOM 语义标签承载：开启时插入带哨兵的格式标签，
      // 关闭时显式移出/拆分旧标签，避免 execCommand 关闭后光标仍留在旧格式内继续继承样式。
      if (closestInEditor(range.startContainer, inlineSelector)) exitInlineFormatAtCaret(command)
      else enterInlineFormatAtCaret(command)
    } else {
      // 有文字选区时仍用 execCommand，保留浏览器原生拆分/撤销行为。
      exec(command, value)
    }
    afterMutation()
    return
  }
  exec(command, value)
  if (command.startsWith('justify')) normalizeAlignAttributes()
  afterMutation()
}

function normalizeAlignAttributes() {
  const editor = editorRef.value
  if (!editor) return
  for (const element of Array.from(editor.querySelectorAll<HTMLElement>('[align]'))) {
    const align = (element.getAttribute('align') || '').toLowerCase()
    if (['left', 'center', 'right', 'justify'].includes(align)) element.style.textAlign = align
    element.removeAttribute('align')
  }
}

function applyBlockFormat(tag: string) {
  if (props.sending) return
  closePanels()
  restoreSelection()
  exec('formatBlock', `<${tag}>`)
  blockValue.value = tag
  afterMutation()
}

function onBlockChange(event: Event) {
  applyBlockFormat((event.target as HTMLSelectElement).value)
}

function applyFontFamily(value: string) {
  if (props.sending) return
  closePanels()
  normalizeLegacyFontTags()
  const selection = restoreSelection()
  if (selection && selection.rangeCount > 0) {
    const range = selection.getRangeAt(0)
    if (range.collapsed) {
      // 选择“默认”只让后续输入回到默认字体，旧宋体/自定义字体文字保持不变。
      applyCollapsedStyle('fontFamily', value || null)
    } else {
      const family = value || DEFAULT_EDITOR_FONT_FAMILY
      exec('fontName', family)
      replaceGeneratedFonts('font[face]', (span, font) => {
        span.style.fontFamily = font.getAttribute('face') || family
      })
    }
  }
  afterMutation()
}

function onFontFamilyChange(event: Event) {
  applyFontFamily((event.target as HTMLSelectElement).value)
}

function applyFontSize(value: string) {
  if (props.sending) return
  closePanels()
  normalizeLegacyFontTags()
  const selection = restoreSelection()
  if (selection && selection.rangeCount > 0) {
    const range = selection.getRangeAt(0)
    if (range.collapsed) {
      // 折叠光标：插入真正的带样式 span 哨兵；选择“默认”则仅退出旧字号 span，不修改旧文字。
      applyCollapsedStyle('fontSize', value === 'default' ? null : `${value}px`)
    } else {
      const pixels = value === 'default' ? '16' : value
      const marker = FONT_SIZE_MARKERS[pixels] || '3'
      exec('styleWithCSS', false)
      exec('fontSize', marker)
      replaceGeneratedFonts(`font[size="${marker}"]`, (span) => {
        span.style.fontSize = `${pixels}px`
      })
    }
  }
  afterMutation()
}

function onFontSizeChange(event: Event) {
  applyFontSize((event.target as HTMLSelectElement).value)
}

function applyColor(command: 'foreColor' | 'hiliteColor', color: string) {
  if (props.sending) return
  closePanels()
  normalizeLegacyFontTags()
  const selection = restoreSelection()
  if (selection && selection.rangeCount > 0) {
    const range = selection.getRangeAt(0)
    const property: InlineStyleProperty = command === 'foreColor' ? 'color' : 'backgroundColor'
    if (range.collapsed) {
      applyCollapsedStyle(property, color)
    } else {
      exec('styleWithCSS', true)
      exec(command, color)
      exec('styleWithCSS', false)
      // 仅转换本次命令可能生成的 <font color>；绝不再遍历历史节点，避免把旧前景色误改为背景色。
      if (command === 'foreColor') {
        replaceGeneratedFonts('font[color]', (span, font) => {
          span.style.color = font.getAttribute('color') || color
        })
      } else {
        replaceGeneratedFonts('font[color]', (span, font) => {
          span.style.backgroundColor = font.getAttribute('color') || color
        })
      }
    }
  }
  afterMutation()
}

function onTextColorInput(event: Event) {
  const value = (event.target as HTMLInputElement).value
  textColor.value = value
  applyColor('foreColor', value)
}

function onHighlightColorInput(event: Event) {
  const value = (event.target as HTMLInputElement).value
  highlightColor.value = value
  applyColor('hiliteColor', value)
}

function clearFormatting() {
  if (props.sending) return
  closePanels()
  restoreSelection()
  exec('removeFormat')
  if (normalizeBlockName(queryValue('formatBlock')) !== 'p') exec('formatBlock', '<p>')
  afterMutation()
}

/* ------------------------------------------------------------------ */
/* 链接 popover / Emoji 面板                                           */
/* ------------------------------------------------------------------ */

const linkPanelOpen = ref(false)
const linkText = ref('')
const linkUrl = ref('')
const linkError = ref('')
const linkTextInputRef = ref<InstanceType<typeof NInput> | null>(null)
const linkUrlInputRef = ref<InstanceType<typeof NInput> | null>(null)
const emojiPanelOpen = ref(false)

function closeLinkPanel() {
  linkPanelOpen.value = false
  linkError.value = ''
}

function closeEmojiPanel() {
  emojiPanelOpen.value = false
}

function closePanels() {
  if (linkPanelOpen.value) closeLinkPanel()
  if (emojiPanelOpen.value) closeEmojiPanel()
}

function toggleLinkPanel() {
  if (props.sending) return
  if (linkPanelOpen.value) {
    closeLinkPanel()
    return
  }
  closeEmojiPanel()
  saveSelection()
  const range = currentRange()
  const existing = range ? findAnchorForRange(range) : null
  const selectedText = range && !range.collapsed ? range.toString() : ''
  linkText.value = existing ? existing.textContent || '' : selectedText
  linkUrl.value = existing ? existing.getAttribute('href') || '' : ''
  linkError.value = ''
  linkPanelOpen.value = true
  inLink.value = Boolean(existing)
  nextTick(() => {
    if (!linkText.value) focusControl(linkTextInputRef.value)
    else focusControl(linkUrlInputRef.value)
  })
}

function cancelLinkPanel() {
  closeLinkPanel()
  restoreSelection()
}

function escapeHtmlText(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function confirmLink() {
  if (props.sending) return
  const hrefResult = buildLinkHref(linkUrl.value)
  if (!hrefResult.ok) {
    linkError.value = hrefResult.error
    return
  }
  restoreSelection()
  const range = currentRange()
  const editor = editorRef.value
  if (!range || !editor) {
    linkError.value = '请先在正文中定位光标或选中文字'
    return
  }
  const existing = findAnchorForRange(range)
  const displayText = linkText.value.trim() || hrefResult.href
  const selection = window.getSelection()
  if (existing) {
    existing.setAttribute('href', hrefResult.href)
    existing.textContent = displayText
    if (selection) {
      const after = document.createRange()
      after.selectNodeContents(existing)
      after.collapse(false)
      selection.removeAllRanges()
      selection.addRange(after)
    }
  } else {
    const html = `<a href="${escapeHtmlText(hrefResult.href)}">${escapeHtmlText(displayText)}</a>`
    const inserted = exec('insertHTML', html)
    if (!inserted && selection) {
      range.deleteContents()
      const anchor = document.createElement('a')
      anchor.setAttribute('href', hrefResult.href)
      anchor.textContent = displayText
      range.insertNode(anchor)
      const after = document.createRange()
      after.setStartAfter(anchor)
      after.collapse(true)
      selection.removeAllRanges()
      selection.addRange(after)
    }
  }
  closeLinkPanel()
  afterMutation()
}

function removeLink() {
  if (props.sending) return
  closeLinkPanel()
  restoreSelection()
  const range = currentRange()
  if (!range) return
  const anchor = findAnchorForRange(range)
  if (anchor) {
    const selection = window.getSelection()
    if (selection) {
      const linkRange = document.createRange()
      linkRange.selectNodeContents(anchor)
      selection.removeAllRanges()
      selection.addRange(linkRange)
    }
  }
  const unlinked = exec('unlink')
  if (!unlinked && anchor) {
    // 少数环境不提供 execCommand('unlink')：退化为把链接节点展开为普通文本，效果等同于移除链接。
    const parent = anchor.parentNode
    if (parent) {
      const fragment = document.createDocumentFragment()
      while (anchor.firstChild) fragment.appendChild(anchor.firstChild)
      parent.replaceChild(fragment, anchor)
    }
  }
  afterMutation()
}

function onLinkKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter') {
    event.preventDefault()
    event.stopPropagation()
    confirmLink()
  } else if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    cancelLinkPanel()
  }
}

function toggleEmojiPanel() {
  if (props.sending) return
  if (emojiPanelOpen.value) {
    closeEmojiPanel()
    return
  }
  closeLinkPanel()
  saveSelection()
  emojiPanelOpen.value = true
}

function insertPlainText(text: string) {
  restoreSelection()
  const lines = text.replace(/\r\n?/g, '\n').split('\n')
  if (typeof document.execCommand === 'function') {
    let nativeOk = exec('insertText', lines[0])
    for (let index = 1; nativeOk && index < lines.length; index += 1) {
      nativeOk = exec('insertLineBreak') && (lines[index] === '' || exec('insertText', lines[index]))
    }
    if (nativeOk) return
    // 某一步失败时把选区放回原处，用 DOM 退化方案一次性插入纯文本（<br> 保留换行）。
    restoreSelection()
  }
  const selection = window.getSelection()
  if (!selection || selection.rangeCount === 0) return
  const range = selection.getRangeAt(0)
  if (!editorRef.value?.contains(range.commonAncestorContainer)) return
  range.deleteContents()
  const fragment = document.createDocumentFragment()
  lines.forEach((line, index) => {
    if (index > 0) fragment.appendChild(document.createElement('br'))
    if (line) fragment.appendChild(document.createTextNode(line))
  })
  const last = fragment.lastChild
  if (!last) return
  range.insertNode(fragment)
  const after = document.createRange()
  after.setStartAfter(last)
  after.collapse(true)
  selection.removeAllRanges()
  selection.addRange(after)
}

function insertEmoji(emoji: string) {
  if (props.sending) return
  insertPlainText(emoji)
  closeEmojiPanel()
  afterMutation()
}

function onEditorKeydown(event: KeyboardEvent) {
  if (!event.isComposing && (event.ctrlKey || event.metaKey) && !event.altKey) {
    const shortcut = ({ b: 'bold', i: 'italic', u: 'underline' } as Record<string, string>)[event.key.toLowerCase()]
    if (shortcut) {
      // 与工具栏共用同一套 DOM 折叠格式逻辑，避免原生 Ctrl+B/I/U 的 pending 状态与工具栏不一致。
      event.preventDefault()
      runCommand(shortcut)
      return
    }
  }
  if (event.key === 'Escape' && (linkPanelOpen.value || emojiPanelOpen.value)) {
    event.preventDefault()
    event.stopPropagation()
    closePanels()
  }
}

function onDocumentPointerDown(event: Event) {
  const target = event.target as HTMLElement | null
  if (!target || typeof target.closest !== 'function') return
  if (
    linkPanelOpen.value &&
    !target.closest('.link-popover') &&
    !target.closest('[data-panel-toggle="link"]')
  ) {
    closeLinkPanel()
  }
  if (
    emojiPanelOpen.value &&
    !target.closest('.emoji-popover') &&
    !target.closest('[data-panel-toggle="emoji"]')
  ) {
    closeEmojiPanel()
  }
}

function onPaste(event: ClipboardEvent) {
  if (props.sending) {
    event.preventDefault()
    return
  }
  const clipboard = event.clipboardData
  if (!clipboard) return
  event.preventDefault()
  const files = Array.from(clipboard.files || [])
  if (files.length > 0) {
    void addFiles(files)
    return
  }
  let text = clipboard.getData('text/plain')
  if (!text) {
    const html = clipboard.getData('text/html')
    if (html) {
      // DOMParser 生成惰性文档，不加载资源、不执行脚本；这里只取纯文本再插入。
      const parsed = new DOMParser().parseFromString(html, 'text/html')
      text = parsed.body.textContent || ''
    }
  }
  if (text) {
    insertPlainText(text)
    afterMutation()
  }
}

/* ------------------------------------------------------------------ */
/* 附件：校验、读取 Base64、展示                                         */
/* ------------------------------------------------------------------ */

let attachmentSequence = 0

function nextAttachmentUid(): string {
  attachmentSequence += 1
  return `attachment-${Date.now().toString(36)}-${attachmentSequence}`
}

async function addFiles(files: File[]) {
  if (props.sending || files.length === 0) return
  const plan = planAttachmentAddition(
    attachments.value.map((item) => item.size),
    files.map((file) => ({ name: file.name, size: file.size })),
    { maxAttachments: effectiveMaxAttachments.value, maxTotalBytes: effectiveMaxTotalBytes.value },
  )
  for (const warning of plan.warnings) message.warning(warning)
  if (plan.accepted.length === 0) return

  const added: ComposerAttachment[] = plan.accepted.map((index) => {
    const file = files[index]
    return {
      uid: nextAttachmentUid(),
      filename: file.name || '未命名附件',
      contentType: file.type || 'application/octet-stream',
      size: file.size,
      file,
      dataBase64: '',
      reading: true,
    }
  })
  attachments.value.push(...added)

  await Promise.all(
    added.map(async (item) => {
      try {
        const base64 = await fileToBase64(item.file)
        const target = attachments.value.find((entry) => entry.uid === item.uid)
        if (!target) return
        target.dataBase64 = base64
        target.reading = false
      } catch {
        const exists = attachments.value.some((entry) => entry.uid === item.uid)
        if (!exists) return
        attachments.value = attachments.value.filter((entry) => entry.uid !== item.uid)
        message.error(`读取附件「${item.filename}」失败，请重新选择`)
      }
    }),
  )
}

function openFilePicker() {
  if (props.sending) return
  closePanels()
  fileInputRef.value?.click()
}

function onFilesSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const files = Array.from(input.files || [])
  void addFiles(files)
  // 允许用户移除后再次选择同一个文件。
  input.value = ''
}

function removeAttachment(uid: string) {
  if (props.sending) return
  attachments.value = attachments.value.filter((item) => item.uid !== uid)
}

function onDragOver() {
  if (props.sending) return
  dragActive.value = true
}

function onDragLeave(event: DragEvent) {
  const current = event.currentTarget as HTMLElement | null
  const related = event.relatedTarget as Node | null
  if (!current || !related || !current.contains(related)) dragActive.value = false
}

function onDropFiles(event: DragEvent) {
  dragActive.value = false
  if (props.sending) return
  const files = Array.from(event.dataTransfer?.files || [])
  if (files.length > 0) void addFiles(files)
}

/* ------------------------------------------------------------------ */
/* 生命周期                                                            */
/* ------------------------------------------------------------------ */

let bodyOverflowBeforeCompose: string | null = null

function lockBodyScroll() {
  if (bodyOverflowBeforeCompose !== null) return
  bodyOverflowBeforeCompose = document.body.style.overflow
  document.body.style.overflow = 'hidden'
}

function unlockBodyScroll() {
  if (bodyOverflowBeforeCompose === null) return
  document.body.style.overflow = bodyOverflowBeforeCompose
  bodyOverflowBeforeCompose = null
}

function onDocumentKeydown(event: KeyboardEvent) {
  if (!props.show || event.key !== 'Escape') return
  event.preventDefault()
  // 编辑器、链接面板、Emoji 面板内部已经处理并阻止冒泡；能到这里说明焦点在别处，
  // 此时按 Esc 先收起浮层，不直接关闭整个写信窗口。
  if (linkPanelOpen.value || emojiPanelOpen.value) {
    closePanels()
    return
  }
  if (!props.sending) emit('cancel')
}

function onOverlayMouseDown(event: MouseEvent) {
  if (event.target !== event.currentTarget) return
  if (!props.sending) emit('cancel')
}

// 轻量焦点陷阱：Tab / Shift+Tab 在写信窗口内循环，避免键盘焦点跑到背后的管理页。
function onDialogKeydown(event: KeyboardEvent) {
  if (event.key !== 'Tab' || !dialogRef.value) return
  const focusable = Array.from(
    dialogRef.value.querySelectorAll<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [contenteditable="true"], [tabindex]:not([tabindex="-1"])',
    ),
  ).filter(
    (element) =>
      !element.classList.contains('compose-file-input') &&
      element.getAttribute('aria-hidden') !== 'true' &&
      element.getClientRects().length > 0,
  )
  if (focusable.length === 0) return
  const first = focusable[0]
  const last = focusable[focusable.length - 1]
  const active = document.activeElement
  if (event.shiftKey && active === first) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && active === last) {
    event.preventDefault()
    first.focus()
  }
}

watch(
  () => props.show,
  async (open) => {
    if (open) {
      closePanels()
      lockBodyScroll()
      await nextTick()
      if (props.show) await focusStart()
    } else {
      closePanels()
      dragActive.value = false
      unlockBodyScroll()
    }
  },
)

onMounted(() => {
  document.addEventListener('selectionchange', onDocumentSelectionChange)
  document.addEventListener('pointerdown', onDocumentPointerDown, true)
  document.addEventListener('keydown', onDocumentKeydown)
  if (props.show) lockBodyScroll()
})

onBeforeUnmount(() => {
  document.removeEventListener('selectionchange', onDocumentSelectionChange)
  document.removeEventListener('pointerdown', onDocumentPointerDown, true)
  document.removeEventListener('keydown', onDocumentKeydown)
  unlockBodyScroll()
})

defineExpose({ readDraft, reset, focusStart, addFiles })
</script>

<template>
  <div v-if="show" class="compose-overlay" @mousedown="onOverlayMouseDown" @dragover.prevent @drop.prevent>
    <Transition name="compose-window" appear>
      <section
        ref="dialogRef"
        class="mail-composer compose-mail-modal"
        :class="{ 'has-result': Boolean(result), 'is-sending': sending }"
        role="dialog"
        aria-modal="true"
        aria-labelledby="compose-window-title"
        @keydown="onDialogKeydown"
      >
        <header class="compose-header">
          <div class="compose-title-wrap">
            <span class="compose-title-mark" aria-hidden="true"></span>
            <div>
              <p class="compose-eyebrow">NEW MESSAGE</p>
              <h2 id="compose-window-title" class="compose-title">新邮件</h2>
            </div>
          </div>
          <div class="compose-header-side">
            <span class="compose-header-badge">富文本 · HTML</span>
            <button
              type="button"
              class="compose-close"
              :disabled="sending"
              :title="sending ? '正在发送，暂时无法关闭' : '关闭写信窗口'"
              aria-label="关闭写信窗口"
              @click="emit('cancel')"
            >
              ×
            </button>
          </div>
        </header>
        <div class="compose-body" :class="{ 'has-result': Boolean(result) }">
      <div
        v-if="result && resultInfo"
        class="compose-result"
        :class="`tone-${resultInfo.tone}`"
        role="status"
        aria-live="polite"
      >
        <div class="compose-result-head">
          <span class="result-dot" aria-hidden="true"></span>
          <strong>{{ resultInfo.title }}</strong>
        </div>
        <p class="compose-result-detail">{{ resultInfo.detail }}</p>
        <dl class="compose-result-meta">
          <div>
            <dt>主题</dt>
            <dd>{{ result.subject || '（无主题）' }}</dd>
          </div>
          <div>
            <dt>收件人</dt>
            <dd>{{ result.to_emails.join(', ') || '—' }}</dd>
          </div>
          <div v-if="result.cc_emails.length">
            <dt>抄送</dt>
            <dd>{{ result.cc_emails.join(', ') }}</dd>
          </div>
          <div v-if="result.bcc_emails.length">
            <dt>密送</dt>
            <dd>{{ result.bcc_emails.join(', ') }}</dd>
          </div>
          <div>
            <dt>附件</dt>
            <dd class="compose-result-attachments">
              {{ ' ' }}{{ resultAttachmentCount }} 个<template v-if="resultAttachmentNames">（{{ resultAttachmentNames }}）</template>
            </dd>
          </div>
          <div v-if="result.error">
            <dt>错误原因</dt>
            <dd class="error-text">{{ result.error }}</dd>
          </div>
        </dl>
        <p class="compose-result-note">这封邮件已保存到「已发送」，可在列表中查看详情、重试或删除。</p>
      </div>

      <div
        v-else
        class="compose-form"
        :class="{ 'drag-active': dragActive }"
        @dragover.prevent="onDragOver"
        @dragleave="onDragLeave"
        @drop.prevent="onDropFiles"
      >
        <div class="compose-sender-row">
          <span class="compose-sender-caption">发件人：</span>
          <strong class="compose-sender-address" :title="mailboxAddress">{{ mailboxAddress || '当前邮箱' }}</strong>
          <span class="compose-mode-chip">
            <i class="compose-mode-dot" aria-hidden="true"></i>
            富文本邮件
          </span>
        </div>

        <div class="compose-address-area">
          <div class="compose-address-row">
            <label for="compose-to">收件人</label>
            <n-input
              ref="toInputRef"
              v-model:value="to"
              :disabled="sending"
              placeholder="邮箱地址，多个地址用逗号、分号或空格分隔"
              :input-props="{ id: 'compose-to', 'aria-label': '收件人', autocomplete: 'off', spellcheck: 'false' }"
            />
            <div class="address-toggles">
              <button
                type="button"
                class="address-toggle"
                :class="{ active: showCc }"
                :aria-expanded="showCc"
                aria-controls="compose-cc-row"
                :title="showCc ? '隐藏抄送' : '添加抄送'"
                :aria-label="showCc ? '隐藏抄送' : '添加抄送'"
                :disabled="sending"
                @click="toggleCc"
              >
                抄送
              </button>
              <button
                type="button"
                class="address-toggle"
                :class="{ active: showBcc }"
                :aria-expanded="showBcc"
                aria-controls="compose-bcc-row"
                :title="showBcc ? '隐藏密送' : '添加密送'"
                :aria-label="showBcc ? '隐藏密送' : '添加密送'"
                :disabled="sending"
                @click="toggleBcc"
              >
                密送
              </button>
            </div>
          </div>
          <div v-show="showCc" id="compose-cc-row" class="compose-address-row secondary-row">
            <label for="compose-cc">抄送</label>
            <n-input
              ref="ccInputRef"
              v-model:value="cc"
              :disabled="sending"
              placeholder="抄送邮箱（选填），多个地址用逗号、分号或空格分隔"
              :input-props="{ id: 'compose-cc', 'aria-label': '抄送', autocomplete: 'off', spellcheck: 'false' }"
            />
          </div>
          <div v-show="showBcc" id="compose-bcc-row" class="compose-address-row secondary-row">
            <label for="compose-bcc">密送</label>
            <n-input
              ref="bccInputRef"
              v-model:value="bcc"
              :disabled="sending"
              placeholder="密送邮箱（选填），不会出现在收件人看到的邮件头里"
              :input-props="{ id: 'compose-bcc', 'aria-label': '密送', autocomplete: 'off', spellcheck: 'false' }"
            />
          </div>
        </div>

        <div class="compose-subject-row">
          <label for="compose-subject">主题</label>
          <n-input
            v-model:value="subject"
            :disabled="sending"
            :maxlength="200"
            placeholder="邮件主题"
            :input-props="{ id: 'compose-subject', 'aria-label': '主题', autocomplete: 'off' }"
          />
        </div>

        <div class="editor-shell" :class="{ 'is-dragging': dragActive }">
          <div class="editor-toolbar" role="toolbar" aria-label="邮件格式工具栏" aria-controls="compose-editor">
            <div class="toolbar-group" role="group" aria-label="撤销与重做">
              <button
                type="button"
                class="tool-btn"
                title="撤销"
                aria-label="撤销"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('undo')"
              >
                <n-icon :component="ArrowUndoOutline" aria-hidden="true" />
              </button>
              <button
                type="button"
                class="tool-btn"
                title="重做"
                aria-label="重做"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('redo')"
              >
                <n-icon :component="ArrowRedoOutline" aria-hidden="true" />
              </button>
            </div>

            <span class="toolbar-divider" aria-hidden="true"></span>

            <div class="toolbar-group toolbar-selects" role="group" aria-label="段落样式与字体">
              <select
                class="toolbar-select select-block"
                aria-label="段落样式"
                title="段落样式"
                :value="blockValue"
                :disabled="sending"
                @change="onBlockChange"
              >
                <option v-for="option in BLOCK_FORMAT_OPTIONS" :key="option.value" :value="option.value">
                  {{ option.label }}
                </option>
              </select>
              <select
                class="toolbar-select select-family"
                aria-label="字体"
                title="字体"
                :value="fontFamilyValue"
                :disabled="sending"
                @change="onFontFamilyChange"
              >
                <option v-for="option in FONT_FAMILY_OPTIONS" :key="option.label" :value="option.value">
                  {{ option.label }}
                </option>
              </select>
              <select
                class="toolbar-select select-size"
                aria-label="字号"
                title="字号"
                :value="fontSizeValue"
                :disabled="sending"
                @change="onFontSizeChange"
              >
                <option v-for="option in FONT_SIZE_OPTIONS" :key="option.value" :value="option.value">
                  {{ option.label }}
                </option>
              </select>
            </div>

            <span class="toolbar-divider" aria-hidden="true"></span>

            <div class="toolbar-group" role="group" aria-label="文字样式与颜色">
              <button
                type="button"
                class="tool-btn tool-glyph glyph-bold"
                :class="{ active: activeStates.bold }"
                :aria-pressed="activeStates.bold"
                title="加粗"
                aria-label="加粗"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('bold')"
              >
                B
              </button>
              <button
                type="button"
                class="tool-btn tool-glyph glyph-italic"
                :class="{ active: activeStates.italic }"
                :aria-pressed="activeStates.italic"
                title="斜体"
                aria-label="斜体"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('italic')"
              >
                I
              </button>
              <button
                type="button"
                class="tool-btn tool-glyph glyph-underline"
                :class="{ active: activeStates.underline }"
                :aria-pressed="activeStates.underline"
                title="下划线"
                aria-label="下划线"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('underline')"
              >
                U
              </button>
              <button
                type="button"
                class="tool-btn tool-glyph glyph-strike"
                :class="{ active: activeStates.strikeThrough }"
                :aria-pressed="activeStates.strikeThrough"
                title="删除线"
                aria-label="删除线"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('strikeThrough')"
              >
                S
              </button>
              <label class="color-tool" title="文字颜色">
                <span class="color-tool-glyph" aria-hidden="true">A</span>
                <span class="color-tool-bar" :style="{ backgroundColor: textColor }" aria-hidden="true"></span>
                <input
                  type="color"
                  class="color-input"
                  aria-label="文字颜色"
                  title="文字颜色"
                  :value="textColor"
                  :disabled="sending"
                  @input="onTextColorInput"
                />
              </label>
              <label class="color-tool color-tool-highlight" title="背景高亮">
                <span class="color-tool-glyph" aria-hidden="true">A</span>
                <span class="color-tool-bar" :style="{ backgroundColor: highlightColor }" aria-hidden="true"></span>
                <input
                  type="color"
                  class="color-input"
                  aria-label="背景高亮"
                  title="背景高亮"
                  :value="highlightColor"
                  :disabled="sending"
                  @input="onHighlightColorInput"
                />
              </label>
            </div>

            <span class="toolbar-divider" aria-hidden="true"></span>

            <div class="toolbar-group" role="group" aria-label="列表与缩进">
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.insertUnorderedList }"
                :aria-pressed="activeStates.insertUnorderedList"
                title="无序列表"
                aria-label="无序列表"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('insertUnorderedList')"
              >
                <span class="glyph-list" aria-hidden="true">•≡</span>
              </button>
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.insertOrderedList }"
                :aria-pressed="activeStates.insertOrderedList"
                title="有序列表"
                aria-label="有序列表"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('insertOrderedList')"
              >
                <span class="glyph-list numbered" aria-hidden="true">1≡</span>
              </button>
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.outdent }"
                :aria-pressed="activeStates.outdent"
                title="减少缩进"
                aria-label="减少缩进"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('outdent')"
              >
                <span class="glyph-indent outdent" aria-hidden="true">≡</span>
              </button>
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.indent }"
                :aria-pressed="activeStates.indent"
                title="增加缩进"
                aria-label="增加缩进"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('indent')"
              >
                <span class="glyph-indent indent" aria-hidden="true">≡</span>
              </button>
            </div>

            <div class="toolbar-group" role="group" aria-label="对齐方式">
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.justifyLeft }"
                :aria-pressed="activeStates.justifyLeft"
                title="左对齐"
                aria-label="左对齐"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('justifyLeft')"
              >
                <span class="glyph-align left" aria-hidden="true">☰</span>
              </button>
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.justifyCenter }"
                :aria-pressed="activeStates.justifyCenter"
                title="居中对齐"
                aria-label="居中对齐"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('justifyCenter')"
              >
                <span class="glyph-align center" aria-hidden="true">☰</span>
              </button>
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.justifyRight }"
                :aria-pressed="activeStates.justifyRight"
                title="右对齐"
                aria-label="右对齐"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('justifyRight')"
              >
                <span class="glyph-align right" aria-hidden="true">☰</span>
              </button>
              <button
                type="button"
                class="tool-btn"
                :class="{ active: activeStates.justifyFull }"
                :aria-pressed="activeStates.justifyFull"
                title="两端对齐"
                aria-label="两端对齐"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('justifyFull')"
              >
                <span class="glyph-align full" aria-hidden="true">☰</span>
              </button>
            </div>

            <span class="toolbar-divider" aria-hidden="true"></span>

            <div class="toolbar-group" role="group" aria-label="插入与更多格式">
              <button
                type="button"
                class="tool-btn"
                :class="{ active: linkPanelOpen || inLink }"
                :aria-expanded="linkPanelOpen"
                data-panel-toggle="link"
                title="插入或编辑链接"
                aria-label="插入或编辑链接"
                :disabled="sending"
                @mousedown.prevent
                @click="toggleLinkPanel"
              >
                <n-icon :component="LinkOutline" aria-hidden="true" />
              </button>
              <button
                type="button"
                class="tool-btn"
                title="移除链接"
                aria-label="移除链接"
                :disabled="sending || !inLink"
                @mousedown.prevent
                @click="removeLink"
              >
                <n-icon :component="UnlinkOutline" aria-hidden="true" />
              </button>
              <button
                type="button"
                class="tool-btn"
                title="插入水平分隔线"
                aria-label="插入水平分隔线"
                :disabled="sending"
                @mousedown.prevent
                @click="runCommand('insertHorizontalRule')"
              >
                <span class="glyph-hr" aria-hidden="true"></span>
              </button>
              <button
                type="button"
                class="tool-btn tool-glyph glyph-clear"
                title="清除格式"
                aria-label="清除格式"
                :disabled="sending"
                @mousedown.prevent
                @click="clearFormatting"
              >
                Tx
              </button>
              <button
                type="button"
                class="tool-btn"
                :class="{ active: emojiPanelOpen }"
                :aria-expanded="emojiPanelOpen"
                data-panel-toggle="emoji"
                title="插入表情"
                aria-label="插入表情"
                :disabled="sending"
                @mousedown.prevent
                @click="toggleEmojiPanel"
              >
                <span class="glyph-emoji" aria-hidden="true">☺</span>
              </button>
              <button
                type="button"
                class="tool-btn tool-attach"
                title="添加附件"
                aria-label="添加附件"
                :disabled="sending"
                @mousedown.prevent
                @click="openFilePicker"
              >
                <n-icon :component="AttachOutline" aria-hidden="true" />
              </button>
            </div>
          </div>

          <div v-if="linkPanelOpen" class="link-popover" role="dialog" aria-label="插入或编辑链接" @keydown="onLinkKeydown">
            <div class="popover-title">
              <strong>{{ inLink ? '编辑链接' : '插入链接' }}</strong>
              <small>支持 http(s)://、mailto:、tel:；未填写协议时自动补全 https://</small>
            </div>
            <label class="popover-field">
              <span>链接文字</span>
              <n-input
                ref="linkTextInputRef"
                v-model:value="linkText"
                size="small"
                :disabled="sending"
                placeholder="显示文字，留空则直接显示链接地址"
                :input-props="{ 'aria-label': '链接文字', autocomplete: 'off' }"
              />
            </label>
            <label class="popover-field">
              <span>链接地址</span>
              <n-input
                ref="linkUrlInputRef"
                v-model:value="linkUrl"
                size="small"
                :disabled="sending"
                placeholder="https://example.com 或 mailto:name@example.com"
                :input-props="{ 'aria-label': '链接地址', autocomplete: 'off', spellcheck: 'false' }"
              />
            </label>
            <p v-if="linkError" class="link-error" role="alert">{{ linkError }}</p>
            <div class="popover-actions">
              <button type="button" class="popover-btn" :disabled="sending" @click="cancelLinkPanel">取消</button>
              <button type="button" class="popover-btn primary" :disabled="sending" @click="confirmLink">确定</button>
            </div>
          </div>

          <div
            v-if="emojiPanelOpen"
            class="emoji-popover"
            role="dialog"
            aria-label="常用表情"
            @keydown.esc.stop.prevent="closeEmojiPanel"
          >
            <div class="emoji-head">
              <strong>常用表情</strong>
              <button type="button" class="emoji-close" title="关闭表情面板" aria-label="关闭表情面板" @click="closeEmojiPanel">
                ×
              </button>
            </div>
            <div class="emoji-grid">
              <button
                v-for="emoji in EMOJI_OPTIONS"
                :key="emoji"
                type="button"
                class="emoji-btn"
                :title="`插入 ${emoji}`"
                :aria-label="`插入表情 ${emoji}`"
                :disabled="sending"
                @mousedown.prevent
                @click="insertEmoji(emoji)"
              >
                {{ emoji }}
              </button>
            </div>
          </div>

          <!-- 编辑器 DOM 自身就是唯一内容源：不使用 v-html 回填，输入只通过事件同步。 -->
          <div
            id="compose-editor"
            ref="editorRef"
            class="mail-editor"
            role="textbox"
            aria-multiline="true"
            aria-label="正文"
            :aria-disabled="sending ? 'true' : 'false'"
            :contenteditable="sending ? 'false' : 'true'"
            spellcheck="true"
            data-placeholder="从这里开始写邮件…"
            @input="onEditorInput"
            @compositionstart="onCompositionStart"
            @compositionend="onCompositionEnd"
            @paste="onPaste"
            @keyup="onEditorKeyup"
            @mouseup="onEditorMouseup"
            @keydown="onEditorKeydown"
            @blur="saveSelection"
          ></div>
        </div>

        <div class="compose-attachments" :class="{ empty: attachments.length === 0, 'drag-active': dragActive }">
          <div class="attachments-head">
            <strong class="attachments-title">
              <n-icon :component="AttachOutline" aria-hidden="true" />
              附件
            </strong>
            <span class="attachments-count">{{ attachmentStatusText }}</span>
            <button
              type="button"
              class="attachments-add-button"
              :title="`再添加附件（${attachmentLimitHint}）`"
              :disabled="sending"
              @click="openFilePicker"
            >
              ＋ 添加文件
            </button>
          </div>
          <ul v-if="attachments.length > 0" class="attachment-list" aria-label="待发送附件">
            <li v-for="item in attachments" :key="item.uid" class="attachment-item">
              <span class="attachment-icon" aria-hidden="true">
                <n-icon :component="DocumentAttachOutline" />
              </span>
              <span class="attachment-meta">
                <span class="attachment-name" :title="item.filename">{{ item.filename }}</span>
                <small class="attachment-reading" :class="{ done: !item.reading }">
                  {{ item.reading ? '正在读取附件…' : '已就绪' }}
                </small>
              </span>
              <span class="attachment-size">{{ formatBytes(item.size) }}</span>
              <button
                type="button"
                class="attachment-remove"
                :disabled="sending"
                :title="`移除附件 ${item.filename}`"
                :aria-label="`移除附件 ${item.filename}`"
                @click="removeAttachment(item.uid)"
              >
                ×
              </button>
            </li>
          </ul>
          <p v-else class="attachments-empty">
            暂无附件。点击工具栏回形针或「添加文件」，也可以把文件拖到编辑区；{{ attachmentLimitHint }}（原始大小）。
          </p>
        </div>

        <p v-if="error" class="compose-error" role="alert">{{ error }}</p>
      </div>
    </div>

    <input
      ref="fileInputRef"
      class="compose-file-input"
      type="file"
      multiple
      aria-label="选择附件文件"
      title="选择附件文件"
      tabindex="-1"
      :disabled="sending"
      @change="onFilesSelected"
    />

        <footer class="compose-footer">
        <div class="compose-footer-info">
          <template v-if="result && resultInfo">
            <span class="footer-status-dot" :class="`tone-${resultInfo.tone}`" aria-hidden="true"></span>
            <strong>{{ resultInfo.title }}</strong>
            <span class="footer-separator" aria-hidden="true">·</span>
            <span class="footer-subject" :title="result.subject">{{ result.subject || '（无主题）' }}</span>
          </template>
          <template v-else>
            <n-icon :component="AttachOutline" aria-hidden="true" />
            <span class="attachment-summary">{{ attachmentStatusText }}</span>
            <span v-if="hasReadingAttachment" class="footer-reading">附件读取中…</span>
          </template>
        </div>
        <div class="compose-footer-actions">
          <template v-if="result">
            <n-button secondary :disabled="sending" @click="emit('continue')">再写一封</n-button>
            <n-button type="primary" :disabled="sending" @click="emit('close')">关闭</n-button>
          </template>
          <template v-else>
            <n-button secondary :disabled="sending" title="取消写信" @click="emit('cancel')">取消</n-button>
            <n-button
              type="primary"
              class="compose-send-btn"
              :loading="sending"
              :disabled="sendDisabled"
              :title="hasReadingAttachment && !sending ? '附件读取中，请稍候' : '发送邮件'"
              aria-label="发送"
              @click="emit('send')"
            >
              <template #icon><n-icon :component="SendOutline" /></template>
              {{ sending ? '发送中…' : '发送' }}
            </n-button>
          </template>
        </div>
        </footer>
      </section>
    </Transition>
  </div>
</template>

<style scoped>
.compose-overlay {
  position: fixed;
  inset: 0;
  z-index: 2000;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  background: rgba(32, 24, 52, 0.5);
  backdrop-filter: blur(7px);
  -webkit-backdrop-filter: blur(7px);
}

.compose-window-enter-active,
.compose-window-leave-active {
  transition: transform 0.18s ease;
}

.compose-window-enter-from,
.compose-window-leave-to {
  transform: translateY(10px) scale(0.988);
}

.mail-composer {
  --mc-lavender: #6a55a6;
  --mc-lavender-strong: #55418f;
  --mc-lavender-soft: #f0ebfa;
  --mc-lavender-line: #ddd3ef;
  --mc-ink: #2b2438;
  --mc-ink-soft: #554d66;
  --mc-muted: #7d748e;
  --mc-paper: #fffdf8;
  --mc-cream: #fbf8f3;
  --mc-danger: #b84d3d;
  --mc-success: #3d7d55;
  --mc-warning: #a96c12;
  display: flex;
  flex-direction: column;
  width: min(1180px, 96vw);
  height: min(880px, 93vh);
  max-width: 100vw;
  max-height: 93vh;
  overflow: hidden;
  border-radius: 20px;
  color: var(--mc-ink, #2b2438);
  background:
    radial-gradient(circle at 0% 0%, rgba(106, 85, 166, 0.055), transparent 24rem),
    var(--mc-paper, #fffdf8);
  box-shadow:
    0 34px 90px rgba(42, 31, 68, 0.32),
    0 2px 0 rgba(255, 255, 255, 0.7) inset;
}

.compose-header {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-height: 62px;
  padding: 11px 20px 11px 22px;
  border-bottom: 1px solid #e4dcf0;
  background: linear-gradient(105deg, #f1ecfb 0%, #f8f4ee 68%, #fffaf0 100%);
}

.compose-title-wrap {
  display: flex;
  align-items: center;
  gap: 11px;
  min-width: 0;
}

.compose-title-mark {
  flex-shrink: 0;
  width: 9px;
  height: 30px;
  border-radius: 99px;
  background: linear-gradient(180deg, #7d68bd 0%, #b6a4df 100%);
  box-shadow: 0 4px 10px rgba(106, 85, 166, 0.28);
}

.compose-eyebrow {
  margin: 0 0 1px;
  color: #7b6b9d;
  font-size: 9.5px;
  font-weight: 800;
  letter-spacing: 0.16em;
  line-height: 1.3;
}

.compose-title {
  margin: 0;
  color: #2b2440;
  font-family: var(--font-serif);
  font-size: 21px;
  font-weight: 800;
  letter-spacing: 0.01em;
  line-height: 1.25;
}

.compose-header-side {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  gap: 12px;
}

.compose-header-badge {
  padding: 3px 10px;
  border: 1px solid #d9cdec;
  border-radius: 99px;
  color: #5c488f;
  background: rgba(255, 255, 255, 0.66);
  font-size: 11px;
  font-weight: 750;
  white-space: nowrap;
}

.compose-close {
  display: inline-grid;
  place-items: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 0;
  border-radius: 9px;
  color: #665b7c;
  background: transparent;
  font: inherit;
  font-size: 23px;
  line-height: 1;
  cursor: pointer;
  transition: color 0.14s ease, background 0.14s ease;
}

.compose-close:hover:not(:disabled) {
  color: #3d2f5e;
  background: rgba(106, 85, 166, 0.12);
}

.compose-close:focus-visible {
  outline: 2px solid #7d68bd;
  outline-offset: 1px;
}

.compose-close:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.compose-body {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}

.mail-composer.has-result .compose-body {
  overflow-y: auto;
}

.compose-form {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
  padding: 14px 22px 16px;
  overflow-y: auto;
  transition: background-color 0.16s ease;
}

.compose-form.drag-active {
  background: #f7f3fd;
}

.compose-sender-row {
  display: flex;
  align-items: center;
  gap: 3px;
  min-height: 26px;
  padding: 0 2px;
  font-size: 13px;
}

.compose-sender-caption {
  color: var(--mc-muted, #7d748e);
  white-space: nowrap;
}

.compose-sender-address {
  overflow: hidden;
  color: var(--mc-ink, #2b2438);
  font-family: var(--font-mono);
  font-size: 12.5px;
  font-weight: 650;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.compose-mode-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-left: auto;
  padding: 2px 10px;
  border: 1px solid var(--mc-lavender-line, #ddd3ef);
  border-radius: 99px;
  color: var(--mc-lavender-strong, #55418f);
  background: var(--mc-lavender-soft, #f0ebfa);
  font-size: 11px;
  font-weight: 700;
  white-space: nowrap;
}

.compose-mode-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #7d68bd;
}

.compose-address-area {
  display: flex;
  flex-direction: column;
  border: 1px solid #e6dfef;
  border-radius: 12px;
  background: #ffffff;
  box-shadow: 0 1px 2px rgba(51, 38, 82, 0.04);
  transition: border-color 0.16s ease, box-shadow 0.16s ease;
}

.compose-address-area:focus-within {
  border-color: #bfb0e2;
  box-shadow: 0 0 0 3px rgba(106, 85, 166, 0.1);
}

.compose-address-row,
.compose-subject-row {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  min-height: 42px;
  padding: 0 12px;
}

.compose-address-row.secondary-row {
  border-top: 1px dashed #e8e1f1;
}

.compose-address-row > label,
.compose-subject-row > label {
  flex: 0 0 48px;
  color: var(--mc-ink-soft, #554d66);
  font-size: 13px;
  font-weight: 700;
  white-space: nowrap;
}

.compose-address-row :deep(.n-input),
.compose-subject-row :deep(.n-input) {
  flex: 1;
  min-width: 0;
  --n-border: 1px solid transparent;
  --n-border-hover: 1px solid transparent;
  --n-border-focus: 1px solid transparent;
  --n-box-shadow-focus: none;
  --n-color: transparent;
  --n-color-focus: transparent;
  --n-padding-left: 0;
  --n-padding-right: 0;
}

.compose-address-row :deep(.n-input__input-el),
.compose-subject-row :deep(.n-input__input-el),
.compose-address-row :deep(.n-input__placeholder),
.compose-subject-row :deep(.n-input__placeholder) {
  font-size: 14px;
}

.compose-address-row :deep(.n-input__placeholder),
.compose-subject-row :deep(.n-input__placeholder) {
  color: #a39aae;
}

.address-toggles {
  display: flex;
  flex-shrink: 0;
  gap: 4px;
}

.address-toggle {
  padding: 3px 9px;
  border: 1px solid transparent;
  border-radius: 7px;
  color: var(--mc-muted, #7d748e);
  background: transparent;
  font: inherit;
  font-size: 12px;
  font-weight: 700;
  cursor: pointer;
  transition: color 0.16s ease, background 0.16s ease, border-color 0.16s ease;
}

.address-toggle:hover:not(:disabled) {
  color: var(--mc-lavender-strong, #55418f);
  background: var(--mc-lavender-soft, #f0ebfa);
}

.address-toggle.active {
  border-color: var(--mc-lavender-line, #ddd3ef);
  color: var(--mc-lavender-strong, #55418f);
  background: var(--mc-lavender-soft, #f0ebfa);
}

.address-toggle:focus-visible {
  outline: 2px solid #7d68bd;
  outline-offset: 1px;
}

.compose-subject-row {
  border: 1px solid #e6dfef;
  border-radius: 12px;
  background: #ffffff;
  box-shadow: 0 1px 2px rgba(51, 38, 82, 0.04);
  transition: border-color 0.16s ease, box-shadow 0.16s ease;
}

.compose-subject-row:focus-within {
  border-color: #bfb0e2;
  box-shadow: 0 0 0 3px rgba(106, 85, 166, 0.1);
}

/* ----------------------------- 编辑器 ----------------------------- */

.editor-shell {
  position: relative;
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-height: 410px;
  overflow: hidden;
  border: 1px solid #e1d9ee;
  border-radius: 14px;
  background: #ffffff;
  box-shadow: 0 2px 10px rgba(57, 40, 92, 0.05);
  transition: border-color 0.16s ease, box-shadow 0.16s ease;
}

.editor-shell:focus-within {
  border-color: #b3a2dc;
  box-shadow: 0 0 0 3px rgba(106, 85, 166, 0.1), 0 4px 16px rgba(57, 40, 92, 0.06);
}

.editor-shell.is-dragging {
  border-color: #7d68bd;
  box-shadow: 0 0 0 3px rgba(106, 85, 166, 0.16);
}

.editor-toolbar {
  display: flex;
  flex-shrink: 0;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 3px;
  padding: 6px 10px;
  border-bottom: 1px solid #e9e3f2;
  background: linear-gradient(180deg, #fbf9fe 0%, #f6f2f8 100%);
}

.toolbar-group {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.toolbar-divider {
  width: 1px;
  height: 20px;
  margin: 0 4px;
  background: #ddd5e8;
}

.tool-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 7px;
  color: #514765;
  background: transparent;
  font: inherit;
  font-size: 15px;
  line-height: 1;
  cursor: pointer;
  transition: color 0.14s ease, background 0.14s ease, border-color 0.14s ease;
}

.tool-btn:hover:not(:disabled) {
  color: var(--mc-lavender-strong, #55418f);
  background: #ebe4f8;
}

.tool-btn.active {
  border-color: #cbbceb;
  color: var(--mc-lavender-strong, #55418f);
  background: #e6ddf7;
  box-shadow: 0 1px 0 rgba(255, 255, 255, 0.7) inset;
}

.tool-btn:focus-visible,
.toolbar-select:focus-visible,
.attachments-add-button:focus-visible,
.attachment-remove:focus-visible,
.emoji-close:focus-visible,
.popover-btn:focus-visible,
.emoji-btn:focus-visible,
.address-toggle:focus-visible {
  outline: 2px solid #7d68bd;
  outline-offset: 1px;
}

.tool-btn:disabled,
.toolbar-select:disabled,
.address-toggle:disabled,
.attachments-add-button:disabled,
.attachment-remove:disabled,
.emoji-btn:disabled,
.popover-btn:disabled,
.emoji-close:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.tool-glyph {
  font-family: Georgia, 'Times New Roman', serif;
  font-size: 16px;
}

.glyph-bold {
  font-weight: 900;
}

.glyph-italic {
  font-style: italic;
  font-weight: 700;
}

.glyph-underline {
  font-weight: 700;
  text-decoration: underline;
  text-underline-offset: 2px;
}

.glyph-strike {
  font-weight: 700;
  text-decoration: line-through;
}

.glyph-clear {
  font-family: Georgia, 'Times New Roman', serif;
  font-size: 13px;
  font-weight: 600;
  letter-spacing: -0.03em;
}

.glyph-list {
  display: inline-flex;
  align-items: center;
  font-family: Georgia, 'Times New Roman', serif;
  font-size: 13px;
  font-weight: 700;
  letter-spacing: -0.05em;
}

.glyph-list.numbered {
  font-size: 11px;
  letter-spacing: -0.08em;
}

.glyph-indent,
.glyph-align {
  display: inline-block;
  width: 18px;
  overflow: hidden;
  font-family: Georgia, 'Times New Roman', serif;
  font-size: 12px;
  font-weight: 800;
  line-height: 16px;
  white-space: nowrap;
}

.glyph-indent.outdent {
  text-indent: -4px;
  text-align: right;
  direction: rtl;
}

.glyph-indent.indent {
  text-indent: 4px;
  text-align: left;
}

.glyph-align.left {
  text-align: left;
}

.glyph-align.center {
  text-align: center;
}

.glyph-align.right {
  text-align: right;
}

.glyph-align.full {
  width: 22px;
  letter-spacing: 2px;
  transform: scaleX(1.15);
}

.glyph-hr {
  display: inline-block;
  width: 18px;
  height: 2px;
  border-radius: 2px;
  background: currentColor;
}

.glyph-emoji {
  font-family: 'Segoe UI Symbol', sans-serif;
  font-size: 18px;
  font-weight: 600;
  line-height: 1;
}

.toolbar-select {
  height: 30px;
  padding: 0 6px;
  border: 1px solid #d9d0e8;
  border-radius: 7px;
  color: #463d5b;
  background: rgba(255, 255, 255, 0.86);
  font: inherit;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: border-color 0.14s ease, background 0.14s ease;
}

.toolbar-select:hover:not(:disabled) {
  border-color: #bfb0e2;
  background: #ffffff;
}

.toolbar-selects {
  gap: 4px;
}

.select-block {
  width: 86px;
}

.select-family {
  width: 108px;
}

.select-size {
  width: 72px;
}

.color-tool {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border: 1px solid transparent;
  border-radius: 7px;
  color: #514765;
  cursor: pointer;
  transition: background 0.14s ease, border-color 0.14s ease;
}

.color-tool:hover {
  background: #ebe4f8;
}

.color-tool:focus-within {
  border-color: #bfb0e2;
  outline: 2px solid rgba(125, 104, 189, 0.35);
  outline-offset: 0;
}

.color-tool-glyph {
  font-family: Georgia, 'Times New Roman', serif;
  font-size: 15px;
  font-weight: 800;
  line-height: 1;
}

.color-tool-highlight .color-tool-glyph {
  padding: 0 3px;
  border-radius: 3px;
  background: #ffe9a8;
}

.color-tool-bar {
  position: absolute;
  right: 7px;
  bottom: 3px;
  left: 7px;
  height: 3px;
  border-radius: 2px;
}

.color-input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  margin: 0;
  padding: 0;
  border: 0;
  opacity: 0;
  cursor: pointer;
}

.color-input:disabled {
  cursor: not-allowed;
}

.mail-editor {
  flex: 1 1 auto;
  min-height: 360px;
  padding: 18px 22px 22px;
  overflow-y: auto;
  outline: none;
  color: #221d2e;
  background: #ffffff;
  caret-color: var(--mc-lavender, #6a55a6);
  font-family: var(--font-sans);
  font-size: 16px;
  line-height: 1.75;
  overflow-wrap: anywhere;
  word-break: break-word;
  tab-size: 4;
}

.mail-editor:empty::before {
  display: block;
  color: #a39aae;
  content: attr(data-placeholder);
  pointer-events: none;
}

.mail-editor[aria-disabled='true'] {
  background: #fbfaf8;
  cursor: progress;
}

.mail-editor :deep(p) {
  margin: 0 0 0.75em;
}

.mail-editor :deep(h1),
.mail-editor :deep(h2),
.mail-editor :deep(h3) {
  margin: 0.55em 0 0.4em;
  color: #2b2440;
  font-family: var(--font-serif);
  font-weight: 800;
  line-height: 1.35;
}

.mail-editor :deep(h1) {
  font-size: 1.75em;
}

.mail-editor :deep(h2) {
  font-size: 1.42em;
}

.mail-editor :deep(h3) {
  font-size: 1.18em;
}

.mail-editor :deep(blockquote) {
  margin: 0.8em 0;
  padding: 0.5em 0.9em;
  border-left: 3px solid #8a74c4;
  border-radius: 0 8px 8px 0;
  color: #4d4560;
  background: #f5f1fa;
}

.mail-editor :deep(pre) {
  margin: 0.75em 0;
  padding: 10px 12px;
  border-radius: 9px;
  color: #332b45;
  background: #f4f1f8;
  font-family: var(--font-mono);
  font-size: 0.875em;
  line-height: 1.65;
  white-space: pre-wrap;
}

.mail-editor :deep(code) {
  padding: 1px 5px;
  border-radius: 5px;
  background: #f3eff8;
  font-family: var(--font-mono);
  font-size: 0.9em;
}

.mail-editor :deep(pre code) {
  padding: 0;
  background: transparent;
}

.mail-editor :deep(ul),
.mail-editor :deep(ol) {
  margin: 0.55em 0;
  padding-left: 1.6em;
}

.mail-editor :deep(li) {
  margin: 0.2em 0;
}

.mail-editor :deep(a) {
  color: #5a4694;
  text-decoration: underline;
  text-underline-offset: 2px;
}

.mail-editor :deep(hr) {
  margin: 1em 0;
  border: 0;
  border-top: 1px solid #d8d0e4;
}

/* --------------------------- 链接 / Emoji --------------------------- */

.link-popover,
.emoji-popover {
  position: absolute;
  top: 44px;
  right: 12px;
  z-index: 30;
  border: 1px solid #d3c7e8;
  border-radius: 14px;
  background: #fffdfa;
  box-shadow: 0 18px 46px rgba(45, 31, 79, 0.22), 0 1px 0 rgba(255, 255, 255, 0.8) inset;
}

.link-popover {
  display: flex;
  flex-direction: column;
  gap: 9px;
  width: min(430px, calc(100% - 24px));
  padding: 14px 16px;
}

.popover-title {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.popover-title strong {
  color: var(--mc-ink, #2b2438);
  font-size: 13.5px;
}

.popover-title small {
  color: var(--mc-muted, #7d748e);
  font-size: 11px;
  line-height: 1.55;
}

.popover-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.popover-field > span {
  color: var(--mc-ink-soft, #554d66);
  font-size: 11.5px;
  font-weight: 700;
}

.link-error {
  margin: 0;
  padding: 6px 9px;
  border-radius: 8px;
  color: var(--mc-danger, #b84d3d);
  background: rgba(184, 77, 61, 0.08);
  font-size: 12px;
  line-height: 1.5;
}

.popover-actions {
  display: flex;
  justify-content: flex-end;
  gap: 7px;
}

.popover-btn {
  height: 30px;
  padding: 0 13px;
  border: 1px solid #d9d0e8;
  border-radius: 8px;
  color: #514765;
  background: #ffffff;
  font: inherit;
  font-size: 12.5px;
  font-weight: 700;
  cursor: pointer;
  transition: background 0.14s ease, border-color 0.14s ease;
}

.popover-btn:hover:not(:disabled) {
  border-color: #bfb0e2;
  background: #f4effb;
}

.popover-btn.primary {
  border-color: #6a55a6;
  color: #ffffff;
  background: #6a55a6;
}

.popover-btn.primary:hover:not(:disabled) {
  border-color: #55418f;
  background: #55418f;
}

.emoji-popover {
  width: min(336px, calc(100% - 24px));
  padding: 12px 13px 13px;
}

.emoji-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 8px;
}

.emoji-head strong {
  color: var(--mc-ink, #2b2438);
  font-size: 12.5px;
}

.emoji-close {
  display: inline-grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  color: #7d748e;
  background: transparent;
  font-size: 17px;
  line-height: 1;
  cursor: pointer;
}

.emoji-close:hover {
  color: #55418f;
  background: #f0ebfa;
}

.emoji-grid {
  display: grid;
  grid-template-columns: repeat(8, minmax(0, 1fr));
  gap: 3px;
}

.emoji-btn {
  display: inline-grid;
  place-items: center;
  width: 100%;
  aspect-ratio: 1;
  padding: 0;
  border: 0;
  border-radius: 8px;
  background: transparent;
  font-size: 20px;
  line-height: 1;
  cursor: pointer;
  transition: background 0.12s ease, transform 0.12s ease;
}

.emoji-btn:hover:not(:disabled) {
  background: #f0ebfa;
  transform: scale(1.08);
}

/* ------------------------------ 附件区 ------------------------------ */

.compose-attachments {
  flex-shrink: 0;
  padding: 8px 12px 9px;
  border: 1px solid #e7e0f0;
  border-radius: 12px;
  background: linear-gradient(180deg, #fdfbf8 0%, #faf7f2 100%);
  transition: border-color 0.16s ease, background 0.16s ease;
}

.compose-attachments.drag-active {
  border-color: #8a74c4;
  background: #f3eefb;
}

.attachments-head {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.attachments-title {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--mc-ink-soft, #554d66);
  font-size: 12.5px;
  font-weight: 750;
  white-space: nowrap;
}

.attachments-count {
  overflow: hidden;
  color: var(--mc-muted, #7d748e);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attachments-add-button {
  flex-shrink: 0;
  margin-left: auto;
  padding: 3px 10px;
  border: 1px solid #d5c9e9;
  border-radius: 8px;
  color: var(--mc-lavender-strong, #55418f);
  background: #ffffff;
  font: inherit;
  font-size: 11.5px;
  font-weight: 700;
  cursor: pointer;
  transition: background 0.14s ease, border-color 0.14s ease;
}

.attachments-add-button:hover:not(:disabled) {
  border-color: #bfb0e2;
  background: #f1ecfa;
}

.attachments-empty {
  margin: 5px 0 0;
  color: #948ba4;
  font-size: 11.5px;
  line-height: 1.55;
}

.attachment-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
  max-height: 132px;
  margin: 8px 0 0;
  padding: 0;
  overflow-y: auto;
  list-style: none;
}

.attachment-item {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  padding: 5px 7px;
  border: 1px solid #e9e2f1;
  border-radius: 9px;
  background: #ffffff;
}

.attachment-icon {
  display: inline-grid;
  flex-shrink: 0;
  place-items: center;
  width: 28px;
  height: 28px;
  border-radius: 8px;
  color: var(--mc-lavender-strong, #55418f);
  background: var(--mc-lavender-soft, #f0ebfa);
  font-size: 16px;
}

.attachment-meta {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  gap: 0;
}

.attachment-name {
  overflow: hidden;
  color: #352e45;
  font-size: 12.5px;
  font-weight: 650;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attachment-reading {
  color: #a96c12;
  font-size: 10.5px;
  line-height: 1.4;
}

.attachment-reading.done {
  color: #5f8c71;
}

.attachment-size {
  flex-shrink: 0;
  color: var(--mc-muted, #7d748e);
  font-family: var(--font-mono);
  font-size: 11px;
  white-space: nowrap;
}

.attachment-remove {
  display: inline-grid;
  flex-shrink: 0;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  color: #83798f;
  background: transparent;
  font-size: 18px;
  line-height: 1;
  cursor: pointer;
  transition: color 0.14s ease, background 0.14s ease;
}

.attachment-remove:hover:not(:disabled) {
  color: var(--mc-danger, #b84d3d);
  background: rgba(184, 77, 61, 0.08);
}

.compose-file-input {
  position: fixed;
  left: -9999px;
  width: 1px;
  height: 1px;
  opacity: 0;
  pointer-events: none;
}

.compose-error {
  flex-shrink: 0;
  margin: 0;
  padding: 9px 12px;
  border: 1px solid rgba(184, 77, 61, 0.34);
  border-radius: 10px;
  color: var(--mc-danger, #b84d3d);
  background: rgba(184, 77, 61, 0.07);
  font-size: 12.5px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}

/* --------------------------- 发送结果回执 --------------------------- */

.compose-result {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin: 20px 24px 24px;
  padding: 18px 20px;
  border: 1px solid #e4dcef;
  border-radius: 15px;
  background: #fbf9f6;
}

.compose-result.tone-success {
  border-color: rgba(61, 125, 85, 0.34);
  background: #f2f8f3;
}

.compose-result.tone-warning {
  border-color: rgba(169, 108, 18, 0.36);
  background: #fdf7ea;
}

.compose-result.tone-error {
  border-color: rgba(184, 77, 61, 0.36);
  background: #fcf2ef;
}

.compose-result-head {
  display: flex;
  align-items: center;
  gap: 9px;
}

.result-dot {
  flex-shrink: 0;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: #7d748e;
}

.compose-result.tone-success .result-dot {
  background: var(--mc-success, #3d7d55);
}

.compose-result.tone-warning .result-dot {
  background: var(--mc-warning, #a96c12);
}

.compose-result.tone-error .result-dot {
  background: var(--mc-danger, #b84d3d);
}

.compose-result-head strong {
  color: #2b2438;
  font-family: var(--font-serif);
  font-size: 22px;
  line-height: 1.3;
}

.compose-result-detail {
  margin: 0;
  color: #554d66;
  font-size: 13.5px;
  line-height: 1.75;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.compose-result-meta {
  display: grid;
  gap: 8px;
  margin: 0;
  padding-top: 13px;
  border-top: 1px dashed #d9d0e2;
}

.compose-result-meta > div {
  display: grid;
  grid-template-columns: 75px minmax(0, 1fr);
  align-items: baseline;
  gap: 10px;
}

.compose-result-meta dt {
  color: #7d748e;
  font-size: 12px;
}

.compose-result-meta dd {
  margin: 0;
  color: #352e45;
  font-size: 12.5px;
  line-height: 1.65;
  overflow-wrap: anywhere;
}

.compose-result-meta .error-text {
  color: var(--mc-danger, #b84d3d);
  font-weight: 650;
}

.compose-result-note {
  margin: 0;
  color: #7d748e;
  font-size: 11.5px;
  line-height: 1.65;
}

/* ------------------------------ 底部操作条 ------------------------------ */

.compose-footer {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-height: 62px;
  padding: 10px 22px;
  background: linear-gradient(180deg, #fcfaf6 0%, #f8f4ed 100%);
}

.compose-footer-info {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 7px;
  min-width: 0;
  color: #6b627a;
  font-size: 12.5px;
}

.compose-footer-info .attachment-summary {
  overflow: hidden;
  font-weight: 650;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.compose-footer-info .footer-reading {
  flex-shrink: 0;
  color: var(--mc-warning, #a96c12);
  font-size: 11.5px;
}

.footer-status-dot {
  flex-shrink: 0;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: #7d748e;
}

.footer-status-dot.tone-success {
  background: var(--mc-success, #3d7d55);
}

.footer-status-dot.tone-warning {
  background: var(--mc-warning, #a96c12);
}

.footer-status-dot.tone-error {
  background: var(--mc-danger, #b84d3d);
}

.footer-status-dot.tone-info {
  background: #6a55a6;
}

.compose-footer-info strong {
  flex-shrink: 0;
  color: #2b2438;
  font-size: 13px;
}

.footer-separator {
  color: #b3aabd;
}

.footer-subject {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.compose-footer-actions {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  gap: 9px;
}

.compose-send-btn {
  --n-color: #6753a4 !important;
  --n-color-hover: #7560b4 !important;
  --n-color-pressed: #54418d !important;
  --n-color-focus: #7560b4 !important;
  --n-border: 1px solid #6753a4 !important;
  --n-border-hover: 1px solid #7560b4 !important;
  --n-border-pressed: 1px solid #54418d !important;
  --n-border-focus: 1px solid #7560b4 !important;
  --n-text-color: #ffffff !important;
  --n-text-color-hover: #ffffff !important;
  --n-text-color-pressed: #ffffff !important;
  --n-text-color-focus: #ffffff !important;
  min-width: 106px;
  border-radius: 10px;
  font-weight: 750;
  box-shadow: 0 8px 18px rgba(103, 83, 164, 0.24);
}

@media (max-width: 640px) {
  .compose-overlay {
    padding: 0;
  }

  .mail-composer {
    width: 100vw;
    height: 100dvh;
    max-height: 100dvh;
    border-radius: 0;
  }

  .compose-header {
    min-height: 54px;
    padding: 8px 12px 8px 16px;
  }

  .compose-header-badge {
    display: none;
  }
}

@media (prefers-reduced-motion: reduce) {
  .compose-window-enter-active,
  .compose-window-leave-active {
    transition: none;
  }
}

@media (max-width: 760px) {
  .compose-form {
    padding: 12px 14px 14px;
  }

  .compose-footer {
    padding: 10px 14px;
  }

  .compose-footer-info .footer-reading {
    display: none;
  }
}

@media (max-width: 560px) {
  .compose-form {
    padding: 10px 12px 12px;
    gap: 8px;
  }

  .compose-mode-chip {
    display: none;
  }

  .compose-address-row,
  .compose-subject-row {
    padding: 0 9px;
    gap: 6px;
  }

  .compose-address-row > label,
  .compose-subject-row > label {
    flex-basis: 42px;
    font-size: 12.5px;
  }

  .address-toggle {
    padding: 3px 6px;
  }

  .editor-toolbar {
    padding: 5px 6px;
    gap: 3px 1px;
  }

  .toolbar-divider {
    display: none;
  }

  .tool-btn {
    width: 29px;
    height: 29px;
  }

  .toolbar-select {
    height: 29px;
  }

  .select-block {
    width: 78px;
  }

  .select-family {
    width: 94px;
  }

  .select-size {
    width: 66px;
  }

  .mail-editor {
    padding: 14px 14px 18px;
  }

  .attachments-head {
    flex-wrap: wrap;
    gap: 4px 8px;
  }

  .attachments-add-button {
    margin-left: auto;
  }

  .compose-footer {
    flex-wrap: wrap;
    gap: 6px 10px;
    padding: 8px 12px;
  }

  .compose-footer-info {
    flex-basis: 100%;
    font-size: 11.5px;
  }

  .compose-footer-actions {
    width: 100%;
    justify-content: flex-end;
  }

  .compose-result {
    margin: 14px;
    padding: 14px;
  }
}
</style>
