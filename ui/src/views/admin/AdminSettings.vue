<script setup lang="ts">
import { computed, onMounted, reactive, ref, type CSSProperties } from 'vue'
import {
  CloudUploadOutline,
  ImageOutline,
  InformationCircleOutline,
  SaveOutline,
  TrashOutline,
} from '@vicons/ionicons5'
import UserAvatar from '@/components/UserAvatar.vue'
import ThemeColorSwatches from '@/components/ThemeColorSwatches.vue'
import { backupApi, fileApi, settingsApi } from '@/api'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import type { SiteSettings } from '@/types'
import { safeHttpUrl } from '@/utils/format'
import { contrastText, normalizeHex } from '@/utils/themeColor'
import { dialog, message } from '@/utils/feedback'
import catLeft from '@/assets/img/cat-left.png'
import catRight from '@/assets/img/cat-right.png'

type ImageField = 'hero_background_image' | 'hero_left_image' | 'hero_right_image' | 'author_avatar'

const appStore = useAppStore()
const auth = useAuthStore()
const loading = ref(true)
const saving = ref(false)
const uploadingField = ref<ImageField | null>(null)
const uploadInput = ref<HTMLInputElement | null>(null)
const uploadTarget = ref<ImageField>('hero_background_image')
const importingBackup = ref(false)
const backupInput = ref<HTMLInputElement | null>(null)
const footerHtmlPlaceholder = [
  '例如：',
  '<div style="display:flex;justify-content:center;gap:8px"><a href="https://example.com">友情链接</a></div>',
  '<script>/* 统计代码 */<\/script>',
].join('\n')

const form = reactive<SiteSettings>({
  site_name: '',
  site_description: '',
  hero_badge: '',
  hero_title: '',
  hero_quote: '',
  hero_description: '',
  hero_button_text: '',
  hero_background_image: '',
  hero_left_image: '',
  hero_right_image: '',
  author_name: '',
  author_avatar: '',
  author_bio: '',
  footer_text: '',
  footer_html: '',
  icp: '',
  comment_require_approval: false,
  theme_color: '#d6a01c',
})

const canUpload = computed(() => auth.hasPermission('file:upload'))
const quoteLines = computed(() =>
  form.hero_quote
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean),
)
const heroBackgroundPreview = computed(() => safeHttpUrl(form.hero_background_image))
const heroLeftPreview = computed(() => safeHttpUrl(form.hero_left_image) || catLeft)
const heroRightPreview = computed(() => safeHttpUrl(form.hero_right_image) || catRight)
const isCustomLeft = computed(() => Boolean(safeHttpUrl(form.hero_left_image)))
const isCustomRight = computed(() => Boolean(safeHttpUrl(form.hero_right_image)))
const themePreviewContrast = computed(() => contrastText(form.theme_color))

const heroPreviewStyle = computed<CSSProperties>(() => {
  if (!heroBackgroundPreview.value) return {}
  return {
    backgroundImage: `linear-gradient(150deg, rgba(35, 45, 37, 0.9), rgba(21, 28, 23, 0.9)), url('${heroBackgroundPreview.value}')`,
    backgroundSize: 'cover',
    backgroundPosition: 'center',
  }
})

onMounted(async () => {
  try {
    const settings = await settingsApi.get()
    Object.assign(form, settings)
  } finally {
    loading.value = false
  }
})

function triggerUpload(field: ImageField) {
  uploadTarget.value = field
  uploadInput.value?.click()
}

async function onImageSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  const field = uploadTarget.value
  uploadingField.value = field
  try {
    const result = await fileApi.upload(file)
    form[field] = result.url
    message.success('图片已上传，记得保存设置')
  } finally {
    uploadingField.value = null
    input.value = ''
  }
}

function clearImage(field: ImageField) {
  form[field] = ''
}

function setThemeColor(value: string) {
  form.theme_color = value
}

async function saveSettings() {
  if (!form.site_name.trim() || !form.hero_title.trim() || !form.author_name.trim()) {
    message.warning('站点名称、首页标题与博主名称不能为空')
    return
  }
  if (form.hero_quote.length > 300 || form.hero_description.length > 300 || form.author_bio.length > 300) {
    message.warning('首页引言、首页描述和博主简介不能超过 300 个字符')
    return
  }
  if (form.footer_html.length > 20000) {
    message.warning('页脚 HTML 不能超过 20000 个字符')
    return
  }
  const themeColor = normalizeHex(form.theme_color)
  if (!themeColor) {
    message.warning('主题颜色格式不正确，请重新选择')
    return
  }
  form.theme_color = themeColor
  saving.value = true
  try {
    const updated = await settingsApi.update({
      ...form,
      site_name: form.site_name.trim(),
      hero_title: form.hero_title.trim(),
      author_name: form.author_name.trim(),
      theme_color: themeColor,
    })
    appStore.setSettings(updated)
    Object.assign(form, updated)
    document.title = `站点设置 - ${updated.site_name}`
    message.success('站点设置已保存并立即生效')
  } finally {
    saving.value = false
  }
}

