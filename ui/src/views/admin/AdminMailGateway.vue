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
  tls_mode: InboundTlsMode
  tls_cert_pem: string
  tls_key_pem: string
  clear_tls: boolean
}>({
  enabled: true,
  hostname: '',
  max_message_mb: 10,
  max_recipients: 25,
  timeout_secs: 60,
  tls_mode: 'opportunistic',
  tls_cert_pem: '',
  tls_key_pem: '',
  clear_tls: false,
})

const tlsModeOptions = [
  { label: '机会性 STARTTLS（推荐）', value: 'opportunistic' },
  { label: '强制 STARTTLS（拒绝明文投递）', value: 'mandatory' },
  { label: '停用 TLS（仅明文，不推荐）', value: 'disabled' },
]

const tlsModeLabel = computed(() => {
  if (!status.value) return loadError.value ? '状态未知' : '正在读取'
  const mode = status.value.tls_mode
  if (mode === 'mandatory') return '强制 STARTTLS'
  if (mode === 'disabled') return 'TLS 已停用'
  return '机会性 STARTTLS'
})
const tlsConfigured = computed(() => Boolean(status.value?.tls_cert_configured && status.value?.tls_key_configured))
const mailboxDomain = computed(() => policy.value?.domain || 'example.com')
const mxHost = computed(() => form.hostname.trim() || `mail.${mailboxDomain.value}`)
const formDisabled = computed(() => saving.value || loading.value || loadError.value || !status.value)

function normalizeTlsMode(value: string): InboundTlsMode {
  return value === 'mandatory' || value === 'disabled' ? value : 'opportunistic'
}

