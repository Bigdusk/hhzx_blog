<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  ArrowBackOutline,
  CheckmarkCircleOutline,
  RefreshOutline,
  SaveOutline,
  ServerOutline,
  ShieldCheckmarkOutline,
} from '@vicons/ionicons5'
import { mailboxApi } from '@/api'
import { message } from '@/utils/feedback'
import type { InboundSettingsUpdate, InboundSettingsView, InboundTlsMode, MailboxPolicy } from '@/types'

const router = useRouter()
const loading = ref(false)
const loadError = ref(false)
const saving = ref(false)
const status = ref<InboundSettingsView | null>(null)
const policy = ref<MailboxPolicy | null>(null)

const form = reactive<{
  enabled: boolean
  hostname: string
  max_message_mb: number | null
  max_recipients: number | null
  timeout_secs: number | null
}>({
  enabled: true,
  hostname: '',
  max_message_mb: 10,
  max_recipients: 25,
  timeout_secs: 60,
})

const mailboxDomain = computed(() => policy.value?.domain || 'example.com')
const mxHost = computed(() => form.hostname.trim() || `mail.${mailboxDomain.value}`)
const formDisabled = computed(() => saving.value || loading.value || loadError.value || !status.value)

function normalizeTlsMode(value: string | null | undefined): InboundTlsMode {
  return value === 'mandatory' || value === 'disabled' ? value : 'opportunistic'
}

function applySettings(settings: InboundSettingsView) {
  form.enabled = settings.enabled
  form.hostname = settings.hostname
  form.max_message_mb = settings.max_message_mb
  form.max_recipients = settings.max_recipients
  form.timeout_secs = settings.timeout_secs
}

async function loadSettings() {
  if (loading.value) return
  loading.value = true
  loadError.value = false
  try {
    const [inbound, mailboxPolicy] = await Promise.all([mailboxApi.inboundConfig(), mailboxApi.config()])
    status.value = inbound
    policy.value = mailboxPolicy
    applySettings(inbound)
  } catch {
    // Do not let the default form values masquerade as a loaded configuration.
    loadError.value = true
  } finally {
    loading.value = false
  }
}

onMounted(loadSettings)

