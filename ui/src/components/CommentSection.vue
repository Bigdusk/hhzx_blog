<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch } from 'vue'
import {
  ChatbubbleEllipsesOutline,
  CloseOutline,
  PaperPlaneOutline,
  RefreshOutline,
} from '@vicons/ionicons5'
import UserAvatar from '@/components/UserAvatar.vue'
import { commentApi } from '@/api'
import { useAuthStore } from '@/stores/auth'
import type { CaptchaData, CommentItem, PageData } from '@/types'
import { formatDateTime, safeHttpUrl } from '@/utils/format'
import { dialog, message } from '@/utils/feedback'

const props = defineProps<{ articleId: number }>()
const authStore = useAuthStore()
const PAGE_SIZE = 10
const TOKEN_KEY = 'hhzx_blog_comment_tokens'

const comments = ref<PageData<CommentItem>>({ items: [], total: 0, page: 1, size: PAGE_SIZE })
const loading = ref(true)
const sending = ref(false)
const page = ref(1)
const replyTarget = ref<CommentItem | null>(null)
const contentInput = ref<{ focus: () => void } | null>(null)
const pendingNotice = ref('')
const editingId = ref<number | null>(null)
const editContent = ref('')
const savingEdit = ref(false)
const captcha = ref<CaptchaData>({ captcha_id: '', question: '', required: false, expires_in_seconds: 600 })
const form = reactive({
  qq: localStorage.getItem('hhzx_blog_comment_qq') || '',
  web_url: localStorage.getItem('hhzx_blog_comment_url') || '',
  content: '',
  captcha_answer: '',
})

const totalPages = computed(() => Math.max(1, Math.ceil(comments.value.total / PAGE_SIZE)))
let commentsGeneration = 0

function loadTokens(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(TOKEN_KEY) || '{}') as Record<string, string>
  } catch {
    return {}
  }
}

function tokenFor(id: number): string | undefined {
  return loadTokens()[String(id)]
}

function rememberToken(id: number, token?: string) {
  if (!token) return
  const tokens = loadTokens()
  tokens[String(id)] = token
  localStorage.setItem(TOKEN_KEY, JSON.stringify(tokens))
}

function forgetToken(id: number) {
  const tokens = loadTokens()
  delete tokens[String(id)]
  localStorage.setItem(TOKEN_KEY, JSON.stringify(tokens))
}

function canManage(comment: CommentItem): boolean {
  return comment.can_manage || Boolean(tokenFor(comment.id))
}

async function loadCaptcha() {
  try {
    captcha.value = await commentApi.captcha()
    form.captcha_answer = ''
  } catch {
    captcha.value = { captcha_id: '', question: '', required: false, expires_in_seconds: 600 }
  }
}

async function loadComments() {
  const generation = ++commentsGeneration
  loading.value = true
  try {
    const result = await commentApi.list(props.articleId, { page: page.value, size: PAGE_SIZE })
    if (generation !== commentsGeneration) return
    comments.value = result
  } catch {
    if (generation !== commentsGeneration) return
    comments.value = { items: [], total: 0, page: page.value, size: PAGE_SIZE }
  } finally {
    if (generation === commentsGeneration) loading.value = false
  }
}

onMounted(() => {
  loadComments()
  loadCaptcha()
})
watch(
  () => props.articleId,
  () => {
    page.value = 1
    loadComments()
    loadCaptcha()
  },
)

function changePage(nextPage: number) {
  page.value = nextPage
  loadComments()
}

function startReply(comment: CommentItem) {
  replyTarget.value = comment
  nextTick(() => {
    contentInput.value?.focus()
    document.querySelector('.comment-form')?.scrollIntoView({ behavior: 'smooth', block: 'center' })
  })
}

function cancelReply() {
  replyTarget.value = null
}

