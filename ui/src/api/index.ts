import http, { request } from './http'
import type {
  AdminArticleQuery,
  AdminComment,
  AdminUser,
  ArchiveYear,
  ArticleCard,
  ArticleDetail,
  ArticleIndexStatus,
  SyncLogItem,
  SyncTargetPayload,
  SyncTargetView,
  ArticlePayload,
  ArticleQuery,
  AuditLogItem,
  AuthResponse,
  AuthorProfile,
  CaptchaData,
  CategoryItem,
  CleanupResult,
  CommentItem,
  CommentPayload,
  DashboardData,
  DiagnosticReport,
  EmailOutboxItem,
  ImportResult,
  InboundSettingsUpdate,
  InboundSettingsView,
  InboxMessageDetail,
  InboxPage,
  LikeResult,
  MailboxCreatePayload,
  MailboxItem,
  MailboxPolicy,
  MailboxStats,
  MailboxUpdatePayload,
  MailboxUserOption,
  MailRuntimeView,
  MediaItem,
  NotificationPage,
  OrphanList,
  PageData,
  PermissionItem,
  Profile,
  RevisionDetail,
  RevisionMeta,
  SeoManualPushResult,
  SeoPushConfigView,
  SeoPushLogItem,
  SeoPushUpdatePayload,
  RoleItem,
  RolePayload,
  SendMailPayload,
  SentMessageDetail,
  SentPage,
  SetupPayload,
  SiteSettings,
  SubscriberItem,
  SubscribeResult,
  TagItem,
  TimelineItem,
  TimelinePayload,
  UpdateUserPayload,
  UpdateProfilePayload,
  UpdateMailRuntimePayload,
  UploadResult,
  UserMailboxView,
} from '@/types'

export const setupApi = {
  status: () => request<{ needs_setup: boolean }>({ url: '/setup/status', method: 'GET' }),
  install: (data: SetupPayload) => request<AuthResponse>({ url: '/setup/install', method: 'POST', data }),
}

export const authApi = {
  login: (data: { username: string; password: string }) =>
    request<AuthResponse>({ url: '/auth/login', method: 'POST', data }),
  register: (data: { username: string; email?: string; password: string; nickname?: string }) =>
    request<AuthResponse>({ url: '/auth/register', method: 'POST', data }),
  me: () => request<Profile>({ url: '/auth/me', method: 'GET' }),
  updateProfile: (data: UpdateProfilePayload) =>
    request<Profile>({ url: '/auth/profile', method: 'PUT', data }),
  changePassword: (data: { current_password: string; new_password: string }) =>
    request<boolean>({ url: '/auth/password', method: 'PUT', data }),
  verifyEmail: (token: string) =>
    request<boolean>({ url: '/auth/verify-email', method: 'POST', data: { token } }),
  resendVerification: () => request<boolean>({ url: '/auth/verify-email/resend', method: 'POST' }),
  forgotPassword: (email: string) =>
    request<boolean>({ url: '/auth/forgot-password', method: 'POST', data: { email } }),
  resetPassword: (token: string, new_password: string) =>
    request<boolean>({ url: '/auth/reset-password', method: 'POST', data: { token, new_password } }),
}