async function saveSettings() {
  if (saving.value) return
  if (loadError.value || loading.value || !status.value) {
    message.warning('尚未成功加载当前收信配置，请先重试加载')
    return
  }
  const hostname = form.hostname.trim()
  if (!hostname) {
    message.warning('请填写对外收信主机名')
    return
  }
  if (form.max_message_mb === null || form.max_message_mb < 1 || form.max_message_mb > 50) {
    message.warning('单封邮件最大体积需在 1 到 50 MB 之间')
    return
  }
  if (form.max_recipients === null || form.max_recipients < 1 || form.max_recipients > 100) {
    message.warning('单封邮件最多收件人需在 1 到 100 之间')
    return
  }
  if (form.timeout_secs === null || form.timeout_secs < 10 || form.timeout_secs > 300) {
    message.warning('SMTP 会话超时需在 10 到 300 秒之间')
    return
  }

  const payload: InboundSettingsUpdate = {
    enabled: form.enabled,
    hostname,
    max_message_mb: form.max_message_mb,
    max_recipients: form.max_recipients,
    timeout_secs: form.timeout_secs,
    // 当前端口 25 为明文 ESMTP 收信，页面不再编辑证书或 TLS 模式；后端更新契约仍要求
    // tls_mode 字段，因此原样保留已加载的值，且不提交任何证书、私钥或 clear_tls。
    tls_mode: normalizeTlsMode(status.value.tls_mode),
  }

  saving.value = true
  try {
    const updated = await mailboxApi.updateInboundConfig(payload)
    status.value = updated
    applySettings(updated)
    message.success('收信设置已保存，内置 ESMTP 收信服务将立即应用新配置')
  } catch {
    // The HTTP interceptor displays server-side validation errors.
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="admin-page gateway-page">
    <div class="page-head">
      <div>
        <p class="eyebrow">BUILT-IN RUST MAIL</p>
        <h1>收信网关</h1>
        <p>在这里配置纯 Rust 内置 ESMTP 收信服务的收信开关、主机名与投递限制，外发邮件由 Lettre 负责；保存后服务立即应用新配置，无需编辑 <code>.env</code> 或重启 API 进程。</p>
      </div>
      <div class="head-actions">
        <n-button secondary @click="router.push('/admin/mailboxes')">
          <template #icon><n-icon :component="ArrowBackOutline" /></template>
          返回邮箱管理
        </n-button>
        <n-button secondary :loading="loading" @click="loadSettings">
          <template #icon><n-icon :component="RefreshOutline" /></template>
          刷新
        </n-button>
        <n-button type="primary" :loading="saving" :disabled="loadError || !status || loading || saving" @click="saveSettings">
          <template #icon><n-icon :component="SaveOutline" /></template>
          保存并应用
        </n-button>
      </div>
    </div>

    <div v-if="loadError" class="load-error-banner" role="alert">
      <div>
        <strong>收信设置加载失败</strong>
        <span>无法确认服务器上的当前配置，已禁用保存，避免用默认值覆盖现有设置。</span>
      </div>
      <n-button type="primary" secondary :loading="loading" @click="loadSettings">重试加载</n-button>
    </div>

    <section class="gateway-hero" :class="{ disabled: status && !status.enabled }">
      <span class="hero-icon"><n-icon :size="28" :component="ServerOutline" /></span>
      <div class="hero-main">
        <span class="hero-caption">收信链路</span>
        <strong>外部 MTA → 内置 ESMTP:25（明文） → 动态查询邮箱目录 → 我的收件箱</strong>
        <small>纯 Rust 内置 ESMTP 收信服务在 25 端口接收外部邮件，实时查询邮箱目录校验域名与收件地址，只投递到本站收件箱，不对外转发；外发邮件由 Lettre 通过 MX 直投或 SMTP 中继发送。</small>
      </div>
      <div class="hero-badges">
        <span class="status-badge" :class="{ off: status && !status.enabled, unknown: !status }">
          <n-icon :component="CheckmarkCircleOutline" />
          {{ status ? (status.enabled ? '收信已启用' : '收信已停用') : loadError ? '状态加载失败' : '正在读取收信状态' }}
        </span>
        <span class="status-badge neutral">
          <n-icon :component="ShieldCheckmarkOutline" />
          端口 25 明文 ESMTP
        </span>
      </div>
    </section>

    <div class="gateway-grid">
      <div class="gateway-main">
        <section class="admin-panel">
          <div class="panel-heading">
            <div>
              <p class="eyebrow">RECEIVING</p>
              <h2>收信开关与主机</h2>
            </div>
          </div>
          <div class="switch-card">
            <div>
              <strong>启用真实对外收信</strong>
              <small>关闭后纯 Rust 内置 ESMTP 收信服务停止监听 25 端口并拒收外部邮件；重新开启后立即恢复收信。邮箱地址本身不会被删除。</small>
            </div>
            <n-switch v-model:value="form.enabled" :disabled="formDisabled" />
          </div>
          <div class="field-block">
            <label for="mta-hostname">对外收信主机名（MX 主机名）</label>
            <n-input
              id="mta-hostname"
              v-model:value="form.hostname"
              size="large"
              placeholder="mail.example.com"
              :disabled="formDisabled"
            />
            <p class="field-hint">用于内置 ESMTP 收信服务的欢迎语与邮件 Received 头；请填写 MX 记录指向的完整域名，例如 <code>mail.example.com</code>。</p>
          </div>
        </section>

        <section class="admin-panel">
          <div class="panel-heading">
            <div>
              <p class="eyebrow">DELIVERY LIMITS</p>
              <h2>投递限制与会话</h2>
            </div>
          </div>
          <div class="limits-grid">
            <div class="limit-card">
              <label>单封邮件最大体积</label>
              <div class="number-row">
                <n-input-number v-model:value="form.max_message_mb" :min="1" :max="50" :disabled="formDisabled" style="width: 150px" />
                <span>MB</span>
              </div>
              <small>允许 1–50 MB；内置 ESMTP 收信服务按此限制校验邮件体积，超限返回 552 且不入库。</small>
            </div>
            <div class="limit-card">
              <label>单封邮件最多收件人</label>
              <div class="number-row">
                <n-input-number v-model:value="form.max_recipients" :min="1" :max="100" :disabled="formDisabled" style="width: 150px" />
                <span>个</span>
              </div>
              <small>允许 1–100；同一封邮件投递给本站多个有效邮箱时，每个邮箱保存独立副本。</small>
            </div>
            <div class="limit-card">
              <label>SMTP 会话超时</label>
              <div class="number-row">
                <n-input-number v-model:value="form.timeout_secs" :min="10" :max="300" :disabled="formDisabled" style="width: 150px" />
                <span>秒</span>
              </div>
              <small>允许 10–300 秒；应用于内置 ESMTP 收信服务的连接读取与会话超时。</small>
            </div>
          </div>
        </section>

        <section class="admin-panel">
          <div class="panel-heading">
            <div>
              <p class="eyebrow">TRANSPORT SECURITY</p>
              <h2>传输加密说明</h2>
            </div>
            <div class="cert-flags">
              <n-tag size="small" :bordered="false" type="warning">端口 25 明文 ESMTP</n-tag>
              <n-tag size="small" :bordered="false">TLS：后续能力</n-tag>
            </div>
          </div>
          <div class="tls-notice" role="note">
            <strong>当前版本端口25为明文ESMTP收信，TLS配置为后续能力。</strong>
            <p>纯 Rust 内置 ESMTP 收信服务当前只提供明文 SMTP 会话，尚未实现 STARTTLS；本页不提供证书上传、TLS 模式选择或自签证书生成，保存设置时也不会改动已有证书数据。请在网络层保护 MTA 到本服务的链路，并等待后续版本提供传输加密配置能力。</p>
          </div>
        </section>
      </div>

      <aside class="gateway-aside">
        <section class="admin-panel guide-panel">
          <p class="eyebrow">DNS &amp; NETWORK</p>
          <h2>上线检查清单</h2>
          <p class="guide-intro">邮件域名在「邮箱管理 → 注册自动分配规则」中设置；以下记录由收信网关配置生成，保存后请到域名服务商处配置。</p>
          <div class="dns-record">
            <span>MX 记录</span>
            <code>{{ mailboxDomain }} → {{ mxHost }}（优先级 10）</code>
            <small>把该域名的外部邮件交给纯 Rust 内置 ESMTP 收信服务。</small>
          </div>
          <div class="dns-record">
            <span>A / AAAA 记录</span>
            <code>{{ mxHost }} → 服务器公网 IP</code>
            <small>建议同时设置 PTR 反向解析，提升投递信誉。</small>
          </div>
          <div class="dns-record">
            <span>公网入站端口</span>
            <code>TCP 25 → 内置 ESMTP 收信服务</code>
            <small>内置 ESMTP 收信服务由纯 Rust 实现并直接监听 25 端口；请在防火墙与安全组放行，若通过容器部署还需把宿主机 25 端口映射到服务的监听端口。</small>
          </div>
          <div class="dns-record">
            <span>发信与收信分离</span>
            <small>这里只配置外部 → 站内的收信。外发邮件由 Lettre 负责（后端可配置 MX 直投或 SMTP 中继），本页不配置外发通道；验证码、找回密码、订阅通知等系统邮件同样按后端发信配置发送。</small>
          </div>
          <div class="sync-note">
            <n-icon :size="18" :component="ShieldCheckmarkOutline" />
            <span>保存后收信服务立即应用新配置，无需重启 API 进程；新邮箱、停用邮箱由内置 ESMTP 收信服务动态查询邮箱目录实时生效。</span>
          </div>
        </section>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.head-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.page-head code,
.field-hint code {
  padding: 1px 6px;
  border-radius: 6px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.gateway-hero {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 20px 22px;
  border: 1px solid color-mix(in srgb, var(--accent) 26%, var(--line));
  border-radius: var(--radius-md);
  background:
    radial-gradient(circle at 100% 0%, color-mix(in srgb, var(--accent-soft) 90%, transparent), transparent 26rem),
    var(--surface);
  box-shadow: var(--shadow-sm);
}

.load-error-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
  padding: 14px 18px;
  margin-bottom: 16px;
  border: 1px solid color-mix(in srgb, var(--danger) 38%, var(--line));
  border-radius: var(--radius-md);
  background: color-mix(in srgb, var(--danger) 8%, var(--surface));
}

.load-error-banner > div {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.load-error-banner strong {
  color: var(--danger);
  font-size: 14px;
}

.load-error-banner span {
  color: var(--text-soft);
  font-size: 12.5px;
  line-height: 1.65;
}

.gateway-hero.disabled {
  border-color: var(--line-strong);
  background: var(--surface);
}

.hero-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 54px;
  height: 54px;
  border-radius: 16px;
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.gateway-hero.disabled .hero-icon {
  color: var(--muted);
}

.hero-main {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  gap: 3px;
}

.hero-caption {
  color: var(--muted);
  font-size: 11px;
  font-weight: 800;
  letter-spacing: 0.12em;
}

.hero-main strong {
  font-family: var(--font-serif);
  font-size: 18px;
  line-height: 1.45;
}

.hero-main small {
  color: var(--muted);
  font-size: 12px;
  line-height: 1.65;
}

.hero-badges {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 7px;
  flex-shrink: 0;
}

.status-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 4px 10px;
  border-radius: 99px;
  color: var(--success);
  background: color-mix(in srgb, var(--success) 13%, transparent);
  font-size: 11.5px;
  font-weight: 750;
  white-space: nowrap;
}

.status-badge.off,
.status-badge.unknown {
  color: var(--muted);
  background: var(--surface-soft);
}

.status-badge.neutral {
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.gateway-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.38fr) minmax(300px, 0.72fr);
  gap: 20px;
  align-items: start;
}

.gateway-main {
  display: flex;
  flex-direction: column;
  gap: 20px;
}

.panel-heading {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 16px;
}

.panel-heading h2 {
  margin: 5px 0 0;
  font-family: var(--font-serif);
  font-size: 21px;
}

.switch-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 20px;
  margin-bottom: 16px;
  padding: 13px 15px;
  border: 1px solid var(--line);
  border-radius: 13px;
  background: var(--surface-soft);
}

