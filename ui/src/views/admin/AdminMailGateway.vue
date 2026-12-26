<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  ArrowBackOutline,
  AttachOutline,
  CheckmarkCircleOutline,
  CopyOutline,
  PaperPlaneOutline,
  PulseOutline,
  RefreshOutline,
  SaveOutline,
  ServerOutline,
  ShieldCheckmarkOutline,
} from '@vicons/ionicons5'
import { mailboxApi } from '@/api'
import { message } from '@/utils/feedback'
import { DEFAULT_MAIL_LIMITS } from '@/utils/mail'
import type {
  DeliveryMode,
  DnsRecordGuide,
  InboundSettingsUpdate,
  InboundSettingsView,
  InboundTlsMode,
  MailboxPolicy,
  MailLimitsView,
  MailRuntimeView,
  UpdateMailRuntimePayload,
} from '@/types'

const router = useRouter()
const loading = ref(false)
const loadError = ref(false)
const saving = ref(false)
const status = ref<InboundSettingsView | null>(null)
const policy = ref<MailboxPolicy | null>(null)
const runtime = ref<MailRuntimeView | null>(null)
const savingDelivery = ref(false)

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

interface DeliveryFormState {
  mode: DeliveryMode
  hostname: string
  default_from: string
  direct_port: number | null
  direct_mx_override: string
  relay_host: string
  relay_port: number | null
  relay_username: string
  relay_starttls: boolean
  public_ip: string
  diagnostic_probe_domain: string
  outbound_max_attachments: number | null
  outbound_max_total_mb: number | null
  inbound_max_attachments: number | null
  inbound_max_single_mb: number | null
  inbound_max_total_mb: number | null
}

// 初始值只是加载前的展示 fallback；未成功加载 delivery-config 时保存按钮始终禁用，绝不能用这些值覆盖后端配置。
const deliveryForm = reactive<DeliveryFormState>({
  mode: 'outbox',
  hostname: '',
  default_from: '',
  direct_port: 25,
  direct_mx_override: '',
  relay_host: '',
  relay_port: 587,
  relay_username: '',
  relay_starttls: true,
  public_ip: '',
  diagnostic_probe_domain: '',
  outbound_max_attachments: DEFAULT_MAIL_LIMITS.outbound_max_attachments,
  outbound_max_total_mb: DEFAULT_MAIL_LIMITS.outbound_max_total_mb,
  inbound_max_attachments: DEFAULT_MAIL_LIMITS.inbound_max_attachments,
  inbound_max_single_mb: DEFAULT_MAIL_LIMITS.inbound_max_single_mb,
  inbound_max_total_mb: DEFAULT_MAIL_LIMITS.inbound_max_total_mb,
})

const relayPassword = ref('')
const clearRelayPassword = ref(false)
const showDirectAdvanced = ref(false)

const DELIVERY_MODE_OPTIONS: Array<{ value: DeliveryMode; label: string; hint: string }> = [
  { value: 'direct', label: 'Lettre MX 直投', hint: '由 Lettre 直接连接收件域 MX 的 SMTP 端口投递' },
  { value: 'relay', label: '认证 SMTP 中继', hint: '通过中继商的 SMTP 服务认证并投递（常用 587 / 465）' },
  { value: 'outbox', label: '仅记录', hint: '不向外域发信，只写入发件箱记录；本站邮箱仍可互投' },
]

const mailboxDomain = computed(() => policy.value?.domain || 'example.com')
const formDisabled = computed(() => saving.value || loading.value || loadError.value || !status.value)
const deliveryFormDisabled = computed(
  () => savingDelivery.value || loading.value || loadError.value || !runtime.value,
)
const relayPasswordConfigured = computed(() => Boolean(runtime.value?.relay_password_configured))
const relayPasswordPlaceholder = computed(() => {
  if (clearRelayPassword.value && relayPasswordConfigured.value) return '保存后将清除已保存的密码'
  return relayPasswordConfigured.value ? '已保存，留空保持不变' : '未设置'
})
// 上线检查清单完全以服务端返回的 dns_guide 为单一数据源，不在前端自行推导记录。
const dnsGuide = computed<DnsRecordGuide[]>(() => status.value?.dns_guide ?? [])
const copiedKey = ref('')
let copiedTimer: ReturnType<typeof setTimeout> | undefined

function dnsRecordKey(record: DnsRecordGuide, index: number): string {
  return `${index}:${record.record_type}:${record.host}`
}

async function copyDnsValue(record: DnsRecordGuide, index: number) {
  try {
    const clipboard = navigator.clipboard
    if (!clipboard || typeof clipboard.writeText !== 'function') return
    await clipboard.writeText(record.value)
    copiedKey.value = dnsRecordKey(record, index)
    if (copiedTimer) clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      copiedKey.value = ''
    }, 1800)
  } catch {
    // 非安全上下文或用户拒绝剪贴板权限时静默失败，仍可手动选中记录值复制。
  }
}

onBeforeUnmount(() => {
  if (copiedTimer) clearTimeout(copiedTimer)
})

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
  if (loading.value || savingDelivery.value) return
  loading.value = true
  loadError.value = false
  try {
    const [inbound, mailboxPolicy, delivery] = await Promise.all([
      mailboxApi.inboundConfig(),
      mailboxApi.config(),
      mailboxApi.deliveryConfig(),
    ])
    status.value = inbound
    policy.value = mailboxPolicy
    runtime.value = delivery
    applySettings(inbound)
    applyDeliveryForm(delivery)
    copiedKey.value = ''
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
    copiedKey.value = ''
    message.success('收信设置已保存，内置 ESMTP 收信服务将立即应用新配置')
  } catch {
    // The HTTP interceptor displays server-side validation errors.
  } finally {
    saving.value = false
  }
}

function normalizeDeliveryMode(value: string | null | undefined): DeliveryMode {
  return value === 'direct' || value === 'relay' || value === 'outbox' ? value : 'outbox'
}

function applyDeliveryForm(view: MailRuntimeView) {
  deliveryForm.mode = normalizeDeliveryMode(view.mode)
  deliveryForm.hostname = view.hostname
  deliveryForm.default_from = view.default_from
  deliveryForm.direct_port = view.direct_port
  deliveryForm.direct_mx_override = view.direct_mx_override || ''
  deliveryForm.relay_host = view.relay_host
  deliveryForm.relay_port = view.relay_port
  deliveryForm.relay_username = view.relay_username || ''
  deliveryForm.relay_starttls = view.relay_starttls
  deliveryForm.public_ip = view.public_ip || ''
  deliveryForm.diagnostic_probe_domain = view.diagnostic_probe_domain || ''
  deliveryForm.outbound_max_attachments = view.limits.outbound_max_attachments
  deliveryForm.outbound_max_total_mb = view.limits.outbound_max_total_mb
  deliveryForm.inbound_max_attachments = view.limits.inbound_max_attachments
  deliveryForm.inbound_max_single_mb = view.limits.inbound_max_single_mb
  deliveryForm.inbound_max_total_mb = view.limits.inbound_max_total_mb
  // 密码只写不读：GET 永不返回明文，这里只清空输入框并复位清除开关；placeholder 由 configured 状态驱动。
  relayPassword.value = ''
  clearRelayPassword.value = false
  showDirectAdvanced.value = Boolean(view.direct_mx_override)
}