async function exportBackup() {
  const payload = await backupApi.export()
  const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = `hhzx-blog-backup-${new Date().toISOString().slice(0, 10)}.json`
  anchor.click()
  URL.revokeObjectURL(url)
  message.success('备份文件已导出（包含站点设置、分类、文章与评论，不含密码和用户表）')
}

async function onBackupSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  if (!file) return
  let data: Record<string, unknown>
  try {
    data = JSON.parse(await file.text()) as Record<string, unknown>
  } catch {
    message.error('备份文件不是合法的 JSON')
    return
  }
  dialog.warning({
    title: '导入备份',
    content: '导入会把备份中的站点设置写入当前站点，并合并分类、标签、文章和评论；同标题文章会跳过。确定继续吗？',
    positiveText: '确认导入',
    negativeText: '取消',
    onPositiveClick: async () => {
      importingBackup.value = true
      try {
        const result = await backupApi.import(data)
        message.success(`导入完成：新增 ${result.articles_created} 篇文章、${result.categories_created} 个分类、${result.comments_created} 条评论`)
        appStore.fetchSettings(true)
        const settings = await settingsApi.get()
        Object.assign(form, settings)
      } finally {
        importingBackup.value = false
      }
    },
  })
}
</script>

<template>
  <div class="admin-page">
    <div class="page-head">
      <div>
        <h1>站点设置</h1>
        <p>修改站点名称、首页文案与装饰封面、页脚内容和自定义 HTML，保存后立即同步到博客前台。</p>
      </div>
      <n-button type="primary" size="large" :loading="saving" :disabled="loading" @click="saveSettings">
        <template #icon><n-icon :component="SaveOutline" /></template>
        保存设置
      </n-button>
    </div>

    <input
      ref="uploadInput"
      type="file"
      accept="image/jpeg,image/png,image/gif,image/webp"
      hidden
      @change="onImageSelected"
    />

    <n-spin :show="loading">
      <div class="settings-layout">
        <div class="settings-forms">
          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>站点信息</h2>
            </div>
            <div class="field-grid">
              <div>
                <label class="field-label">站点名称</label>
                <n-input v-model:value="form.site_name" maxlength="40" show-count placeholder="Hhzx Blog" />
                <p class="field-hint">显示在顶部导航、页脚、登录页和浏览器标题中。</p>
              </div>
              <div>
                <label class="field-label">备案信息（选填）</label>
                <n-input v-model:value="form.icp" maxlength="80" placeholder="例如：京ICP备xxxxxxxx号" />
              </div>
            </div>
            <div class="field-block">
              <label class="field-label">站点描述 <span>用于搜索摘要与站点介绍</span></label>
              <n-input
                v-model:value="form.site_description"
                maxlength="160"
                show-count
                placeholder="一句话介绍这个博客"
              />
            </div>
            <div class="field-block">
              <label class="field-label">页脚文字</label>
              <n-input v-model:value="form.footer_text" maxlength="160" show-count placeholder="显示在网站底部" />
            </div>
          </section>

          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>主题颜色</h2>
              <span class="panel-tip">站点默认</span>
            </div>
            <p class="section-hint">
              选择全站统一的强调色，会同步应用到按钮、链接、导航高亮、头像标记、首页点缀与后台控件；浅色和深色模式会自动生成对应的明暗与文字对比色。主题颜色仅管理员可在后台修改，保存后对所有访客生效。
            </p>
            <div class="theme-setting-row">
              <ThemeColorSwatches :model-value="form.theme_color" show-labels @update:model-value="setThemeColor" />
              <div class="theme-preview" :style="{ background: form.theme_color, color: themePreviewContrast }">
                <span>示例按钮</span>
                <strong>{{ form.theme_color }}</strong>
              </div>
            </div>
            <p class="field-hint">默认使用「琥珀黄」<code>#d6a01c</code>，也可选择其余 7 个预设或自定义取色。需要 <code>settings:manage</code> 权限的管理员才能修改，保存设置后全站立即生效。</p>
          </section>

          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>首页首屏文案</h2>
            </div>
            <div class="field-grid">
              <div>
                <label class="field-label">顶部小标题</label>
                <n-input
                  v-model:value="form.hero_badge"
                  maxlength="80"
                  show-count
                  placeholder="A PERSONAL BLOG · SINCE 2024"
                />
              </div>
              <div>
                <label class="field-label">主标题</label>
                <n-input v-model:value="form.hero_title" maxlength="60" show-count placeholder="Hello world" />
              </div>
            </div>
            <div class="field-grid">
              <div>
                <label class="field-label">首页描述</label>
                <n-input
                  v-model:value="form.hero_description"
                  maxlength="300"
                  show-count
                  placeholder="显示在主标题与引言下方"
                />
              </div>
              <div>
                <label class="field-label">主按钮文字</label>
                <n-input
                  v-model:value="form.hero_button_text"
                  maxlength="20"
                  show-count
                  placeholder="开始阅读"
                />
                <p class="field-hint">按钮会滚动到下方文章列表；留空时使用「开始阅读」。</p>
              </div>
            </div>
            <div class="field-block">
              <label class="field-label">诗句 / 引言 <span>每一行会单独显示，留空则不显示</span></label>
              <n-input
                v-model:value="form.hero_quote"
                type="textarea"
                :autosize="{ minRows: 3, maxRows: 6 }"
                maxlength="300"
                show-count
                placeholder="写一句喜欢的话，或者留下空白…"
              />
            </div>
          </section>

          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>首页装饰封面</h2>
              <span class="panel-tip">JPG / PNG / GIF / WebP</span>
            </div>
            <p class="section-hint">
              可以上传任意封面图，也可以直接填写图片地址。左右装饰图留空时会使用内置的猫咪插画；背景装饰图会以柔和的透明度铺在首页首屏后方。
            </p>

            <div class="image-card background-card">
              <div
                class="background-preview"
                :class="{ empty: !heroBackgroundPreview }"
                :style="heroBackgroundPreview ? { backgroundImage: `url('${heroBackgroundPreview}')` } : undefined"
              >
                <span v-if="!heroBackgroundPreview"><n-icon :size="26" :component="ImageOutline" /> 未设置背景装饰图</span>
                <small v-else>背景装饰图预览</small>
              </div>
              <div class="image-card-fields">
                <div>
                  <label class="field-label">首页背景装饰图 <span>选填</span></label>
                  <p class="field-hint">推荐横图，如 1920×900；会自动降低透明度，不遮挡文字。</p>
                </div>
                <div class="image-input-row">
                  <n-input v-model:value="form.hero_background_image" placeholder="/uploads/… 或 https://…" clearable />
                  <n-button
                    v-if="canUpload"
                    secondary
                    :loading="uploadingField === 'hero_background_image'"
                    @click="triggerUpload('hero_background_image')"
                  >
                    <template #icon><n-icon :component="CloudUploadOutline" /></template>
                    上传
                  </n-button>
                  <n-button
                    v-if="form.hero_background_image"
                    quaternary
                    type="error"
                    @click="clearImage('hero_background_image')"
                  >
                    <template #icon><n-icon :component="TrashOutline" /></template>
                    清除
                  </n-button>
                </div>
              </div>
            </div>

            <div class="decor-grid">
              <div class="image-card decor-card">
                <div class="decor-preview">
                  <img :src="heroLeftPreview" alt="左侧装饰图预览" />
                  <span class="preview-badge">{{ isCustomLeft ? '自定义' : '内置默认' }}</span>
                </div>
                <label class="field-label">左侧装饰图</label>
                <n-input v-model:value="form.hero_left_image" placeholder="留空使用内置插画" clearable size="small" />
                <div class="decor-actions">
                  <n-button
                    v-if="canUpload"
                    size="small"
                    secondary
                    :loading="uploadingField === 'hero_left_image'"
                    @click="triggerUpload('hero_left_image')"
                  >
                    <template #icon><n-icon :component="CloudUploadOutline" /></template>
                    上传替换
                  </n-button>
                  <n-button
                    v-if="form.hero_left_image"
                    size="small"
                    quaternary
                    type="error"
                    @click="clearImage('hero_left_image')"
                  >
                    恢复默认
                  </n-button>
                </div>
              </div>

              <div class="image-card decor-card">
                <div class="decor-preview">
                  <img :src="heroRightPreview" alt="右侧装饰图预览" />
                  <span class="preview-badge">{{ isCustomRight ? '自定义' : '内置默认' }}</span>
                </div>
                <label class="field-label">右侧装饰图</label>
                <n-input v-model:value="form.hero_right_image" placeholder="留空使用内置插画" clearable size="small" />
                <div class="decor-actions">
                  <n-button
                    v-if="canUpload"
                    size="small"
                    secondary
                    :loading="uploadingField === 'hero_right_image'"
                    @click="triggerUpload('hero_right_image')"
                  >
                    <template #icon><n-icon :component="CloudUploadOutline" /></template>
                    上传替换
                  </n-button>
                  <n-button
                    v-if="form.hero_right_image"
                    size="small"
                    quaternary
                    type="error"
                    @click="clearImage('hero_right_image')"
                  >
                    恢复默认
                  </n-button>
                </div>
              </div>
            </div>
          </section>

          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>页脚 HTML 注入</h2>
              <span class="panel-tip">仅超级管理员（通配符 `*`）可编辑</span>
            </div>
            <div class="html-warning">
              <n-icon :size="18" :component="InformationCircleOutline" />
              <span>这里的内容会原样输出到公开页面底部并可执行脚本。为避免“站点设置”委托权限变成超级管理员权限，只有通配符超级管理员可以修改；其他设置管理员可查看但不能保存改动。</span>
            </div>
            <label class="field-label">自定义页脚 HTML（选填）</label>
            <n-input
              v-model:value="form.footer_html"
              class="footer-html-input"
              type="textarea"
              :autosize="{ minRows: 7, maxRows: 15 }"
              maxlength="20000"
              show-count
              :placeholder="footerHtmlPlaceholder"
              :disabled="!auth.isAdmin"
            />
            <p class="field-hint">留空则不显示。仅超级管理员可修改；保存后立即生效。</p>
          </section>

          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>博主信息</h2>
            </div>
            <div class="author-settings-row">
              <UserAvatar :src="form.author_avatar" :name="form.author_name" :size="62" />
              <div class="avatar-field">
                <label class="field-label">头像地址</label>
                <div class="avatar-input-row">
                  <n-input v-model:value="form.author_avatar" placeholder="/uploads/… 或 https://…" clearable />
                  <n-button
                    v-if="canUpload"
                    secondary
                    :loading="uploadingField === 'author_avatar'"
                    @click="triggerUpload('author_avatar')"
                  >
                    <template #icon><n-icon :component="CloudUploadOutline" /></template>
                    上传头像
                  </n-button>
                </div>
              </div>
            </div>
            <div class="field-grid">
              <div>
                <label class="field-label">博主名称</label>
                <n-input v-model:value="form.author_name" maxlength="40" show-count />
              </div>
              <div>
                <label class="field-label">简介</label>
                <n-input v-model:value="form.author_bio" maxlength="300" show-count placeholder="一句话介绍自己" />
              </div>
            </div>
          </section>

          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>评论互动</h2>
            </div>
            <div class="switch-row">
              <div>
                <strong>留言先审后发</strong>
                <p class="field-hint">开启后，新留言会进入「待审核」状态，管理员在评论管理中通过后才会公开展示。验证码由服务端配置 <code>COMMENT_CAPTCHA=true</code> 控制。</p>
              </div>
              <n-switch v-model:value="form.comment_require_approval" />
            </div>
          </section>

          <section class="admin-panel form-panel">
            <div class="admin-panel-title">
              <h2>数据备份与恢复</h2>
              <span class="panel-tip">JSON 格式</span>
            </div>
            <p class="section-hint">备份包含站点设置、分类、标签、文章（含 SEO 与版本外的正文）及评论，不包含用户、角色权限与媒体文件。导入采用合并模式，不会覆盖已有文章。</p>
            <div class="backup-actions">
              <n-button secondary @click="exportBackup">导出备份</n-button>
              <input ref="backupInput" type="file" accept="application/json,.json" hidden @change="onBackupSelected" />
              <n-button secondary type="primary" :loading="importingBackup" @click="backupInput?.click()">导入备份</n-button>
            </div>
          </section>
        </div>

        <aside class="preview-column">
          <div class="admin-panel preview-panel">
            <div class="admin-panel-title">
              <h2>首页实时预览</h2>
            </div>
            <div class="mini-hero" :style="heroPreviewStyle">
              <div class="mini-hero-art left"><img :src="heroLeftPreview" alt="" /></div>
              <div class="mini-hero-art right"><img :src="heroRightPreview" alt="" /></div>
              <div class="mini-hero-content">
                <p v-if="form.hero_badge">{{ form.hero_badge }}</p>
                <h3>{{ form.hero_title || 'Hello world' }}</h3>
                <span class="mini-hero-line"></span>
                <div v-if="quoteLines.length" class="mini-quote">
                  <p v-for="(line, index) in quoteLines" :key="index">{{ line }}</p>
                </div>
                <small v-if="form.hero_description">{{ form.hero_description }}</small>
                <span class="mini-button">{{ form.hero_button_text.trim() || '开始阅读' }} →</span>
              </div>
            </div>
            <div class="preview-author">
              <UserAvatar :src="safeHttpUrl(form.author_avatar)" :name="form.author_name || 'Hhzx'" :size="46" />
              <div>
                <strong>{{ form.author_name || '博主名称' }}</strong>
                <p>{{ form.author_bio || '博主简介会显示在这里' }}</p>
              </div>
            </div>
            <div class="preview-footer">
              <strong>{{ form.site_name || '站点名称' }}</strong>
              <span>{{ form.footer_text }}</span>
              <small v-if="form.footer_html">页脚自定义 HTML：已填写 {{ form.footer_html.length }} 个字符</small>
            </div>
          </div>
        </aside>
      </div>
    </n-spin>
  </div>
