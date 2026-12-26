export interface ApiResponse<T> {
  code: number
  message: string
  data: T | null
}

export interface PageData<T> {
  items: T[]
  total: number
  page: number
  size: number
}

export interface UserView {
  id: number
  username: string
  email: string | null
  nickname: string
  avatar: string | null
  email_verified: boolean
  created_at: string | null
  updated_at: string | null
}

export interface UserMailboxView {
  id: number
  address: string
  local_part: string
  domain: string
  display_name: string | null
  status: 'active' | 'disabled' | string
  source: 'auto' | 'admin' | string
  created_at: string | null
}

export interface MailboxPolicy {
  domain: string
  auto_assign: boolean
}

export type InboundTlsMode = 'opportunistic' | 'mandatory' | 'disabled'

export interface InboundSettingsView {
  enabled: boolean
  hostname: string
  max_message_mb: number
  max_recipients: number
  timeout_secs: number
  tls_mode: InboundTlsMode | string
  tls_cert_configured: boolean
  tls_key_configured: boolean
  public_ip: string | null
  dns_guide: DnsRecordGuide[]
}

/** 上线检查清单中的一条 DNS / PTR 记录，完全由服务端生成。 */
export interface DnsRecordGuide {
  record_type: string
  /** 相对邮箱域名的主机记录（@、mail、_dmarc），PTR 记录为公网 IP。 */
  host: string
  /** 可直接粘贴到域名/反向解析控制台的记录值。 */
  value: string
  note: string
}

/** 管理员可修改的附件限制（外发用于写信窗口与发送校验，入站用于收信解析）。 */
export interface MailLimitsView {
  outbound_max_attachments: number
  outbound_max_total_mb: number
  inbound_max_attachments: number
  inbound_max_single_mb: number
  inbound_max_total_mb: number
}

/** GET/PUT /admin/mailboxes/delivery-config 返回的运行时邮件配置（永不包含中继密码明文）。 */
export interface MailRuntimeView {
  mode: DeliveryMode
  hostname: string
  default_from: string
  direct_port: number
  direct_mx_override: string | null
  relay_host: string
  relay_port: number
  relay_username: string | null
  relay_password_configured: boolean
  relay_starttls: boolean
  public_ip: string | null
  diagnostic_probe_domain: string | null
  limits: MailLimitsView
}

/** PUT delivery-config 的可写字段；relay_password 只写且不返回。 */
export interface UpdateMailRuntimePayload {
  mode: DeliveryMode
  hostname: string
  default_from: string
  direct_port: number
  direct_mx_override: string | null
  relay_host: string
  relay_port: number
  relay_username: string | null
  relay_password?: string
  clear_relay_password?: boolean
  relay_starttls: boolean
  public_ip: string | null
  diagnostic_probe_domain: string | null
  limits: MailLimitsView
}

export interface InboundSettingsUpdate {
  enabled: boolean
  hostname: string
  max_message_mb: number
  max_recipients: number
  timeout_secs: number
  tls_mode: InboundTlsMode
  tls_cert_pem?: string
  tls_key_pem?: string
  clear_tls?: boolean
}

export interface MailboxItem extends UserMailboxView {
  user_id: number | null
  owner_username: string | null
  owner_nickname: string | null
  notes: string | null
  updated_at: string | null
}

export interface MailboxStats {
  total: number
  active: number
  disabled: number
  bound: number
  unbound: number
  auto_assigned: number
}

export interface MailboxCreatePayload {
  address?: string | null
  local_part?: string | null
  display_name?: string | null
  user_id?: number | null
  status?: 'active' | 'disabled'
  notes?: string | null
}

export interface MailboxUpdatePayload {
  address?: string
  display_name?: string | null
  user_id?: number | null
  status?: 'active' | 'disabled'
  notes?: string | null
}

export interface MailboxUserOption {
  id: number
  username: string
  nickname: string
  email: string | null
  mailbox_id: number | null
  mailbox_address: string | null
}

export interface InboxMessageSummary {
  id: number
  mailbox_id: number
  sender: string
  from_name: string | null
  from_email: string
  subject: string
  preview: string
  size_bytes: number
  received_at: string | null
  read_at: string | null
  is_read: boolean
}

export interface InboxMessageDetail extends InboxMessageSummary {
  to_email: string
  body_text: string
  body_html: string | null
  attachments: MailAttachment[]
}

export type DeliveryMode = 'direct' | 'relay' | 'outbox'