const MAIL_DOMAIN_PATTERN =
  /^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i

function isValidMailDomain(value: string): boolean {
  return MAIL_DOMAIN_PATTERN.test(value.trim())
}

function isValidEmailAddress(value: string): boolean {
  if (!value || value.length > 254 || /\s/.test(value)) return false
  const at = value.lastIndexOf('@')
  if (at <= 0 || at === value.length - 1) return false
  const local = value.slice(0, at)
  const domain = value.slice(at + 1)
  if (local.length > 64 || local.startsWith('.') || local.endsWith('.') || local.includes('..')) return false
  if (!/^[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]+$/.test(local)) return false
  return isValidMailDomain(domain)
}

function isValidDefaultFrom(raw: string): boolean {
  const value = raw.trim()
  if (!value) return false
  const angled = /^([^<>]*)<([^<>]+)>$/.exec(value)
  if (angled) {
    if (/[\r\n]/.test(angled[1])) return false
    return isValidEmailAddress(angled[2].trim())
  }
  if (/[<>]/.test(value)) return false
  return isValidEmailAddress(value)
}

function isValidHostToken(raw: string): boolean {
  const value = raw.trim()
  if (!value || value.length > 253) return false
  if (value.includes('://') || value.includes('/')) return false
  return !/[?@\s\u0000-\u001f\u007f]/.test(value)
}

function isValidIpv4(value: string): boolean {
  const parts = value.split('.')
  if (parts.length !== 4) return false
  return parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
}

function isValidIpv6(value: string): boolean {
  if (!value.includes(':') || /[%\s]/.test(value)) return false
  try {
    const parsed = new URL(`http://[${value}]/`)
    return parsed.hostname.startsWith('[') && parsed.hostname.endsWith(']')
  } catch {
    return false
  }
}

function isValidPublicIp(value: string): boolean {
  return isValidIpv4(value) || isValidIpv6(value)
}

function isIntegerInRange(value: number | null | undefined, min: number, max: number): value is number {
  return typeof value === 'number' && Number.isFinite(value) && Number.isInteger(value) && value >= min && value <= max
}

async function saveDelivery() {
  if (savingDelivery.value) return
  if (loadError.value || loading.value || !runtime.value) {
    message.warning('尚未成功加载当前发信与诊断配置，请先重试加载')
    return
  }

  const hostname = deliveryForm.hostname.trim().toLowerCase()
  if (!isValidMailDomain(hostname)) {
    message.warning('发信主机名必须是完整域名，例如 mail.hhzx.top')
    return
  }
  const defaultFrom = deliveryForm.default_from.trim()
  if (!isValidDefaultFrom(defaultFrom)) {
    message.warning('系统默认发件人格式不正确，请填写邮箱或「名称 <邮箱>」，例如 Hhzx Mail <no-reply@hhzx.top>')
    return
  }
  if (!isIntegerInRange(deliveryForm.direct_port, 1, 65535)) {
    message.warning('MX 直投端口需为 1 到 65535 之间的整数')
    return
  }
  if (!isIntegerInRange(deliveryForm.relay_port, 1, 65535)) {
    message.warning('SMTP 中继端口需为 1 到 65535 之间的整数')
    return
  }
  const directMxOverride = deliveryForm.direct_mx_override.trim().toLowerCase()
  if (directMxOverride && !isValidHostToken(directMxOverride)) {
    message.warning('受控 MX 路由格式不正确，只填写主机名或 IP，不要包含协议和路径')
    return
  }
  const relayHost = deliveryForm.relay_host.trim().toLowerCase()
  if (deliveryForm.mode === 'relay' && !relayHost) {
    message.warning('SMTP 中继主机不能为空')
    return
  }
  if (relayHost && !isValidHostToken(relayHost)) {
    message.warning('SMTP 中继主机格式不正确，只填写主机名或 IP，不要包含协议和路径')
    return
  }
  const publicIp = deliveryForm.public_ip.trim()
  if (publicIp && !isValidPublicIp(publicIp)) {
    message.warning('服务器公网 IP 必须是合法的 IPv4 或 IPv6 地址（留空可清除）')
    return
  }
  const probeDomain = deliveryForm.diagnostic_probe_domain.trim().toLowerCase()
  if (probeDomain && !isValidMailDomain(probeDomain)) {
    message.warning('外网直投抽样域名格式不正确；留空可关闭抽样探测')
    return
  }

  if (!isIntegerInRange(deliveryForm.outbound_max_attachments, 1, 50)) {
    message.warning('外发附件数量上限需为 1 到 50 之间的整数')
    return
  }
  if (!isIntegerInRange(deliveryForm.outbound_max_total_mb, 1, 12)) {
    message.warning('外发附件合计上限需为 1 到 12 MB 之间的整数')
    return
  }
  if (!isIntegerInRange(deliveryForm.inbound_max_attachments, 1, 100)) {
    message.warning('入站附件数量上限需为 1 到 100 之间的整数')
    return
  }
  if (!isIntegerInRange(deliveryForm.inbound_max_single_mb, 1, 50)) {
    message.warning('入站单个附件上限需为 1 到 50 MB 之间的整数')
    return
  }
  if (!isIntegerInRange(deliveryForm.inbound_max_total_mb, 1, 100)) {
    message.warning('入站附件合计上限需为 1 到 100 MB 之间的整数')
    return
  }
  if (deliveryForm.inbound_max_single_mb > deliveryForm.inbound_max_total_mb) {
    message.warning('入站单个附件上限不能大于入站附件合计上限')
    return
  }

  const limits: MailLimitsView = {
    outbound_max_attachments: deliveryForm.outbound_max_attachments,
    outbound_max_total_mb: deliveryForm.outbound_max_total_mb,
    inbound_max_attachments: deliveryForm.inbound_max_attachments,
    inbound_max_single_mb: deliveryForm.inbound_max_single_mb,
    inbound_max_total_mb: deliveryForm.inbound_max_total_mb,
  }
  const payload: UpdateMailRuntimePayload = {
    mode: deliveryForm.mode,
    hostname,
    default_from: defaultFrom,
    direct_port: deliveryForm.direct_port,
    direct_mx_override: directMxOverride || null,
    relay_host: relayHost,
    relay_port: deliveryForm.relay_port,
    relay_username: deliveryForm.relay_username.trim() || null,
    relay_starttls: deliveryForm.relay_starttls,
    public_ip: publicIp || null,
    diagnostic_probe_domain: probeDomain || null,
    limits,
  }
  const shouldClearPassword = clearRelayPassword.value && relayPasswordConfigured.value
  if (shouldClearPassword) {
    payload.clear_relay_password = true
  } else if (relayPassword.value.length > 0) {
    payload.relay_password = relayPassword.value
  }

  savingDelivery.value = true
  try {
    const updated = await mailboxApi.updateDeliveryConfig(payload)
    runtime.value = updated
    // 成功后清空只写密码并复位清除开关；后续 GET/PUT 永远不依赖已保存密码明文。
    applyDeliveryForm(updated)
    message.success('发信与诊断配置已保存并立即生效')
    try {
      // 公网 IP 可能变化：重新拉取收信配置，用服务端重新生成的 dns_guide 更新 DNS 检查清单。
      const refreshedInbound = await mailboxApi.inboundConfig()
      status.value = refreshedInbound
      copiedKey.value = ''
    } catch {
      // 发信配置已保存成功；刷新 DNS 表失败由 HTTP 拦截器提示，保留旧表直到用户手动刷新。
    }
  } catch {
    // HTTP 拦截器显示服务端校验错误；保留表单输入（包括密码输入框）供修正后重试，不写日志。
  } finally {
    savingDelivery.value = false
  }
}
</script>