</template>

<style scoped>
.settings-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 320px;
  gap: 20px;
  align-items: start;
}

.settings-forms {
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.form-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.form-panel .admin-panel-title {
  margin-bottom: 0;
}

.panel-tip {
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 400;
}

.field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 14px;
}

.field-block {
  display: block;
}

.field-label {
  display: block;
  margin-bottom: 6px;
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 700;
}

.field-label span {
  margin-left: 5px;
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 400;
}

.field-hint {
  margin: 6px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.6;
}

.section-hint {
  margin: -4px 0 0;
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.7;
}

.image-card {
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--surface-soft);
}

.background-card {
  padding: 14px;
}

.background-preview {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 138px;
  margin-bottom: 13px;
  overflow: hidden;
  border-radius: 11px;
  color: rgba(255, 248, 232, 0.8);
  background-color: #1e2720;
  background-position: center;
  background-size: cover;
  font-size: 12.5px;
}

.background-preview.empty {
  border: 1px dashed var(--line-strong);
  color: var(--muted);
  background:
    radial-gradient(circle at 30% 20%, rgba(240, 198, 90, 0.16), transparent 10rem),
    #1c251f;
}

.background-preview span {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}

.background-preview small {
  align-self: flex-end;
  margin: 0 10px 8px auto;
  padding: 3px 8px;
  border-radius: 99px;
  color: #fff6df;
  background: rgba(15, 20, 16, 0.58);
}