async function submitComment() {
  if (sending.value) return
  const content = form.content.trim()
  const qq = form.qq.trim()
  const webUrl = form.web_url.trim()
  if (!/^\d{5,15}$/.test(qq)) {
    message.warning('请填写 5 到 15 位数字的 QQ 号')
    return
  }
  if (!content) {
    message.warning('留言内容不能为空')
    return
  }
  if (content.length > 1000) {
    message.warning('留言内容不能超过 1000 个字符')
    return
  }
  if (webUrl && !/^https?:\/\//i.test(webUrl)) {
    message.warning('网址需要以 http:// 或 https:// 开头')
    return
  }
  if (captcha.value.required && !form.captcha_answer.trim()) {
    message.warning('请先回答验证码问题')
    return
  }

  sending.value = true
  try {
    const created = await commentApi.create(props.articleId, {
      qq,
      web_url: webUrl || null,
      content,
      parent_id: replyTarget.value?.id ?? null,
      captcha_id: captcha.value.required ? captcha.value.captcha_id : null,
      captcha_answer: captcha.value.required ? form.captcha_answer.trim() : null,
    })
    rememberToken(created.id, created.manage_token)
    if (created.status === 0) {
      pendingNotice.value = '留言已提交，审核通过后才会公开展示。'
      message.success('留言已提交，等待管理员审核')
    } else {
      pendingNotice.value = ''
      message.success(replyTarget.value ? '回复成功' : '留言成功')
    }
    form.content = ''
    replyTarget.value = null
    localStorage.setItem('hhzx_blog_comment_qq', qq)
    localStorage.setItem('hhzx_blog_comment_url', webUrl)
    await Promise.all([loadComments(), loadCaptcha()])
  } finally {
    sending.value = false
  }
}

function startEdit(comment: CommentItem) {
  editingId.value = comment.id
  editContent.value = comment.content
}

async function saveEdit(comment: CommentItem) {
  if (savingEdit.value) return
  if (!editContent.value.trim()) {
    message.warning('留言内容不能为空')
    return
  }
  savingEdit.value = true
  try {
    const updated = await commentApi.edit(comment.id, {
      content: editContent.value.trim(),
      manage_token: tokenFor(comment.id),
    })
    if (updated.status === 0) {
      pendingNotice.value = '修改已提交，审核通过后才会公开展示。'
      message.success('修改已提交，等待管理员审核')
    } else {
      pendingNotice.value = ''
      message.success('留言已更新')
    }
    editingId.value = null
    await loadComments()
  } finally {
    savingEdit.value = false
  }
}

function withdrawComment(comment: CommentItem) {
  dialog.warning({
    title: '撤回留言',
    content: '确定撤回这条留言吗？如果它是主评论，下面的回复也会一并删除。',
    positiveText: '确认撤回',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await commentApi.withdraw(comment.id, tokenFor(comment.id))
        forgetToken(comment.id)
        message.success('留言已撤回')
        if (comments.value.items.length === 1 && page.value > 1) page.value -= 1
        await loadComments()
      } catch {
        // Interceptor displays the error.
      }
    },
  })
}
</script>