<template>
  <div class="admin-page gateway-page">
    <div class="page-head">
      <div>
        <p class="eyebrow">BUILT-IN RUST MAIL</p>
        <h1>收信网关</h1>
        <p>在这里统一管理纯 Rust 内置 ESMTP 收信、发信通道、诊断抽样与附件限制。所有配置保存在数据库，拥有权限的管理员可随时在后台修改并立即生效，无需编辑 <code>.env</code> 环境变量或重启 API 进程。</p>
      </div>
      <div class="head-actions">
        <n-button secondary @click="router.push('/admin/mailboxes')">
          <template #icon><n-icon :component="ArrowBackOutline" /></template>
          返回邮箱管理
        </n-button>
        <n-button secondary :loading="loading" :disabled="saving || savingDelivery" @click="loadSettings">
          <template #icon><n-icon :component="RefreshOutline" /></template>
          刷新
        </n-button>
        <n-button type="primary" :loading="saving" :disabled="loadError || !status || loading || saving || savingDelivery" @click="saveSettings">
          <template #icon><n-icon :component="SaveOutline" /></template>
          保存并应用
        </n-button>
      </div>
    </div>

    <div v-if="loadError" class="load-error-banner" role="alert">
      <div>
        <strong>邮件网关配置加载失败</strong>
        <span>无法确认服务器上的当前收信、发信与限制配置，已禁用全部保存，避免用默认值覆盖现有设置。</span>
      </div>
      <n-button type="primary" secondary :loading="loading" @click="loadSettings">重试加载</n-button>
    </div>

    <section class="gateway-hero" :class="{ disabled: status && !status.enabled }">
      <span class="hero-icon"><n-icon :size="28" :component="ServerOutline" /></span>
      <div class="hero-main">
        <span class="hero-caption">收信链路</span>
        <strong>外部 MTA → 内置 ESMTP:25（明文） → 动态查询邮箱目录 → 我的收件箱</strong>
        <small>纯 Rust 内置 ESMTP 收信服务在 25 端口接收外部邮件，实时查询邮箱目录校验域名与收件地址，只投递到本站收件箱，不对外转发；外发邮件由 Lettre 按下方「发信通道与诊断配置」中的模式（MX 直投 / SMTP 中继 / 仅记录）发送，配置保存在数据库并立即生效。</small>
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

        <section id="delivery-config-panel" class="admin-panel delivery-panel" aria-labelledby="delivery-config-title">
          <div class="panel-heading delivery-heading">
            <div>
              <p class="eyebrow">OUTBOUND, DIAGNOSTICS &amp; LIMITS</p>
              <h2 id="delivery-config-title">发信通道与诊断配置</h2>
              <p class="delivery-intro">
                统一管理外发通道、系统默认发件人、诊断与 DNS 参数以及收发信附件限制。配置保存在数据库，拥有权限的管理员可在后台修改并立即生效，无需编辑 <code>.env</code> 环境变量或重启服务。
              </p>
            </div>
            <n-button
              type="primary"
              class="delivery-save-button"
              :loading="savingDelivery"
              :disabled="deliveryFormDisabled"
              title="保存发信通道、诊断与附件限制配置"
              @click="saveDelivery"
            >
              <template #icon><n-icon :component="SaveOutline" /></template>
              {{ savingDelivery ? '正在保存…' : '保存发信与限制配置' }}
            </n-button>
          </div>

          <div v-if="!runtime" class="delivery-unavailable" role="status">
            <span class="delivery-unavailable-icon"><n-icon :size="24" :component="PaperPlaneOutline" /></span>
            <div>
              <strong>{{ loading ? '正在读取发信与诊断配置…' : '发信与诊断配置尚未加载' }}</strong>
              <p>无法确认服务器上的当前配置，发信配置保存已禁用；请点击右上角「刷新」或下方按钮重新加载。</p>
            </div>
            <n-button secondary :loading="loading" :disabled="loading || saving" @click="loadSettings">重试加载</n-button>
          </div>

          <template v-else>
            <div class="delivery-section">
              <div class="delivery-section-head">
                <span class="delivery-section-icon"><n-icon :size="18" :component="PaperPlaneOutline" /></span>
                <div>
                  <h3>外发通道</h3>
                  <p>选择外发投递方式；保存后立即切换，无需重启。</p>
                </div>
              </div>

              <div class="delivery-identity-grid">
                <div class="delivery-field">
                  <label for="delivery-hostname">发信主机名</label>
                  <n-input
                    v-model:value="deliveryForm.hostname"
                    :disabled="deliveryFormDisabled"
                    placeholder="mail.hhzx.top"
                    :input-props="{ id: 'delivery-hostname', 'aria-label': '发信主机名', autocomplete: 'off', spellcheck: 'false' }"
                  />
                  <small>
                    用于发信 HELO/EHLO 与 Message-ID，必须是完整域名，例如 <code>mail.hhzx.top</code>。
                  </small>
                </div>
                <div class="delivery-field">
                  <label for="delivery-default-from">系统默认发件人</label>
                  <n-input
                    v-model:value="deliveryForm.default_from"
                    :disabled="deliveryFormDisabled"
                    placeholder="Hhzx Mail <no-reply@example.com>"
                    :input-props="{ id: 'delivery-default-from', 'aria-label': '系统默认发件人', autocomplete: 'off', spellcheck: 'false' }"
                  />
                  <small>
                    验证码、找回密码、订阅通知等系统邮件的发件人；支持 <code>名称 &lt;邮箱&gt;</code> 或裸邮箱。
                  </small>
                </div>
              </div>

              <div class="delivery-mode-group" role="radiogroup" aria-label="外发通道模式">
                <button
                  v-for="option in DELIVERY_MODE_OPTIONS"
                  :key="option.value"
                  type="button"
                  role="radio"
                  class="delivery-mode-option"
                  :class="{ active: deliveryForm.mode === option.value }"
                  :aria-checked="deliveryForm.mode === option.value"
                  :disabled="deliveryFormDisabled"
                  :title="option.label"
                  @click="deliveryForm.mode = option.value"
                >
                  <span class="mode-radio-dot" aria-hidden="true"></span>
                  <span class="mode-option-copy">
                    <strong>{{ option.label }}</strong>
                    <small>{{ option.hint }}</small>
                  </span>
                  <span class="mode-option-badge">
                    {{ option.value === 'direct' ? 'MX' : option.value === 'relay' ? 'SMTP' : 'OUTBOX' }}
                  </span>
                </button>
              </div>

              <div v-if="deliveryForm.mode === 'direct'" class="delivery-mode-detail delivery-direct-fields">
                <div class="delivery-inline-fields">
                  <div class="delivery-field compact-field">
                    <label for="delivery-direct-port">MX 直投端口</label>
                    <div class="delivery-number-row">
                      <n-input-number
                        v-model:value="deliveryForm.direct_port"
                        :min="1"
                        :max="65535"
                        :step="1"
                        :precision="0"
                        :disabled="deliveryFormDisabled"
                        :input-props="{ 'aria-label': 'MX 直投端口' }"
                        style="width: 150px"
                      />
                      <span>端口</span>
                    </div>
                    <small>通常为 25（允许 1–65535）；Lettre 直投时连接收件域 MX 的 SMTP 端口。</small>
                  </div>
                </div>
                <button
                  type="button"
                  class="advanced-toggle"
                  :aria-expanded="showDirectAdvanced"
                  aria-controls="delivery-direct-advanced"
                  :disabled="deliveryFormDisabled"
                  @click="showDirectAdvanced = !showDirectAdvanced"
                >
                  <span>{{ showDirectAdvanced ? '收起高级路由' : '高级：受控 MX 路由（通常留空）' }}</span>
                  <span class="advanced-chevron" aria-hidden="true">{{ showDirectAdvanced ? '−' : '+' }}</span>
                </button>
                <div v-show="showDirectAdvanced" id="delivery-direct-advanced" class="delivery-advanced-box">
                  <label for="delivery-mx-override">受控 MX 路由主机（选填）</label>
                  <n-input
                    v-model:value="deliveryForm.direct_mx_override"
                    :disabled="deliveryFormDisabled"
                    placeholder="留空使用 DNS MX；测试或指定网关时填 IP / 主机"
                    :input-props="{ id: 'delivery-mx-override', 'aria-label': '受控 MX 路由主机', autocomplete: 'off', spellcheck: 'false' }"
                  />
                  <small>
                    通常留空，Lettre 会按收件域的 DNS MX 记录投递。仅在测试或必须经指定网关时填写受控主机名/IP，不要带协议或路径。
                  </small>
                </div>
              </div>

              <div v-else-if="deliveryForm.mode === 'relay'" class="delivery-mode-detail delivery-relay-fields">
                <div class="delivery-grid-2">
                  <div class="delivery-field">
                    <label for="delivery-relay-host">SMTP 中继主机</label>
                    <n-input
                      v-model:value="deliveryForm.relay_host"
                      :disabled="deliveryFormDisabled"
                      placeholder="smtp.example.com（只填主机名或 IP，不带协议）"
                      :input-props="{ id: 'delivery-relay-host', 'aria-label': 'SMTP 中继主机', autocomplete: 'off', spellcheck: 'false' }"
                    />
                    <small>必填主机名或 IP；不要包含 <code>smtp://</code>、路径、账号或空格。</small>
                  </div>
                  <div class="delivery-field compact-field">
                    <label for="delivery-relay-port">SMTP 中继端口</label>
                    <div class="delivery-number-row">
                      <n-input-number
                        v-model:value="deliveryForm.relay_port"
                        :min="1"
                        :max="65535"
                        :step="1"
                        :precision="0"
                        :disabled="deliveryFormDisabled"
                        :input-props="{ 'aria-label': 'SMTP 中继端口' }"
                        style="width: 150px"
                      />
                      <span>端口</span>
                    </div>
                    <small>通常为 587（STARTTLS）或 465（隐式 TLS），允许 1–65535。</small>
                  </div>
                  <div class="delivery-field">
                    <label for="delivery-relay-username">中继用户名（选填）</label>
                    <n-input
                      v-model:value="deliveryForm.relay_username"
                      :disabled="deliveryFormDisabled"
                      placeholder="选填；留空表示不使用认证"
                      :input-props="{ id: 'delivery-relay-username', 'aria-label': '中继用户名', autocomplete: 'off', spellcheck: 'false' }"
                    />
                    <small>中继服务认证账号；不需要认证时留空。</small>
                  </div>
                  <div class="delivery-field">
                    <label for="delivery-relay-password">中继密码</label>
                    <n-input
                      v-model:value="relayPassword"
                      type="password"
                      :disabled="deliveryFormDisabled || (clearRelayPassword && relayPasswordConfigured)"
                      :placeholder="relayPasswordPlaceholder"
                      :input-props="{ id: 'delivery-relay-password', 'aria-label': 'SMTP 中继密码', autocomplete: 'new-password' }"
                    />
                    <small class="password-status" :class="{ configured: relayPasswordConfigured }">
                      {{
                        clearRelayPassword && relayPasswordConfigured
                          ? '保存后将清除已保存的中继密码，不会提交新密码。'
                          : relayPasswordConfigured
                            ? '已保存中继密码（不会回显）；留空保持不变，输入新值则覆盖。'
                            : '当前未设置密码；如中继不需要认证可留空。'
                      }}
                    </small>
                  </div>
                </div>
                <div class="relay-options-row">
                  <div class="relay-switch-card">
                    <div>
                      <strong>使用 STARTTLS</strong>
                      <small>开启后通过 STARTTLS 升级加密（通常对应 587）；关闭则使用隐式 TLS（通常对应 465）。</small>
                    </div>
                    <n-switch v-model:value="deliveryForm.relay_starttls" :disabled="deliveryFormDisabled" aria-label="使用 STARTTLS" />
                  </div>
                  <div class="relay-clear-card" :class="{ configured: relayPasswordConfigured }">
                    <n-checkbox
                      v-model:checked="clearRelayPassword"
                      :disabled="deliveryFormDisabled || !relayPasswordConfigured"
                    >
                      清除已保存的密码
                    </n-checkbox>
                    <small>
                      {{
                        relayPasswordConfigured
                          ? '仅已配置密码时可用；勾选后本次保存只清除密码，成功保存后开关复位。'
                          : '当前未保存中继密码；设置密码后此开关才可用。'
                      }}
                    </small>
                  </div>
                </div>
              </div>

              <div v-else class="delivery-outbox-note delivery-outbox-fields" role="note">
                <strong>仅记录（Outbox）：不外发到外部域</strong>
                <p>
                  选中后外域邮件只写入发件箱记录，不会连接外部 SMTP；发给本站邮箱的邮件仍会正常投递。验证码、找回密码等系统邮件同样遵循此模式。适合测试环境或临时关闭外发。
                </p>
              </div>
            </div>

            <div class="delivery-section">
              <div class="delivery-section-head">
                <span class="delivery-section-icon"><n-icon :size="18" :component="PulseOutline" /></span>
                <div>
                  <h3>域名与诊断</h3>
                  <p>公网 IP 只用于生成 DNS 上线指导；诊断抽样域名用于收发信自检时的公网 MX:25 抽样。</p>
                </div>
              </div>
              <div class="delivery-grid-2">
                <div class="delivery-field">
                  <label for="delivery-public-ip">服务器公网 IP</label>
                  <n-input
                    v-model:value="deliveryForm.public_ip"
                    :disabled="deliveryFormDisabled"
                    placeholder="例如 191.124.153.54 或 2001:db8::10；留空可清除"
                    :input-props="{ id: 'delivery-public-ip', 'aria-label': '服务器公网 IP', autocomplete: 'off', spellcheck: 'false' }"
                  />
                  <small>
                    仅用于生成 DNS 检查清单的 A/AAAA、SPF、PTR 指导，不用于路由或选择外发链路；留空保存会清除该值，DNS 表由服务端显示占位说明。
                  </small>
                </div>
                <div class="delivery-field">
                  <label for="delivery-probe-domain">外网直投抽样域名（选填）</label>
                  <n-input
                    v-model:value="deliveryForm.diagnostic_probe_domain"
                    :disabled="deliveryFormDisabled"
                    placeholder="默认 qq.com；留空关闭抽样探测"
                    :input-props="{ id: 'delivery-probe-domain', 'aria-label': '外网直投抽样域名', autocomplete: 'off', spellcheck: 'false' }"
                  />
                  <small>
                    诊断时对该域名的公网 MX:25 做连通性抽样；留空则关闭抽样（诊断报告该项会跳过），不会发起公网抽样。
                  </small>
                </div>
              </div>
            </div>

            <div class="delivery-section">
              <div class="delivery-section-head">
                <span class="delivery-section-icon"><n-icon :size="18" :component="AttachOutline" /></span>
                <div>
                  <h3>附件限制</h3>
                  <p>出站限制也用于写信窗口校验；入站限制在下封邮件解析时生效。保存后由后端立即按新值校验，写信窗口使用 InboxPage 下发的出站限制。</p>
                </div>
              </div>
              <div class="delivery-limit-groups">
                <div class="delivery-limit-group outbound-limits">
                  <div class="delivery-limit-group-head">
                    <strong>外发附件限制</strong>
                    <span>写信窗口与发送校验</span>
                  </div>
                  <div class="delivery-limit-grid">
                    <div class="delivery-limit-field">
                      <label for="delivery-outbound-max-attachments">外发附件数量上限</label>
                      <div class="delivery-number-row">
                        <n-input-number
                          v-model:value="deliveryForm.outbound_max_attachments"
                          :min="1"
                          :max="50"
                          :step="1"
                          :precision="0"
                          :disabled="deliveryFormDisabled"
                          :input-props="{ 'aria-label': '外发附件数量上限' }"
                          style="width: 140px"
                        />
                        <span>个</span>
                      </div>
                      <small>允许 1–50 个</small>
                    </div>
                    <div class="delivery-limit-field">
                      <label for="delivery-outbound-max-total-mb">外发附件合计上限</label>
                      <div class="delivery-number-row">
                        <n-input-number
                          v-model:value="deliveryForm.outbound_max_total_mb"
                          :min="1"
                          :max="12"
                          :step="1"
                          :precision="0"
                          :disabled="deliveryFormDisabled"
                          :input-props="{ 'aria-label': '外发附件合计上限' }"
                          style="width: 140px"
                        />
                        <span>MB</span>
                      </div>
                      <small>允许 1–12 MB（受请求体上限约束）</small>
                    </div>
                  </div>
                </div>
                <div class="delivery-limit-group inbound-limits">
                  <div class="delivery-limit-group-head">
                    <strong>入站附件限制</strong>
                    <span>收信解析生效</span>
                  </div>
                  <div class="delivery-limit-grid inbound-grid">
                    <div class="delivery-limit-field">
                      <label for="delivery-inbound-max-attachments">入站附件数量上限</label>
                      <div class="delivery-number-row">
                        <n-input-number
                          v-model:value="deliveryForm.inbound_max_attachments"
                          :min="1"
                          :max="100"
                          :step="1"
                          :precision="0"
                          :disabled="deliveryFormDisabled"
                          :input-props="{ 'aria-label': '入站附件数量上限' }"
                          style="width: 140px"
                        />
                        <span>个</span>
                      </div>
                      <small>允许 1–100 个</small>
                    </div>
                    <div class="delivery-limit-field">
                      <label for="delivery-inbound-max-single-mb">入站单个附件上限</label>
                      <div class="delivery-number-row">
                        <n-input-number
                          v-model:value="deliveryForm.inbound_max_single_mb"
                          :min="1"
                          :max="50"
                          :step="1"
                          :precision="0"
                          :disabled="deliveryFormDisabled"
                          :input-props="{ 'aria-label': '入站单个附件上限' }"
                          style="width: 140px"
                        />
                        <span>MB</span>
                      </div>
                      <small>允许 1–50 MB，且不能大于入站合计上限</small>
                    </div>
                    <div class="delivery-limit-field">
                      <label for="delivery-inbound-max-total-mb">入站附件合计上限</label>
                      <div class="delivery-number-row">
                        <n-input-number
                          v-model:value="deliveryForm.inbound_max_total_mb"
                          :min="1"
                          :max="100"
                          :step="1"
                          :precision="0"
                          :disabled="deliveryFormDisabled"
                          :input-props="{ 'aria-label': '入站附件合计上限' }"
                          style="width: 140px"
                        />
                        <span>MB</span>
                      </div>
                      <small>允许 1–100 MB</small>
                    </div>
                  </div>
                </div>
              </div>
              <p class="delivery-foot-note">
                以上限制保存在数据库：出站限制也用于写信窗口校验；入站限制在下封邮件解析时生效。保存后无需重启服务，后端会按新值再次校验。
              </p>
            </div>
          </template>
        </section>

      <section class="admin-panel guide-panel" aria-labelledby="dns-guide-title">
        <div class="panel-heading guide-heading">
          <div>
            <p class="eyebrow">DNS &amp; NETWORK</p>
            <h2 id="dns-guide-title">上线检查清单</h2>
            <p class="guide-intro">
              以下记录由服务端根据当前邮箱域名、收信主机名与「发信通道与诊断配置」中的服务器公网 IP 生成，请逐条到域名服务商与反向解析控制台配置。
              <template v-if="status?.public_ip">当前服务器公网 IP：<code>{{ status.public_ip }}</code>。</template>
            </p>
          </div>
          <div v-if="status" class="guide-domain">
            <small>当前邮箱域</small>
            <code>{{ policy?.domain || mailboxDomain }}</code>
          </div>
        </div>

        <div class="dns-table-wrap">
          <table class="dns-table" aria-label="DNS 与 PTR 上线记录">
            <colgroup>
              <col class="col-type" />
              <col class="col-host" />
              <col class="col-value" />
            </colgroup>
            <thead>
              <tr>
                <th scope="col">记录类型</th>
                <th scope="col">主机记录</th>
                <th scope="col">记录值</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="(record, index) in dnsGuide"
                :key="`${record.record_type}-${record.host}-${index}`"
                class="dns-row"
              >
                <td class="dns-type-cell">
                  <span class="dns-type">{{ record.record_type }}</span>
                </td>
                <td class="dns-host-cell">
                  <code class="dns-host">{{ record.host }}</code>
                </td>
                <td class="dns-value-cell">
                  <div class="dns-value-line">
                    <code class="dns-value">{{ record.value }}</code>
                    <button
                      type="button"
                      class="copy-button"
                      :class="{ copied: copiedKey === dnsRecordKey(record, index) }"
                      :title="`复制 ${record.record_type} 记录值：${record.value}`"
                      :aria-label="`复制 ${record.record_type} ${record.host} 记录值`"
                      @click="copyDnsValue(record, index)"
                    >
                      <n-icon :size="15" :component="CopyOutline" aria-hidden="true" />
                      {{ copiedKey === dnsRecordKey(record, index) ? '已复制' : '复制' }}
                    </button>
                  </div>
                  <small v-if="record.note" class="dns-note">{{ record.note }}</small>
                </td>
              </tr>
              <tr v-if="dnsGuide.length === 0">
                <td colspan="3" class="dns-empty">
                  {{
                    loading
                      ? '正在读取服务端生成的 DNS 检查清单…'
                      : loadError
                        ? '无法加载 DNS 检查清单，请重试加载收信配置。'
                        : '服务端暂未生成 DNS 记录。请确认邮箱域名与收信主机名已配置，然后刷新或重新保存收信配置。'
                  }}
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <p v-if="status && !status.public_ip" class="dns-missing-ip" role="status">
          尚未设置服务器公网 IP：上表 A/AAAA、SPF、PTR 显示的是服务端生成的占位说明。请在「发信通道与诊断配置」中填写服务器公网 IP 并保存，保存后 DNS 检查清单会自动刷新。
        </p>

        <div class="guide-callouts">
          <p class="dkim-note" role="note">
            <strong>DKIM 与 SPF 说明：</strong>
            当前版本未实现 DKIM 签名，暂不添加 DKIM 公钥记录；改用 SMTP 中继时 SPF 按中继商要求调整。
          </p>
          <p class="spf-note" role="note">
            若使用本站公网 IP 直接收信，请保持上表的 SPF、DMARC 与 PTR 记录一致；修改收信主机名或「发信通道与诊断配置」中的公网 IP 并保存后，上表会随服务端返回的配置即时更新。
          </p>
        </div>

        <div class="network-notes">
          <div class="network-note">
            <span class="network-note-icon"><n-icon :size="19" :component="ServerOutline" aria-hidden="true" /></span>
            <div>
              <strong>公网入站端口：TCP 25 → 内置 ESMTP 收信服务</strong>
              <p>内置 ESMTP 收信服务由纯 Rust 实现并直接监听 25 端口；请在防火墙与安全组放行公网 TCP 25 入站，若通过容器部署还需把宿主机 25 端口映射到服务的监听端口。</p>
            </div>
          </div>
          <div class="network-note">
            <span class="network-note-icon"><n-icon :size="19" :component="ShieldCheckmarkOutline" aria-hidden="true" /></span>
            <div>
              <strong>保存后立即生效</strong>
              <p>保存后收信服务立即应用新配置，无需重启 API 进程；新邮箱、停用邮箱由内置 ESMTP 收信服务动态查询邮箱目录实时生效。</p>
            </div>
          </div>
          <div class="network-note">
            <span class="network-note-icon"><n-icon :size="19" :component="CheckmarkCircleOutline" aria-hidden="true" /></span>
            <div>
              <strong>发信与收信配置独立、均在后台可改</strong>
              <p>上方收信设置只控制外部 → 站内的收信；外发邮件由 Lettre 按「发信通道与诊断配置」中的 MX 直投、SMTP 中继或仅记录模式发送。验证码、找回密码、订阅通知等系统邮件使用同一份数据库配置与系统默认发件人，修改后立即生效，无需编辑环境变量。</p>
            </div>
          </div>
        </div>
      </section>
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