export const mailboxApi = {
  policy: () => request<MailboxPolicy>({ url: '/mailboxes/policy', method: 'GET' }),
  me: () => request<UserMailboxView | null>({ url: '/mailboxes/me', method: 'GET' }),
  adminList: (params: { page?: number; size?: number; keyword?: string; status?: string; binding?: string; domain?: string; user_id?: number } = {}) =>
    request<PageData<MailboxItem>>({ url: '/admin/mailboxes', method: 'GET', params }),
  get: (id: number) => request<MailboxItem>({ url: `/admin/mailboxes/${id}`, method: 'GET' }),
  create: (data: MailboxCreatePayload) => request<MailboxItem>({ url: '/admin/mailboxes', method: 'POST', data }),
  update: (id: number, data: MailboxUpdatePayload) =>
    request<MailboxItem>({ url: `/admin/mailboxes/${id}`, method: 'PUT', data }),
  remove: (id: number) => request<boolean>({ url: `/admin/mailboxes/${id}`, method: 'DELETE' }),
  stats: () => request<MailboxStats>({ url: '/admin/mailboxes/stats', method: 'GET' }),
  config: () => request<MailboxPolicy>({ url: '/admin/mailboxes/config', method: 'GET' }),
  updateConfig: (data: MailboxPolicy) => request<MailboxPolicy>({ url: '/admin/mailboxes/config', method: 'PUT', data }),
  inboundConfig: () => request<InboundSettingsView>({ url: '/admin/mailboxes/inbound-config', method: 'GET' }),
  updateInboundConfig: (data: InboundSettingsUpdate) =>
    request<InboundSettingsView>({ url: '/admin/mailboxes/inbound-config', method: 'PUT', data }),
  deliveryConfig: () => request<MailRuntimeView>({ url: '/admin/mailboxes/delivery-config', method: 'GET' }),
  updateDeliveryConfig: (data: UpdateMailRuntimePayload) =>
    request<MailRuntimeView>({ url: '/admin/mailboxes/delivery-config', method: 'PUT', data }),
  userOptions: (keyword?: string) =>
    request<MailboxUserOption[]>({ url: '/admin/mailboxes/user-options', method: 'GET', params: { keyword: keyword || undefined } }),
}

export const inboxApi = {
  list: (params: { page?: number; size?: number; keyword?: string; unread_only?: boolean } = {}) =>
    request<InboxPage>({ url: '/inbox/messages', method: 'GET', params }),
  get: (id: number) => request<InboxMessageDetail>({ url: `/inbox/messages/${id}`, method: 'GET' }),
  remove: (id: number) => request<boolean>({ url: `/inbox/messages/${id}`, method: 'DELETE' }),
  readAll: () => request<number>({ url: '/inbox/messages/read-all', method: 'POST' }),
  adminList: (mailboxId: number, params: { page?: number; size?: number; keyword?: string; unread_only?: boolean } = {}) =>
    request<InboxPage>({ url: `/admin/mailboxes/${mailboxId}/messages`, method: 'GET', params }),
  adminGet: (mailboxId: number, messageId: number) =>
    request<InboxMessageDetail>({ url: `/admin/mailboxes/${mailboxId}/messages/${messageId}`, method: 'GET' }),
  adminRemove: (mailboxId: number, messageId: number) =>
    request<boolean>({ url: `/admin/mailboxes/${mailboxId}/messages/${messageId}`, method: 'DELETE' }),
  adminReadAll: (mailboxId: number) =>
    request<number>({ url: `/admin/mailboxes/${mailboxId}/messages/read-all`, method: 'POST' }),
  send: (data: SendMailPayload) => request<SentMessageDetail>({ url: '/inbox/send', method: 'POST', data }),
  sentList: (params: { page?: number; size?: number; keyword?: string; status?: string } = {}) =>
    request<SentPage>({ url: '/inbox/sent', method: 'GET', params }),
  sentGet: (id: number) => request<SentMessageDetail>({ url: `/inbox/sent/${id}`, method: 'GET' }),
  sentRemove: (id: number) => request<boolean>({ url: `/inbox/sent/${id}`, method: 'DELETE' }),
  sentRetry: (id: number) => request<SentMessageDetail>({ url: `/inbox/sent/${id}/retry`, method: 'POST' }),
  /**
   * 真实收发信自检：后端会探测本机 ESMTP、外发通道与公网 MX，并真实发送测试邮件，
   * 耗时可能达到数秒，因此单请求超时放宽到 45 秒。config.timeout 由 request 原样透传给 axios。
   */
  diagnose: () => request<DiagnosticReport>({ url: '/inbox/diagnostics', method: 'POST', timeout: 45000 }),
  /** 下载我的收件箱附件：响应是原始二进制 Blob，不是 ApiResponse JSON。 */
  downloadInboxAttachment: async (messageId: number, attachmentId: number): Promise<Blob> => {
    const response = await http.get<Blob>(
      `/inbox/messages/${messageId}/attachments/${attachmentId}`,
      { responseType: 'blob', timeout: 60000 },
    )
    return response.data
  },
  /** 下载我的已发送附件。 */
  downloadSentAttachment: async (sentId: number, attachmentId: number): Promise<Blob> => {
    const response = await http.get<Blob>(
      `/inbox/sent/${sentId}/attachments/${attachmentId}`,
      { responseType: 'blob', timeout: 60000 },
    )
    return response.data
  },
  /** 管理员查看他人邮箱时下载附件，必须使用管理员专属路由。 */
  adminDownloadAttachment: async (mailboxId: number, messageId: number, attachmentId: number): Promise<Blob> => {
    const response = await http.get<Blob>(
      `/admin/mailboxes/${mailboxId}/messages/${messageId}/attachments/${attachmentId}`,
      { responseType: 'blob', timeout: 60000 },
    )
    return response.data
  },
}