/** 已存储的邮件附件元数据（下载时通过专用二进制接口获取内容）。 */
export interface MailAttachment {
  id: number
  filename: string
  content_type: string
  size_bytes: number
}

export interface InboxPage {
  mailbox: UserMailboxView | null
  items: InboxMessageSummary[]
  total: number
  unread: number
  page: number
  size: number
  delivery_mode: DeliveryMode
  delivery_available: boolean
  limits: MailLimitsView
}

export type SentMessageStatus = 'pending' | 'outbox' | 'sent' | 'failed' | 'bounced'

export interface SentMessageSummary {
  id: number
  mailbox_id: number
  from_email: string
  from_name: string | null
  to_emails: string[]
  cc_emails: string[]
  bcc_emails: string[]
  subject: string
  preview: string
  status: SentMessageStatus
  error?: string | null
  attempts: number
  max_attempts: number
  created_at: string | null
  last_attempt_at: string | null
  sent_at: string | null
}

export interface SentMessageDetail extends SentMessageSummary {
  message_id: string | null
  body_text: string
  body_html: string | null
  attachments: MailAttachment[]
}

export interface SentPage {
  items: SentMessageSummary[]
  total: number
  page: number
  size: number
  delivery_mode: DeliveryMode
  delivery_available: boolean
}

export interface SendMailPayload {
  to: string[]
  cc?: string[]
  bcc?: string[]
  subject: string
  body_text: string
  /** 富文本编辑器的 innerHTML（后端会按白名单清洗）。 */
  body_html?: string
  attachments?: MailAttachmentUpload[]
}

/** 写信时随 JSON 提交的附件：data_base64 为不含 data URL 前缀的纯 Base64。 */
export interface MailAttachmentUpload {
  filename: string
  content_type?: string
  data_base64: string
}

/** 写信窗口中已选择、正在读取或已读成 Base64 的附件。 */
export interface ComposerAttachment {
  uid: string
  filename: string
  contentType: string
  size: number
  file: File
  dataBase64: string
  reading: boolean
}

/** 写信窗口暴露给 AdminInbox 的草稿快照（正文直接取自编辑器 DOM）。 */
export interface ComposerDraft {
  to: string
  cc: string
  bcc: string
  subject: string
  bodyHtml: string
  bodyText: string
  attachments: ComposerAttachment[]
}

export type DiagnosticOverallStatus = 'ok' | 'warning' | 'error'
export type DiagnosticCheckStatus = 'pass' | 'warn' | 'fail' | 'skip'

export interface DiagnosticCheck {
  id: string
  label: string
  status: DiagnosticCheckStatus | string
  summary: string
  detail: string
}

/** POST /api/inbox/diagnostics 的真实探测报告。 */
export interface DiagnosticReport {
  status: DiagnosticOverallStatus | string
  summary: string
  checked_at: string
  duration_ms: number
  mailbox: UserMailboxView | null
  delivery_mode: DeliveryMode
  checks: DiagnosticCheck[]
  test_message_id: number | null
  test_subject: string | null
}

export interface Profile {
  user: UserView
  roles: string[]
  permissions: string[]
  mailbox?: UserMailboxView | null
}

export interface UpdateProfilePayload {
  nickname: string
  email: string
  avatar?: string | null
  current_password?: string
}

export interface AuthResponse extends Profile {
  token: string
}

export interface SetupPayload {
  site_name: string
  site_description?: string
  admin_username: string
  admin_email: string
  admin_password: string
  admin_nickname?: string
  setup_token?: string
}

export interface TagItem {
  id: number
  name: string
  article_count: number
}

export interface CategoryItem {
  id: number
  name: string
  icon: string | null
  article_count: number
}

export type ArticleStatus = 0 | 1 | 2

export interface ArticleCard {
  id: number
  slug: string
  title: string
  summary: string
  cover: string | null
  author_id: number | null
  author_name: string
  author_avatar: string | null
  category_id: number | null
  category_name: string
  tags: TagItem[]
  publish_time: string | null
  update_time: string | null
  status: ArticleStatus
  views: number
  likes: number
  reading_minutes: number
  deleted_at: string | null
}

export interface ArticleNav {
  id: number
  slug: string
  title: string
}

export interface ArticleDetail extends ArticleCard {
  markdown: string
  seo_title: string | null
  seo_description: string | null
  seo_keywords: string | null
  og_image: string | null
  canonical_url: string | null
  preview_token?: string
  liked: boolean
  prev: ArticleNav | null
  next: ArticleNav | null
}