.switch-card strong {
  display: block;
  font-size: 13.5px;
}

.switch-card small {
  display: block;
  margin-top: 3px;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.65;
}

.field-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.field-block > label,
.limit-card > label {
  color: var(--text-soft);
  font-size: 13px;
  font-weight: 750;
}

.field-hint {
  margin: 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.7;
}

.limits-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 13px;
}

.limit-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px;
  border: 1px solid var(--line);
  border-radius: 13px;
  background: var(--surface-soft);
}

.number-row {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text-soft);
  font-size: 12.5px;
  font-weight: 700;
}

.limit-card small {
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.65;
}

.cert-flags {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}

.tls-notice {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 14px 16px;
  border: 1px dashed color-mix(in srgb, var(--accent) 42%, var(--line-strong));
  border-radius: 13px;
  background: color-mix(in srgb, var(--accent-soft) 55%, var(--surface));
}

.tls-notice strong {
  color: var(--text);
  font-size: 14px;
  line-height: 1.55;
}

.tls-notice p {
  margin: 0;
  color: var(--text-soft);
  font-size: 12.5px;
  line-height: 1.75;
}

.gateway-aside {
  position: sticky;
  top: 100px;
}

.guide-panel {
  display: flex;
  flex-direction: column;
  gap: 11px;
}