export const articleApi = {
  list: (params: ArticleQuery = {}) => request<PageData<ArticleCard>>({ url: '/articles', method: 'GET', params }),
  get: (idOrSlug: number | string) => request<ArticleDetail>({ url: `/articles/${encodeURIComponent(String(idOrSlug))}`, method: 'GET' }),
  getPreview: (token: string) => request<ArticleDetail>({ url: `/preview/${encodeURIComponent(token)}`, method: 'GET' }),
  related: (idOrSlug: number | string, limit = 4) =>
    request<ArticleCard[]>({ url: `/articles/${encodeURIComponent(String(idOrSlug))}/related`, method: 'GET', params: { limit } }),
  like: (idOrSlug: number | string) =>
    request<LikeResult>({ url: `/articles/${encodeURIComponent(String(idOrSlug))}/like`, method: 'POST' }),
  unlike: (idOrSlug: number | string) =>
    request<LikeResult>({ url: `/articles/${encodeURIComponent(String(idOrSlug))}/like`, method: 'DELETE' }),
  archives: () => request<ArchiveYear[]>({ url: '/archives', method: 'GET' }),
  adminList: (params: AdminArticleQuery = {}) =>
    request<PageData<ArticleCard>>({ url: '/admin/articles', method: 'GET', params }),
  trash: (params: AdminArticleQuery = {}) =>
    request<PageData<ArticleCard>>({ url: '/admin/articles/trash', method: 'GET', params }),
  adminGet: (id: number) => request<ArticleDetail>({ url: `/admin/articles/${id}`, method: 'GET' }),
  create: (data: ArticlePayload) => request<ArticleDetail>({ url: '/admin/articles', method: 'POST', data }),
  update: (id: number, data: ArticlePayload) =>
    request<ArticleDetail>({ url: `/admin/articles/${id}`, method: 'PUT', data }),
  remove: (id: number) => request<boolean>({ url: `/admin/articles/${id}`, method: 'DELETE' }),
  restore: (id: number) => request<boolean>({ url: `/admin/articles/${id}/restore`, method: 'POST' }),
  purge: (id: number) => request<boolean>({ url: `/admin/articles/${id}/purge`, method: 'DELETE' }),
  revisions: (id: number) => request<RevisionMeta[]>({ url: `/admin/articles/${id}/revisions`, method: 'GET' }),
  revision: (id: number, revisionId: number) =>
    request<RevisionDetail>({ url: `/admin/articles/${id}/revisions/${revisionId}`, method: 'GET' }),
  restoreRevision: (id: number, revisionId: number) =>
    request<ArticleDetail>({ url: `/admin/articles/${id}/revisions/${revisionId}/restore`, method: 'POST' }),
}

export const categoryApi = {
  list: () => request<CategoryItem[]>({ url: '/categories', method: 'GET' }),
  create: (data: { name: string; icon?: string | null }) =>
    request<CategoryItem>({ url: '/admin/categories', method: 'POST', data }),
  update: (id: number, data: { name: string; icon?: string | null }) =>
    request<CategoryItem>({ url: `/admin/categories/${id}`, method: 'PUT', data }),
  remove: (id: number) => request<boolean>({ url: `/admin/categories/${id}`, method: 'DELETE' }),
}

export const tagApi = {
  list: () => request<TagItem[]>({ url: '/tags', method: 'GET' }),
  create: (data: { name: string }) => request<TagItem>({ url: '/admin/tags', method: 'POST', data }),
  update: (id: number, data: { name: string }) =>
    request<TagItem>({ url: `/admin/tags/${id}`, method: 'PUT', data }),
  remove: (id: number) => request<boolean>({ url: `/admin/tags/${id}`, method: 'DELETE' }),
}