export interface ArticlePayload {
  title: string
  category_id: number
  markdown: string
  cover?: string | null
  tags: string[]
  status: ArticleStatus
  slug?: string | null
  seo_title?: string | null
  seo_description?: string | null
  seo_keywords?: string | null
  og_image?: string | null
  canonical_url?: string | null
  scheduled_time?: string | null
}

export interface ArticleQuery {
  page?: number
  size?: number
  keyword?: string
  q?: string
  category_id?: number
  tag_id?: number
  author_id?: number
  year?: number
  month?: number
  sort?: string
}

export interface AdminArticleQuery {
  page?: number
  size?: number
  keyword?: string
  status?: number
}

export interface LikeResult {
  likes: number
  liked: boolean
}

export interface CommentItem {
  id: number
  article_id: number
  parent_id: number | null
  user_id: number | null
  author_name: string
  qq: string
  web_url: string | null
  content: string
  status: number
  created_at: string | null
  replies: CommentItem[]
  can_manage: boolean
  manage_token?: string
}

export interface CommentPayload {
  qq: string
  web_url?: string | null
  content: string
  parent_id?: number | null
  captcha_id?: string | null
  captcha_answer?: string | null
}

export interface CaptchaData {
  captcha_id: string
  question: string
  required: boolean
  expires_in_seconds: number
}

export interface AdminComment {
  id: number
  article_id: number
  article_title: string
  parent_id: number | null
  author_name: string
  qq: string
  content: string
  status: number
  created_at: string | null
}

export interface DailyStatPoint {
  date: string
  views: number
  likes: number
  articles: number
  comments: number
  users: number
  subscribers: number
}

export interface DashboardStats {
  articles_total: number
  articles_published: number
  articles_draft: number
  articles_scheduled: number
  articles_trash: number
  comments_total: number
  comments_pending: number
  categories_total: number
  tags_total: number
  users_total: number | null
  views_total: number
  likes_total: number
  subscribers_total: number
}

export interface DashboardData {
  stats: DashboardStats
  recent_articles: ArticleCard[]
  recent_comments: AdminComment[]
  trends: DailyStatPoint[]
}

export interface AdminUser {
  id: number
  username: string
  email: string | null
  nickname: string
  avatar: string | null
  email_verified: boolean
  role_id: number | null
  role_name: string
  created_at: string | null
}

export interface UpdateUserPayload {
  nickname: string
  email?: string | null
  avatar?: string | null
  role_id?: number | null
  email_verified?: boolean | null
  new_password?: string | null
}

export interface PermissionItem {
  id: number
  code: string
  name: string
}

export interface RoleItem {
  id: number
  name: string
  description: string | null
  is_system: boolean
  permission_ids: number[]
  user_count: number
}

export interface RolePayload {
  name: string
  description?: string | null
  permission_ids: number[]
}

export interface TimelineItem {
  id: number
  type: 'info' | 'success' | 'warning' | 'error'
  title: string
  content: string | null
  time: string | null
}

export interface TimelinePayload {
  type: 'info' | 'success' | 'warning' | 'error'
  title: string
  content?: string | null
  time?: string | null
}

export interface SiteSettings {
  site_name: string
  site_description: string
  hero_badge: string
  hero_title: string
  hero_quote: string
  hero_description: string
  hero_button_text: string
  hero_background_image: string
  hero_left_image: string
  hero_right_image: string
  author_name: string
  author_avatar: string
  author_bio: string
  footer_text: string
  footer_html: string
  icp: string
  comment_require_approval: boolean
  theme_color: string
}

export interface UploadResult {
  id: number
  url: string
  thumbnail_url: string
  medium_url?: string
  srcset?: string
  name: string
  size: number
  original_size: number
  width: number
  height: number
}

export interface MediaItem {
  id: number
  file_name: string
  original_name: string
  url: string
  thumbnail_url: string | null
  medium_url: string | null
  mime_type: string
  size_bytes: number
  width: number
  height: number
  uploaded_by: number | null
  created_at: string | null
}

export interface OrphanList {
  count: number
  total_bytes: number
  items: MediaItem[]
}

export interface CleanupResult {
  deleted_count: number
  freed_bytes: number
}

export interface RevisionMeta {
  id: number
  title: string
  editor_name: string | null
  status: number
  created_at: string | null
}

export interface RevisionDetail {
  id: number
  article_id: number
  title: string
  markdown: string
  category_id: number | null
  tags: string[]
  cover: string | null
  status: number
  created_at: string | null
}