.gateway-main {
  display: flex;
  flex-direction: column;
  gap: 20px;
  min-width: 0;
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

/* ---------------------- 发信通道与诊断配置面板 ---------------------- */
.delivery-panel {
  display: flex;
  flex-direction: column;
  gap: 18px;
  min-width: 0;
}

.delivery-heading {
  align-items: flex-start;
  flex-wrap: wrap;
  gap: 14px 18px;
  margin-bottom: 0;
}

.delivery-heading > div:first-child {
  flex: 1;
  min-width: 0;
}

.delivery-heading h2 {
  margin: 5px 0 0;
  font-family: var(--font-serif);
  font-size: 21px;
  line-height: 1.35;
}

.delivery-intro {
  max-width: 880px;
  margin: 7px 0 0;
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.75;
}

.delivery-panel code {
  padding: 1px 6px;
  border-radius: 6px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
  font-size: 11.5px;
  overflow-wrap: anywhere;
}

.delivery-save-button {
  flex-shrink: 0;
}

.delivery-unavailable {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
  padding: 15px 16px;
  border: 1px dashed var(--line-strong);
  border-radius: 13px;
  background: var(--surface-soft);
}

.delivery-unavailable-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 42px;
  height: 42px;
  border-radius: 12px;
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.delivery-unavailable > div {
  flex: 1;
  min-width: 220px;
}

.delivery-unavailable strong {
  display: block;
  color: var(--text);
  font-size: 13.5px;
}

.delivery-unavailable p {
  margin: 3px 0 0;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.65;
}

.delivery-section {
  display: flex;
  flex-direction: column;
  gap: 13px;
  padding-top: 16px;
  border-top: 1px solid var(--line);
}

.delivery-section:first-of-type {
  padding-top: 0;
  border-top: 0;
}

.delivery-section-head {
  display: flex;
  align-items: flex-start;
  gap: 9px;
}

.delivery-section-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 32px;
  height: 32px;
  border-radius: 10px;
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.delivery-section-head h3 {
  margin: 0;
  color: var(--text);
  font-family: var(--font-serif);
  font-size: 16px;
  line-height: 1.4;
}

.delivery-section-head p {
  margin: 2px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.65;
}

.delivery-identity-grid,
.delivery-grid-2 {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px 16px;
}

.delivery-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

.delivery-field > label,
.delivery-advanced-box > label,
.delivery-limit-field > label {
  color: var(--text-soft);
  font-size: 12.5px;
  font-weight: 750;
}

.delivery-field > small,
.delivery-advanced-box > small,
.delivery-limit-field > small {
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.65;
}

.delivery-field .password-status.configured {
  color: var(--accent-strong);
  font-weight: 650;
}

.delivery-mode-group {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.delivery-mode-option {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  min-width: 0;
  padding: 12px 12px 11px;
  border: 1px solid var(--line);
  border-radius: 13px;
  color: var(--text);
  background: var(--surface-soft);
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.16s ease, background 0.16s ease, box-shadow 0.16s ease, transform 0.16s ease;
}

.delivery-mode-option:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--accent) 55%, var(--line));
  transform: translateY(-1px);
}