<template>
  <section id="comments" class="comments-section glass-card">
    <div class="comments-heading">
      <div>
        <p class="eyebrow">DISCUSSION</p>
        <h2>留言 <span>{{ comments.total }}</span></h2>
      </div>
      <p class="comments-tip">
        {{ authStore.isAuthenticated ? `当前以「${authStore.displayName}」身份留言` : '无需登录即可留言，请文明交流。' }}
      </p>
    </div>

    <form class="comment-form" @submit.prevent="submitComment">
      <div v-if="replyTarget" class="reply-banner">
        <span>回复 <strong>@{{ replyTarget.author_name }}</strong>：{{ replyTarget.content.slice(0, 40) }}{{ replyTarget.content.length > 40 ? '…' : '' }}</span>
        <button type="button" aria-label="取消回复" @click="cancelReply"><n-icon :component="CloseOutline" /></button>
      </div>

      <n-input
        ref="contentInput"
        v-model:value="form.content"
        type="textarea"
        :autosize="{ minRows: 3, maxRows: 7 }"
        maxlength="1000"
        show-count
        :placeholder="replyTarget ? `回复 @${replyTarget.author_name}…` : '写下你的想法…'"
      />

      <div class="comment-form-footer">
        <div class="comment-fields">
          <n-input v-model:value="form.qq" placeholder="QQ 号（用于显示头像）" maxlength="15" />
          <n-input v-model:value="form.web_url" placeholder="个人网址（选填）" maxlength="255" />
        </div>
        <div v-if="captcha.required" class="captcha-box">
          <span class="captcha-question">{{ captcha.question }}</span>
          <n-input v-model:value="form.captcha_answer" placeholder="答案" maxlength="4" style="width: 82px" />
          <button type="button" class="captcha-refresh" title="换一题" @click="loadCaptcha"><n-icon :component="RefreshOutline" /></button>
        </div>
        <n-button type="primary" attr-type="submit" :loading="sending">
          <template #icon><n-icon :component="PaperPlaneOutline" /></template>
          {{ replyTarget ? '发布回复' : '发布留言' }}
        </n-button>
      </div>
    </form>

    <div v-if="pendingNotice" class="pending-notice">{{ pendingNotice }}</div>

    <n-spin :show="loading">
      <div v-if="comments.items.length" class="comment-list">
        <article v-for="comment in comments.items" :key="comment.id" class="comment-thread">
          <div class="comment-item">
            <UserAvatar :qq="comment.qq" :name="comment.author_name" :size="42" />
            <div class="comment-main">
              <div class="comment-meta">
                <strong>{{ comment.author_name }}</strong>
                <span>{{ formatDateTime(comment.created_at) }}</span>
                <a
                  v-if="safeHttpUrl(comment.web_url)"
                  :href="safeHttpUrl(comment.web_url)"
                  target="_blank"
                  rel="noopener noreferrer nofollow"
                >主页</a>
                <button type="button" class="reply-button" @click="startReply(comment)">回复</button>
                <template v-if="canManage(comment)">
                  <button type="button" class="reply-button" @click="startEdit(comment)">编辑</button>
                  <button type="button" class="reply-button danger" @click="withdrawComment(comment)">撤回</button>
                </template>
              </div>
              <div v-if="editingId === comment.id" class="edit-box">
                <n-input v-model:value="editContent" type="textarea" :autosize="{ minRows: 2, maxRows: 5 }" maxlength="1000" />
                <div class="edit-actions">
                  <n-button size="small" type="primary" :loading="savingEdit" @click="saveEdit(comment)">保存修改</n-button>
                  <n-button size="small" quaternary @click="editingId = null">取消</n-button>
                </div>
              </div>
              <p v-else class="comment-content">{{ comment.content }}</p>
            </div>
          </div>

          <div v-if="comment.replies.length" class="reply-list">
            <div v-for="reply in comment.replies" :key="reply.id" class="comment-item reply-item">
              <UserAvatar :qq="reply.qq" :name="reply.author_name" :size="34" />
              <div class="comment-main">
                <div class="comment-meta">
                  <strong>{{ reply.author_name }}</strong>
                  <span class="reply-to">回复 @{{ comment.author_name }}</span>
                  <span>{{ formatDateTime(reply.created_at) }}</span>
                  <button type="button" class="reply-button" @click="startReply(reply)">回复</button>
                  <template v-if="canManage(reply)">
                    <button type="button" class="reply-button" @click="startEdit(reply)">编辑</button>
                    <button type="button" class="reply-button danger" @click="withdrawComment(reply)">撤回</button>
                  </template>
                </div>
                <div v-if="editingId === reply.id" class="edit-box">
                  <n-input v-model:value="editContent" type="textarea" :autosize="{ minRows: 2, maxRows: 4 }" maxlength="1000" />
                  <div class="edit-actions">
                    <n-button size="small" type="primary" :loading="savingEdit" @click="saveEdit(reply)">保存修改</n-button>
                    <n-button size="small" quaternary @click="editingId = null">取消</n-button>
                  </div>
                </div>
                <p v-else class="comment-content">{{ reply.content }}</p>
              </div>
            </div>
          </div>
        </article>
      </div>

      <div v-else-if="!loading" class="comment-empty">
        <n-icon :size="34" :component="ChatbubbleEllipsesOutline" />
        <strong>还没有留言</strong>
        <span>来做第一个留下想法的人吧。</span>
      </div>
    </n-spin>

    <div v-if="comments.total > PAGE_SIZE" class="pagination-row">
      <n-pagination :page="page" :page-count="totalPages" round @update:page="changePage" />
    </div>
  </section>