export const commentApi = {
  captcha: () => request<CaptchaData>({ url: '/captcha', method: 'GET' }),
  list: (articleId: number, params: { page?: number; size?: number } = {}) =>
    request<PageData<CommentItem>>({ url: `/articles/${articleId}/comments`, method: 'GET', params }),
  create: (articleId: number, data: CommentPayload) =>
    request<CommentItem>({ url: `/articles/${articleId}/comments`, method: 'POST', data }),
  edit: (id: number, data: { content: string; qq?: string; web_url?: string; manage_token?: string }) =>
    request<CommentItem>({ url: `/comments/${id}`, method: 'PUT', data }),
  withdraw: (id: number, token?: string) =>
    request<boolean>({ url: `/comments/${id}`, method: 'DELETE', headers: token ? { 'x-comment-token': token } : undefined }),
  adminList: (params: { page?: number; size?: number; keyword?: string; status?: number } = {}) =>
    request<PageData<AdminComment>>({ url: '/admin/comments', method: 'GET', params }),
  remove: (id: number) => request<boolean>({ url: `/admin/comments/${id}`, method: 'DELETE' }),
  approve: (id: number) => request<boolean>({ url: `/admin/comments/${id}/approve`, method: 'POST' }),
  reject: (id: number) => request<boolean>({ url: `/admin/comments/${id}/reject`, method: 'POST' }),
}

export const authorApi = {
  get: (id: number) => request<AuthorProfile>({ url: `/authors/${id}`, method: 'GET' }),
}

export const dashboardApi = {
  get: () => request<DashboardData>({ url: '/admin/dashboard', method: 'GET' }),
}

export const userApi = {
  list: (params: { page?: number; size?: number; keyword?: string } = {}) =>
    request<PageData<AdminUser>>({ url: '/admin/users', method: 'GET', params }),
  update: (id: number, data: UpdateUserPayload) =>
    request<AdminUser>({ url: `/admin/users/${id}`, method: 'PUT', data }),
  remove: (id: number) => request<boolean>({ url: `/admin/users/${id}`, method: 'DELETE' }),
}

export const rbacApi = {
  permissions: () => request<PermissionItem[]>({ url: '/admin/permissions', method: 'GET' }),
  roles: () => request<RoleItem[]>({ url: '/admin/roles', method: 'GET' }),
  createRole: (data: RolePayload) => request<RoleItem>({ url: '/admin/roles', method: 'POST', data }),
  updateRole: (id: number, data: RolePayload) => request<RoleItem>({ url: `/admin/roles/${id}`, method: 'PUT', data }),
  removeRole: (id: number) => request<boolean>({ url: `/admin/roles/${id}`, method: 'DELETE' }),
}

export const timelineApi = {
  list: () => request<TimelineItem[]>({ url: '/timeline', method: 'GET' }),
  create: (data: TimelinePayload) => request<TimelineItem>({ url: '/admin/timeline', method: 'POST', data }),
  update: (id: number, data: TimelinePayload) =>
    request<TimelineItem>({ url: `/admin/timeline/${id}`, method: 'PUT', data }),
  remove: (id: number) => request<boolean>({ url: `/admin/timeline/${id}`, method: 'DELETE' }),
}

export const settingsApi = {
  get: () => request<SiteSettings>({ url: '/settings', method: 'GET' }),
  update: (data: SiteSettings) => request<SiteSettings>({ url: '/admin/settings', method: 'PUT', data }),
}

export const fileApi = {
  upload: (file: File) => {
    const data = new FormData()
    data.append('file', file)
    return request<UploadResult>({ url: '/files', method: 'POST', data, timeout: 60000 })
  },
}

export const mediaApi = {
  list: (params: { page?: number; size?: number; keyword?: string } = {}) =>
    request<PageData<MediaItem>>({ url: '/admin/media', method: 'GET', params }),
  remove: (id: number) => request<boolean>({ url: `/admin/media/${id}`, method: 'DELETE' }),
  orphans: () => request<OrphanList>({ url: '/admin/media/orphans', method: 'GET' }),
  cleanup: () => request<CleanupResult>({ url: '/admin/media/cleanup', method: 'POST' }),
}

export const notificationApi = {
  list: (params: { page?: number; size?: number; unread_only?: boolean } = {}) =>
    request<NotificationPage>({ url: '/notifications', method: 'GET', params }),
  read: (id: number) => request<boolean>({ url: `/notifications/${id}/read`, method: 'POST' }),
  readAll: () => request<boolean>({ url: '/notifications/read-all', method: 'POST' }),
}