.delivery-mode-option.active {
  border-color: color-mix(in srgb, var(--accent) 68%, var(--line));
  background: color-mix(in srgb, var(--accent-soft) 68%, var(--surface));
  box-shadow: 0 6px 16px rgba(var(--accent-rgb), 0.12), 0 1px 0 rgba(255, 255, 255, 0.7) inset;
}

.delivery-mode-option:focus-visible,
.advanced-toggle:focus-visible {
  outline: 2px solid var(--accent-strong);
  outline-offset: 2px;
}

.delivery-mode-option:disabled,
.advanced-toggle:disabled {
  opacity: 0.6;
  cursor: not-allowed;
  transform: none;
}

.mode-radio-dot {
  flex-shrink: 0;
  width: 15px;
  height: 15px;
  margin-top: 2px;
  border: 1.5px solid var(--line-strong);
  border-radius: 50%;
  background: var(--surface);
  box-shadow: inset 0 0 0 3px var(--surface);
  transition: border-color 0.16s ease, background 0.16s ease;
}

.delivery-mode-option.active .mode-radio-dot {
  border-color: var(--accent-strong);
  background: var(--accent-strong);
}

.mode-option-copy {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.mode-option-copy strong {
  color: var(--text);
  font-size: 13px;
  line-height: 1.45;
}

.mode-option-copy small {
  color: var(--muted);
  font-size: 11px;
  line-height: 1.55;
}

.mode-option-badge {
  flex-shrink: 0;
  align-self: flex-start;
  padding: 1px 6px;
  border-radius: 6px;
  color: var(--muted);
  background: var(--surface);
  font-family: var(--font-mono);
  font-size: 9.5px;
  font-weight: 800;
  letter-spacing: 0.04em;
}

.delivery-mode-option.active .mode-option-badge {
  color: var(--accent-strong);
}

.delivery-mode-detail {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 14px;
  border: 1px solid color-mix(in srgb, var(--accent) 26%, var(--line));
  border-radius: 13px;
  background: color-mix(in srgb, var(--accent-soft) 24%, var(--surface));
}

.delivery-advanced-box {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 11px;
  border-top: 1px dashed var(--line-strong);
}

.advanced-toggle {
  display: flex;
  align-items: center;
  justify-content: space-between;
  align-self: flex-start;
  gap: 12px;
  padding: 4px 10px;
  border: 1px solid var(--line);
  border-radius: 8px;
  color: var(--text-soft);
  background: var(--surface);
  font: inherit;
  font-size: 11.5px;
  font-weight: 700;
  cursor: pointer;
  transition: color 0.16s ease, border-color 0.16s ease, background 0.16s ease;
}

.advanced-toggle:hover:not(:disabled) {
  border-color: var(--accent);
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.advanced-chevron {
  font-size: 14px;
  line-height: 1;
}

.delivery-number-row {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text-soft);
  font-size: 12px;
  font-weight: 700;
}

.relay-options-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.relay-switch-card,
.relay-clear-card {
  display: flex;
  gap: 12px;
  padding: 11px 12px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--surface);
}