</template>

<style scoped>
.comments-section {
  margin-top: 28px;
  padding: 30px;
}

.comments-heading {
  display: flex;
  align-items: end;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 20px;
}

.comments-heading h2 {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 4px 0 0;
  font-family: var(--font-serif);
  font-size: 28px;
}

.comments-heading h2 span {
  display: inline-grid;
  place-items: center;
  min-width: 27px;
  height: 25px;
  padding: 0 8px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-sans);
  font-size: 13px;
}

.comments-tip {
  margin: 0;
  color: var(--muted);
  font-size: 13px;
}

.comment-form {
  padding: 16px;
  margin-bottom: 18px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--surface-soft);
}

.reply-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 12px;
  margin-bottom: 10px;
  border-radius: 9px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 13px;
}

.reply-banner button {
  display: inline-grid;
  place-items: center;
  padding: 2px;
  border: 0;
  color: inherit;
  background: transparent;
  cursor: pointer;
}

.comment-form-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 12px;
  flex-wrap: wrap;
}

.comment-fields {
  display: flex;
  flex: 1;
  gap: 10px;
  min-width: 260px;
}

.comment-fields :deep(.n-input) {
  flex: 1;
}

.captcha-box {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 4px 8px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--surface);
}

.captcha-question {
  color: var(--text-soft);
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 700;
  white-space: nowrap;
}

.captcha-refresh {
  display: inline-grid;
  place-items: center;
  width: 26px;
  height: 26px;
  padding: 0;
  border: 0;
  border-radius: 7px;
  color: var(--muted);
  background: transparent;
  cursor: pointer;
}

.captcha-refresh:hover {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.pending-notice {
  padding: 10px 13px;
  margin-bottom: 16px;
  border: 1px solid color-mix(in srgb, var(--accent) 45%, var(--line));
  border-radius: 10px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 13px;
}

.comment-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.comment-thread {
  padding: 18px 0;
  border-top: 1px solid var(--line);
}

.comment-thread:first-child {
  border-top: 0;
  padding-top: 6px;
}

.comment-item {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}

.comment-main {
  flex: 1;
  min-width: 0;
}

.comment-meta {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  color: var(--muted);
  font-size: 12.5px;
}

.comment-meta strong {
  color: var(--text);
  font-size: 14px;
}

.comment-meta a {
  color: var(--accent-strong);
}

.reply-to {
  color: var(--muted);
}

.reply-button {
  padding: 0;
  border: 0;
  color: var(--accent-strong);
  background: transparent;
  font-size: 12.5px;
  font-weight: 650;
  cursor: pointer;
}

.reply-button.danger {
  color: var(--danger);
}

.comment-content {
  margin: 8px 0 0;
  color: var(--text-soft);
  line-height: 1.75;
  white-space: pre-wrap;
  word-break: break-word;
}

.edit-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 8px;
}

.edit-actions {
  display: flex;
  gap: 7px;
}

.reply-list {
  display: flex;
  flex-direction: column;
  gap: 15px;
  padding: 15px 16px 2px;
  margin: 14px 0 0 54px;
  border-left: 2px solid var(--accent);
  border-radius: 0 12px 12px 0;
  background: var(--surface-soft);
}

.reply-item {
  padding-bottom: 2px;
}

.comment-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 34px 16px 12px;
  color: var(--muted);
  text-align: center;
}

.comment-empty strong {
  margin-top: 5px;
  color: var(--text);
}

@media (max-width: 640px) {
  .comments-section {
    padding: 20px 17px;
    border-radius: 16px;
  }

  .comments-heading {
    align-items: flex-start;
    flex-direction: column;
  }

  .comment-fields {
    flex-direction: column;
  }

  .comment-form-footer {
    align-items: stretch;
  }

  .reply-list {
    margin-left: 16px;
    padding: 12px 11px 2px;
  }
}
</style>