export const auditApi = {
  logs: (params: { page?: number; size?: number; keyword?: string } = {}) =>
    request<PageData<AuditLogItem>>({ url: '/admin/audit-logs', method: 'GET', params }),
  emails: (params: { page?: number; size?: number } = {}) =>
    request<PageData<EmailOutboxItem>>({ url: '/admin/emails', method: 'GET', params }),
  retryEmail: (id: number) =>
    request<EmailOutboxItem>({ url: `/admin/emails/${id}/retry`, method: 'POST' }),
}

export const subscriptionApi = {
  subscribe: (data: { email: string; name?: string }) =>
    request<SubscribeResult>({ url: '/subscriptions', method: 'POST', data }),
  confirm: (token: string) =>
    request<boolean>({ url: '/subscriptions/confirm', method: 'POST', data: { token } }),
  unsubscribe: (token: string) =>
    request<boolean>({ url: '/subscriptions/unsubscribe', method: 'POST', data: { token } }),
  requestUnsubscribe: (email: string) =>
    request<boolean>({ url: '/subscriptions/unsubscribe-request', method: 'POST', data: { email } }),
  adminList: (params: { page?: number; size?: number } = {}) =>
    request<PageData<SubscriberItem>>({ url: '/admin/subscribers', method: 'GET', params }),
}

export const backupApi = {
  export: () => request<Record<string, unknown>>({ url: '/admin/backup/export', method: 'GET' }),
  import: (data: Record<string, unknown>) =>
    request<ImportResult>({ url: '/admin/backup/import', method: 'POST', data }),
}

export const seoPushApi = {
  config: () => request<SeoPushConfigView>({ url: '/admin/seo/push-config', method: 'GET' }),
  update: (data: SeoPushUpdatePayload) =>
    request<SeoPushConfigView>({ url: '/admin/seo/push-config', method: 'PUT', data }),
  logs: (params: { page?: number; size?: number; article_id?: number; channel?: string; status?: string } = {}) =>
    request<PageData<SeoPushLogItem>>({ url: '/admin/seo/push-logs', method: 'GET', params }),
  push: (articleId: number) =>
    request<SeoManualPushResult>({ url: `/admin/seo/push/${articleId}`, method: 'POST' }),
  indexStatus: (params: { page?: number; size?: number; keyword?: string } = {}) =>
    request<PageData<ArticleIndexStatus>>({ url: '/admin/seo/article-index', method: 'GET', params }),
  checkIndex: (articleId: number) =>
    request<ArticleIndexStatus>({ url: `/admin/seo/index-check/${articleId}`, method: 'POST', timeout: 70000 }),
  checkIndexBatch: (data: { limit?: number; stale_hours?: number } = {}) =>
    request<{ checked: number; limit: number }>({ url: '/admin/seo/index-check-batch', method: 'POST', data, timeout: 180000 }),
}

export const syncApi = {
  targets: () => request<SyncTargetView[]>({ url: '/admin/sync/targets', method: 'GET' }),
  createTarget: (data: SyncTargetPayload) =>
    request<SyncTargetView>({ url: '/admin/sync/targets', method: 'POST', data }),
  updateTarget: (id: number, data: SyncTargetPayload) =>
    request<SyncTargetView>({ url: `/admin/sync/targets/${id}`, method: 'PUT', data }),
  deleteTarget: (id: number) => request<boolean>({ url: `/admin/sync/targets/${id}`, method: 'DELETE' }),
  testTarget: (id: number) =>
    request<{ detail: string; http_status: number | null }>({ url: `/admin/sync/targets/${id}/test`, method: 'POST', timeout: 40000 }),
  logs: (params: { page?: number; size?: number; status?: string; target_id?: number; article_id?: number } = {}) =>
    request<PageData<SyncLogItem>>({ url: '/admin/sync/logs', method: 'GET', params }),
  retryLog: (id: number) => request<SyncLogItem>({ url: `/admin/sync/logs/${id}/retry`, method: 'POST' }),
  syncArticle: (articleId: number) =>
    request<{ queued: number }>({ url: `/admin/sync/articles/${articleId}`, method: 'POST' }),
}