.relay-switch-card {
  align-items: center;
  justify-content: space-between;
}

.relay-switch-card strong {
  display: block;
  color: var(--text);
  font-size: 12.5px;
}

.relay-switch-card small,
.relay-clear-card small {
  display: block;
  margin-top: 3px;
  color: var(--muted);
  font-size: 11px;
  line-height: 1.65;
}

.relay-clear-card {
  flex-direction: column;
  justify-content: center;
  gap: 3px;
  opacity: 0.72;
}

.relay-clear-card.configured {
  border-color: color-mix(in srgb, var(--danger) 26%, var(--line));
  background: color-mix(in srgb, var(--danger) 4%, var(--surface));
  opacity: 1;
}

.delivery-outbox-note {
  padding: 13px 14px;
  border: 1px dashed color-mix(in srgb, var(--accent) 46%, var(--line-strong));
  border-radius: 12px;
  background: color-mix(in srgb, var(--accent-soft) 46%, var(--surface));
}

.delivery-outbox-note strong {
  display: block;
  color: var(--text);
  font-size: 13px;
}

.delivery-outbox-note p {
  margin: 4px 0 0;
  color: var(--text-soft);
  font-size: 12px;
  line-height: 1.75;
}

.delivery-limit-groups {
  display: flex;
  flex-direction: column;
  gap: 11px;
}