export interface ArchiveArticle {
  id: number
  slug: string
  title: string
  publish_time: string | null
}

export interface ArchiveMonth {
  month: number
  articles: ArchiveArticle[]
}

export interface ArchiveYear {
  year: number
  count: number
  months: ArchiveMonth[]
}

export interface AuthorProfile {
  id: number
  username: string
  nickname: string
  avatar: string | null
  article_count: number
  total_views: number
  total_likes: number
  joined_at: string | null
}

export interface NotificationItem {
  id: number
  kind: string
  title: string
  content: string
  link: string | null
  read: boolean
  created_at: string | null
}

export interface NotificationPage {
  items: NotificationItem[]
  total: number
  unread: number
  page: number
  size: number
}

export interface AuditLogItem {
  id: number
  user_id: number | null
  username: string | null
  action: string
  resource_type: string | null
  resource_id: string | null
  detail: string | null
  ip: string | null
  created_at: string | null
}

export interface EmailOutboxItem {
  id: number
  to_email: string
  subject: string
  status: string
  error: string | null
  body_preview: string
  created_at: string | null
}

export interface SubscriberItem {
  id: number
  email: string
  name: string | null
  status: string
  created_at: string | null
  confirmed_at: string | null
}

export interface SubscribeResult {
  status: string
  message: string
}

export interface ImportResult {
  categories_created: number
  tags_created: number
  articles_created: number
  comments_created: number
  settings_updated: boolean
  skipped_articles: string[]
}

export interface SeoPushChannelConfig {
  enabled: boolean
  configured: boolean
  note: string
}

export interface SeoPushConfigView {
  public_url: string
  auto_submit: boolean
  timeout_secs: number
  active_channels: string[]
  indexnow_enabled: boolean
  indexnow_endpoint: string
  indexnow_key_location: string
  indexnow_key: string
  baidu_configured: boolean
  baidu_site: string
  baidu_endpoint: string
  bing_configured: boolean
  bing_site_url: string
  google_configured: boolean
  google_site_url: string
  updated_at: string | null
  google: SeoPushChannelConfig
}

export interface SeoPushUpdatePayload {
  auto_submit: boolean
  indexnow_enabled: boolean
  indexnow_key?: string
  indexnow_endpoint?: string
  indexnow_key_location?: string
  baidu_token?: string
  clear_baidu_token?: boolean
  baidu_site?: string
  baidu_endpoint?: string
  bing_api_key?: string
  clear_bing_api_key?: boolean
  bing_site_url?: string
  google_service_account_json?: string
  clear_google_service_account?: boolean
  google_site_url?: string
  timeout_secs: number
}

export interface SeoPushLogItem {
  id: number
  article_id: number
  article_title: string
  channel: string
  url: string
  status: 'success' | 'failed' | string
  http_status: number | null
  message: string | null
  created_at: string | null
}

export interface SeoManualPushResult {
  queued: boolean
  channels: string[]
}

export interface IndexEngineStatus {
  status: 'indexed' | 'not_indexed' | 'unknown' | 'error' | 'unconfigured' | 'unsupported' | 'unchecked' | string
  detail: string | null
  http_status: number | null
  checked_at: string | null
}

export interface ArticleIndexStatus {
  id: number
  title: string
  slug: string
  url: string
  publish_time: string | null
  update_time: string | null
  google: IndexEngineStatus
  bing: IndexEngineStatus
  baidu: IndexEngineStatus
  last_checked_at: string | null
}

export interface SyncTargetView {
  id: number
  name: string
  platform: 'wechat_mp' | 'webhook' | string
  enabled: boolean
  app_id: string | null
  app_secret_configured: boolean
  default_thumb_media_id: string | null
  author: string | null
  api_base: string | null
  url: string | null
  token_configured: boolean
  secret_configured: boolean
  timeout_secs: number
  created_at: string | null
  updated_at: string | null
}

export interface SyncTargetPayload {
  name?: string
  platform?: string
  enabled?: boolean
  app_id?: string
  app_secret?: string
  default_thumb_media_id?: string
  author?: string
  api_base?: string
  url?: string
  token?: string
  secret?: string
  timeout_secs?: number
  clear_secrets?: boolean
}

export interface SyncLogItem {
  id: number
  article_id: number
  target_id: number
  target_name: string
  platform: string
  article_version: string
  status: string
  attempts: number
  http_status: number | null
  remote_id: string | null
  remote_url: string | null
  detail: string | null
  created_at: string | null
  updated_at: string | null
}