function applySettings(settings: InboundSettingsView) {
  form.enabled = settings.enabled
  form.hostname = settings.hostname
  form.max_message_mb = settings.max_message_mb
  form.max_recipients = settings.max_recipients
  form.timeout_secs = settings.timeout_secs
  form.tls_mode = normalizeTlsMode(settings.tls_mode)
  form.tls_cert_pem = ''
  form.tls_key_pem = ''
  form.clear_tls = false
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
  const cert = form.tls_cert_pem.trim()
  const key = form.tls_key_pem.trim()
  if (form.clear_tls && (cert || key)) {
    message.warning('勾选清除证书时，请不要同时粘贴新的证书或私钥')
    return
  }
  const payload: InboundSettingsUpdate = {
    enabled: form.enabled,
    hostname,
    max_message_mb: form.max_message_mb,
    max_recipients: form.max_recipients,
    timeout_secs: form.timeout_secs,
    tls_mode: form.tls_mode,
    clear_tls: form.clear_tls,
  }
  if (cert) payload.tls_cert_pem = cert
  if (key) payload.tls_key_pem = key

  saving.value = true
  try {
    const updated = await mailboxApi.updateInboundConfig(payload)
    status.value = updated
    applySettings(updated)
    message.success('收信设置已保存，内置 Postfix 将在数秒内自动热重载')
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
        <p class="eyebrow">BUILT-IN MTA</p>
        <h1>收信网关</h1>
        <p>在这里配置内置 Postfix 与收信服务的全部邮件参数，保存后自动同步并热重载，无需编辑 <code>.env</code> 或重启容器。</p>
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
        <strong>外部 MTA → Postfix:25（{{ tlsModeLabel }}） → 内置收信服务 → 我的收件箱</strong>
        <small>Postfix 使用 MySQL 中的邮箱目录实时校验域名与收件地址，只转发到本站收件箱，不对外转发邮件。</small>
      </div>
      <div class="hero-badges">
        <span class="status-badge" :class="{ off: status && !status.enabled, unknown: !status }">
          <n-icon :component="CheckmarkCircleOutline" />
          {{ status ? (status.enabled ? '收信已启用' : '收信已停用') : loadError ? '状态加载失败' : '正在读取收信状态' }}
        </span>
        <span class="status-badge neutral">
          <n-icon :component="ShieldCheckmarkOutline" />
          {{ !status ? 'TLS 状态未知' : tlsConfigured ? '自定义 TLS 证书' : '自动自签证书 / 无证书' }}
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
              <small>关闭后 Rust 收信监听停止，Postfix 拒收外部收件；重新开启约数秒内恢复。邮箱地址本身不会被删除。</small>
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
            <p class="field-hint">用于 Postfix 的 SMTP 欢迎语、Received 头、TLS 主机名校验和自签证书 CN/SAN；请填写 MX 记录指向的完整域名。</p>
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
              <small>允许 1–50 MB；Postfix 与收信服务同时执行限制，超限返回 552 且不入库。</small>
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
              <small>允许 10–300 秒；同时应用于收信服务连接读取与 Postfix 的 smtpd 超时。</small>
            </div>
          </div>
        </section>

        <section class="admin-panel">
          <div class="panel-heading">
            <div>
              <p class="eyebrow">TRANSPORT SECURITY</p>
              <h2>STARTTLS 与证书</h2>
            </div>
            <div class="cert-flags">
              <n-tag size="small" :bordered="false" :type="status?.tls_cert_configured ? 'success' : 'default'">
                证书：{{ status?.tls_cert_configured ? '已配置' : '未配置' }}
              </n-tag>
              <n-tag size="small" :bordered="false" :type="status?.tls_key_configured ? 'success' : 'default'">
                私钥：{{ status?.tls_key_configured ? '已配置' : '未配置' }}
              </n-tag>
            </div>
          </div>
          <div class="field-block">
            <label for="mta-tls-mode">TLS 模式</label>
            <n-select id="mta-tls-mode" v-model:value="form.tls_mode" :options="tlsModeOptions" :disabled="formDisabled" />
            <p class="field-hint">
              <template v-if="form.tls_mode === 'opportunistic'">对外声明 STARTTLS，支持加密的发件服务器会自动升级加密；未启用 TLS 的发件方仍可明文投递。</template>
              <template v-else-if="form.tls_mode === 'mandatory'">强制所有外部发件服务器使用 STARTTLS，明文投递会被拒绝。请确保已上传可信证书或接受自签证书带来的兼容性影响。</template>
              <template v-else>不提供 STARTTLS，邮件以明文传输，仅建议在隔离测试环境使用。</template>
            </p>
          </div>

          <div class="tls-grid" :class="{ muted: form.tls_mode === 'disabled' || form.clear_tls }">
            <div class="field-block">
              <label for="mta-cert">TLS 证书链（PEM）</label>
              <n-input
                id="mta-cert"
                v-model:value="form.tls_cert_pem"
                type="textarea"
                :autosize="{ minRows: 4, maxRows: 7 }"
                :disabled="formDisabled || form.tls_mode === 'disabled' || form.clear_tls"
                :placeholder="status?.tls_cert_configured ? '已配置，留空保持不变；粘贴新证书可替换' : '-----BEGIN CERTIFICATE----- …（留空则自动生成自签证书）'"
              />
              <small>支持完整证书链，例如 Let's Encrypt 的 fullchain.pem 内容。保存后不会在页面回显。</small>
            </div>
            <div class="field-block">
              <label for="mta-key">TLS 私钥（PEM）</label>
              <n-input
                id="mta-key"
                v-model:value="form.tls_key_pem"
                type="textarea"
                :autosize="{ minRows: 4, maxRows: 7 }"
                :disabled="formDisabled || form.tls_mode === 'disabled' || form.clear_tls"
                :placeholder="status?.tls_key_configured ? '已配置，留空保持不变；粘贴新私钥可替换' : '-----BEGIN PRIVATE KEY----- …（不会回显）'"
              />
              <small>私钥仅保存到受保护的数据库设置和共享运行时文件，接口只返回「已配置」标记，绝不回显内容。</small>
            </div>
          </div>
          <div v-if="tlsConfigured" class="clear-tls-row">
            <n-checkbox v-model:checked="form.clear_tls" :disabled="formDisabled">
              清除后台保存的证书与私钥，恢复为按主机名自动生成的自签证书
            </n-checkbox>
          </div>
          <p v-if="!tlsConfigured && form.tls_mode !== 'disabled'" class="field-hint tls-fallback">
            当前未上传证书：保存后内置 Postfix 会为 <code>{{ mxHost }}</code> 自动生成自签证书并启用 STARTTLS。生产环境建议上传受信任的证书链与私钥。
          </p>
        </section>
      </div>

      <aside class="gateway-aside">
        <section class="admin-panel guide-panel">
          <p class="eyebrow">DNS &amp; NETWORK</p>
          <h2>上线检查清单</h2>
          <p class="guide-intro">邮件域名在「邮箱管理 → 注册自动分配规则」中设置；以下记录由收信网关配置自动生成，保存后请到域名服务商处配置。</p>
          <div class="dns-record">
            <span>MX 记录</span>
            <code>{{ mailboxDomain }} → {{ mxHost }}（优先级 10）</code>
            <small>把该域名的外部邮件交给内置 Postfix。</small>
          </div>
          <div class="dns-record">
            <span>A / AAAA 记录</span>
            <code>{{ mxHost }} → 服务器公网 IP</code>
            <small>建议同时设置 PTR 反向解析，提升投递信誉。</small>
          </div>
          <div class="dns-record">
            <span>公网入站端口</span>
            <code>TCP 25 → postfix:25</code>
            <small>Docker Compose 默认把宿主机 25 端口映射到内置 Postfix；还需在防火墙/安全组放行。宿主机 25 被占用时可使用 Compose 覆盖文件调整映射。</small>
          </div>
          <div class="dns-record">
            <span>发信与收信分离</span>
            <small>这里只配置外部 → 站内的收信。验证码、找回密码、订阅通知等站内发信仍使用「站点设置」对应的出站 SMTP 配置。</small>
          </div>
          <div class="sync-note">
            <n-icon :size="18" :component="ShieldCheckmarkOutline" />
            <span>保存后约 2–5 秒同步到 Postfix 并自动重载；新邮箱、停用邮箱由 Postfix 直接查询 MySQL 实时生效。</span>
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

.status-badge.off {
  color: var(--muted);
  background: var(--surface-soft);
}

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

.field-hint.tls-fallback {
  margin-top: 12px;
  padding: 10px 12px;
  border: 1px dashed var(--line-strong);
  border-radius: 11px;
  background: var(--surface-soft);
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

.tls-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 14px;
  margin-top: 16px;
}

.tls-grid.muted {
  opacity: 0.62;
}

.clear-tls-row {
  margin-top: 14px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--surface-soft);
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

  .limits-grid,
  .tls-grid {
    grid-template-columns: 1fr;
  }
}
</style>