.delivery-limit-group {
  padding: 13px 14px;
  border: 1px solid var(--line);
  border-radius: 13px;
  background: var(--surface-soft);
}

.delivery-limit-group-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px 9px;
  margin-bottom: 11px;
}

.delivery-limit-group-head strong {
  color: var(--text);
  font-size: 12.5px;
}

.delivery-limit-group-head span {
  padding: 1px 8px;
  border-radius: 99px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-size: 10.5px;
  font-weight: 700;
}

.delivery-limit-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px 16px;
}

.delivery-limit-grid.inbound-grid {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}

.delivery-limit-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

.delivery-foot-note {
  margin: 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.7;
}

.dns-missing-ip {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid color-mix(in srgb, #c2831c 42%, var(--line));
  border-radius: 11px;
  color: var(--text-soft);
  background: color-mix(in srgb, #e9ad45 10%, var(--surface));
  font-size: 12px;
  line-height: 1.7;
}

.guide-panel {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-width: 0;
}

.guide-heading {
  align-items: flex-start;
  margin-bottom: 2px;
}

.guide-heading > div:first-child {
  min-width: 0;
}

.guide-panel h2 {
  margin: 5px 0 0;
  font-family: var(--font-serif);
  font-size: 21px;
}

.guide-intro {
  max-width: 880px;
  margin: 6px 0 0;
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.75;
}

.guide-intro code,
.guide-domain code {
  padding: 1px 6px;
  border-radius: 6px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.guide-domain {
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  gap: 3px;
  padding: 8px 12px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--surface-soft);
}

.guide-domain small {
  color: var(--muted);
  font-size: 11.5px;
}

.dns-table-wrap {
  overflow-x: auto;
  border: 1px solid var(--line);
  border-radius: 13px;
  background: var(--surface);
}

.dns-table {
  width: 100%;
  min-width: 720px;
  border-collapse: collapse;
  table-layout: fixed;
}

.dns-table .col-type {
  width: 118px;
}

.dns-table .col-host {
  width: 190px;
}

.dns-table .col-value {
  width: auto;
}

.dns-table th {
  padding: 10px 14px;
  border-bottom: 1px solid var(--line);
  color: var(--text-soft);
  background: var(--surface-soft);
  font-size: 12px;
  font-weight: 800;
  letter-spacing: 0.03em;
  text-align: left;
  white-space: nowrap;
}

.dns-table td {
  padding: 13px 14px;
  border-bottom: 1px solid var(--line);
  text-align: left;
  vertical-align: top;
}

.dns-table tbody tr:last-child td {
  border-bottom: 0;
}

.dns-table tbody tr:hover td {
  background: color-mix(in srgb, var(--accent-soft) 22%, transparent);
}

.dns-type {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 52px;
  padding: 3px 9px;
  border-radius: 8px;
  color: var(--accent-strong);
  background: var(--accent-soft);
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 800;
  letter-spacing: 0.03em;
}

.dns-host {
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 12.5px;
  font-weight: 650;
  line-height: 1.65;
  overflow-wrap: anywhere;
  white-space: normal;
}

.dns-value-cell {
  min-width: 0;
}

.dns-value-line {
  display: flex;
  align-items: flex-start;
  gap: 10px;
}

.dns-value {
  flex: 1;
  min-width: 0;
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 12.5px;
  font-weight: 650;
  line-height: 1.65;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
  word-break: break-word;
  user-select: all;
}

.copy-button {
  display: inline-flex;
  flex-shrink: 0;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 10px;
  border: 1px solid var(--line-strong);
  border-radius: 8px;
  color: var(--text-soft);
  background: var(--surface);
  font: inherit;
  font-size: 11.5px;
  font-weight: 750;
  white-space: nowrap;
  cursor: pointer;
  transition: color 0.16s ease, border-color 0.16s ease, background 0.16s ease;
}

.copy-button:hover {
  border-color: var(--accent);
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.copy-button:focus-visible {
  outline: 2px solid var(--accent-strong);
  outline-offset: 2px;
}

.copy-button.copied {
  border-color: color-mix(in srgb, var(--success) 42%, var(--line));
  color: var(--success);
  background: color-mix(in srgb, var(--success) 9%, var(--surface));
}

.dns-note {
  display: block;
  margin-top: 4px;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.65;
}

.dns-empty {
  padding: 28px 16px !important;
  color: var(--muted) !important;
  font-size: 12.5px;
  line-height: 1.75;
  text-align: center !important;
  background: transparent !important;
}

.guide-callouts {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.dkim-note,
.spf-note {
  margin: 0;
  padding: 11px 13px;
  border-radius: 11px;
  font-size: 12.5px;
  line-height: 1.75;
}

.dkim-note {
  border: 1px dashed color-mix(in srgb, var(--accent) 48%, var(--line-strong));
  color: var(--text-soft);
  background: color-mix(in srgb, var(--accent-soft) 58%, var(--surface));
}

.dkim-note strong {
  color: var(--text);
}

.spf-note {
  border: 1px solid var(--line);
  color: var(--muted);
  background: var(--surface-soft);
}

.network-notes {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}

.network-note {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 12px 13px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--surface-soft);
}

.network-note-icon {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 30px;
  height: 30px;
  border-radius: 9px;
  color: var(--accent-strong);
  background: var(--accent-soft);
}

.network-note strong {
  display: block;
  color: var(--text);
  font-size: 12.5px;
  line-height: 1.55;
}

.network-note p {
  margin: 4px 0 0;
  color: var(--muted);
  font-size: 11.5px;
  line-height: 1.7;
}

@media (max-width: 1020px) {
  .network-notes {
    grid-template-columns: 1fr;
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

  .delivery-identity-grid,
  .delivery-grid-2,
  .relay-options-row,
  .delivery-limit-grid,
  .delivery-limit-grid.inbound-grid,
  .delivery-mode-group {
    grid-template-columns: 1fr;
  }

  .delivery-save-button {
    width: 100%;
  }

  .relay-switch-card {
    align-items: flex-start;
  }

  .guide-heading {
    flex-direction: column;
  }

  .guide-domain {
    width: 100%;
  }

  .dns-table {
    min-width: 640px;
  }

  .dns-table .col-type {
    width: 96px;
  }

  .dns-table .col-host {
    width: 140px;
  }
}
</style>