.image-card-fields {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.image-input-row,
.avatar-input-row {
  display: flex;
  gap: 8px;
}

.image-input-row :deep(.n-input),
.avatar-input-row :deep(.n-input) {
  flex: 1;
}

.decor-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
}

.decor-card {
  display: flex;
  flex-direction: column;
  gap: 9px;
  padding: 13px;
}

.decor-preview {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  height: 160px;
  overflow: hidden;
  border-radius: 11px;
  background:
    radial-gradient(circle at 50% 40%, rgba(240, 198, 90, 0.18), transparent 9rem),
    var(--surface);
}

.decor-preview img {
  max-width: 86%;
  max-height: 90%;
  object-fit: contain;
  filter: drop-shadow(0 10px 12px rgba(38, 31, 12, 0.12));
}

.preview-badge {
  position: absolute;
  top: 8px;
  right: 8px;
  padding: 2px 8px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 10.5px;
  font-weight: 700;
}

.decor-actions {
  display: flex;
  align-items: center;
  gap: 5px;
  min-height: 28px;
}

.html-warning {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 11px 13px;
  border: 1px solid color-mix(in srgb, var(--accent) 38%, var(--line));
  border-radius: 11px;
  color: var(--text-soft);
  background: var(--accent-soft);
  font-size: 12.5px;
  line-height: 1.7;
}