.guide-panel h2 {
  margin: 0;
  font-family: var(--font-serif);
  font-size: 21px;
}

.guide-intro {
  margin: 0 0 4px;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.75;
}

.dns-record {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 11px 12px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--surface-soft);
}

.dns-record > span {
  color: var(--muted);
  font-size: 11px;
  font-weight: 750;
  letter-spacing: 0.04em;
}

.dns-record code {
  color: var(--accent-strong);
  font-family: var(--font-mono);
  font-size: 11.5px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}

.dns-record small {
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.65;
}

.sync-note {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 4px;
  padding: 11px 12px;
  border-radius: 11px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 11.5px;
  font-weight: 650;
  line-height: 1.7;
}

.sync-note .n-icon {
  flex-shrink: 0;
  margin-top: 2px;
}

@media (max-width: 1080px) {
  .gateway-grid {
    grid-template-columns: 1fr;
  }

  .gateway-aside {
    position: static;
  }
}

@media (max-width: 760px) {
  .gateway-hero {
    align-items: flex-start;
    flex-wrap: wrap;
  }

  .hero-badges {
    width: 100%;
    flex-direction: row;
    flex-wrap: wrap;
    align-items: flex-start;
    padding-left: 70px;
  }

  .limits-grid {
    grid-template-columns: 1fr;
  }
}
</style>