.html-warning :deep(svg) {
  flex: 0 0 auto;
  margin-top: 2px;
  color: var(--accent-strong);
}

.html-warning code {
  padding: 1px 5px;
  border-radius: 5px;
  color: var(--accent-strong);
  background: color-mix(in srgb, var(--surface) 65%, transparent);
  font-family: var(--font-mono);
  font-size: 11px;
}

.footer-html-input :deep(textarea) {
  font-family: var(--font-mono);
  font-size: 12.5px;
  line-height: 1.65;
}

.author-settings-row {
  display: flex;
  align-items: flex-end;
  gap: 14px;
}

.avatar-field {
  flex: 1;
  min-width: 0;
}

.preview-column {
  position: sticky;
  top: 98px;
}

.preview-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.mini-hero {
  position: relative;
  overflow: hidden;
  min-height: 288px;
  padding: 24px 34px;
  border-radius: 15px;
  color: #fff8e8;
  background:
    radial-gradient(circle at 85% 15%, rgba(240, 198, 90, 0.22), transparent 10rem),
    linear-gradient(150deg, #232d25, #151c17);
  text-align: center;
}

.mini-hero-art {
  position: absolute;
  bottom: 0;
  z-index: 0;
  width: 70px;
  height: 150px;
  pointer-events: none;
}

.mini-hero-art.left {
  left: -4px;
}

.mini-hero-art.right {
  right: -4px;
}

.mini-hero-art img {
  width: 100%;
  height: 100%;
  object-fit: contain;
  object-position: bottom;
  opacity: 0.88;
  filter: drop-shadow(0 8px 12px rgba(0, 0, 0, 0.24));
}

.mini-hero-content {
  position: relative;
  z-index: 1;
}

.mini-hero-content > p:first-child {
  margin: 0 0 8px;
  color: #eac366;
  font-size: 8px;
  font-weight: 800;
  letter-spacing: 0.13em;
  line-height: 1.5;
}

.mini-hero h3 {
  margin: 0;
  font-family: var(--font-serif);
  font-size: 27px;
  line-height: 1.22;
  overflow-wrap: anywhere;
  text-wrap: balance;
}

.mini-hero-line {
  display: block;
  width: 32px;
  height: 3px;
  margin: 11px auto;
  border-radius: 99px;
  background: #eac366;
}

.mini-quote p {
  margin: 0;
  color: rgba(255, 248, 232, 0.82);
  font-family: var(--font-serif);
  font-size: 12px;
  line-height: 1.72;
}

.mini-hero small {
  display: block;
  margin-top: 10px;
  color: rgba(255, 248, 232, 0.6);
  font-size: 11px;
  line-height: 1.6;
}

.mini-button {
  display: inline-flex;
  margin-top: 14px;
  padding: 6px 14px;
  border-radius: 99px;
  color: var(--accent-contrast);
  background: var(--accent);
  font-size: 10.5px;
  font-weight: 750;
}

.preview-author {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 12px;
  border-radius: 12px;
  background: var(--surface-soft);
}

.preview-author div {
  min-width: 0;
}

.preview-author strong {
  font-size: 13.5px;
}

.preview-author p {
  margin: 3px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.55;
}

.preview-footer {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding-top: 13px;
  border-top: 1px solid var(--line);
  font-size: 12px;
}

.preview-footer span {
  color: var(--muted);
}

.preview-footer small {
  margin-top: 4px;
  color: var(--accent-strong);
  font-size: 11px;
}

.switch-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
}

.switch-row strong {
  font-size: 13.5px;
}

.backup-actions {
  display: flex;
  gap: 9px;
  flex-wrap: wrap;
}

.theme-setting-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 20px;
  flex-wrap: wrap;
  padding: 15px 16px;
  margin-bottom: 10px;
  border: 1px solid var(--line);
  border-radius: 13px;
  background: var(--surface-soft);
}

.theme-preview {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  min-width: max-content;
  padding: 7px 13px;
  border-radius: 99px;
  box-shadow: var(--shadow-sm);
  font-size: 12px;
  font-weight: 750;
}

.theme-preview strong {
  padding-left: 9px;
  border-left: 1px solid color-mix(in srgb, currentColor 30%, transparent);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  opacity: 0.8;
}

@media (max-width: 1080px) {
  .settings-layout {
    grid-template-columns: 1fr;
  }

  .preview-column {
    position: static;
    order: -1;
  }
}

@media (max-width: 680px) {
  .field-grid,
  .decor-grid {
    grid-template-columns: 1fr;
  }

  .author-settings-row {
    align-items: flex-start;
    flex-direction: column;
  }

  .avatar-field {
    width: 100%;
  }

  .image-input-row,
  .avatar-input-row {
    flex-wrap: wrap;
  }
}
</style>
