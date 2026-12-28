# Hhzx Blog 完整功能说明

> 本文件由旧版 README 归档，保留详细功能、变更与部署说明；部分内容可能已滞后，请以根目录 [README](../README.md) 和当前代码为准。

由 **Rust / Axum 0.8 + SeaORM 2.0 + Vue 3 + Naive UI** 编写的个人博客系统。0.3 在 0.2 的完整前后台、RBAC、站点设置与安全加固基础上，补齐了从“能写博客”到“可以长期运营”的整套能力：首次安装、内容工作流、评论互动、邮件订阅、SEO 与预渲染、媒体库、全文搜索、数据分析、审计与备份。

## 0.3.x 安全加固与行为变更

- **SSR / Markdown**：服务端 Markdown 渲染增加 URL 协议白名单，仅允许 `http(s)`、`mailto`（仅链接）、站内相对/锚点地址；`javascript:`、`data:`、`vbscript:`、协议相对地址等不再进入公共 HTML。
- **首次安装**：安装流程在 API 内串行化并在数据库事务内复查“零用户”，避免并发请求各自创建管理员。公网新实例建议设置一次性 `SETUP_TOKEN`；未设置时仍保留本地零配置安装体验。
- **RBAC**：`user:manage` 不能修改权限高于/不同于自身的账号，密码重置与角色授予受独立权限约束；`role:manage` 不能修改自己持有的自定义角色，也不能授予自身不具备的权限。新增 `media:manage` 权限用于全站媒体管理与孤立清理，普通 `file:upload` 只能列出/删除本人媒体。可执行脚本的 `footer_html` 仅通配符 `*` 超级管理员可修改（含备份导入路径），普通 `settings:manage` 委托账号不能借此接管更高权限会话。
- **账号与邮箱**：修改联系邮箱需要验证当前密码；仅已验证且与账号当前邮箱一致的地址可发起密码重置，换绑邮箱会作废旧重置令牌。JWT 绑定当前密码哈希指纹，修改/重置密码后旧 JWT 立即失效。密码重置/验证邮件正文不再写入 API 日志，发件箱接口仅通配符管理员可访问且摘要脱敏。
- **收信与内容分发**：入站 MIME/HTML 解析改为线性扫描并修复畸形 `From`、多字节实体边界 panic，解析移入阻塞线程池；微信同步的远程封面下载拒绝本机/私网/保留地址、禁止重定向并把 DNS 结果固定到校验过的地址，流式读取最多 10 MiB。
- **评论与通知**：待审核评论不再提前入通知队列，审核通过后才通知；编辑已公开评论在开启审核时回到待审核；通知 worker 执行前复查文章/评论公开状态。订阅群发与评论邮件只写发件箱，由独立邮件 worker 兑换，慢 SMTP 不再阻塞通知/同步任务。
- **反向代理与前端**：内置 Nginx 用 `$remote_addr` 覆盖 `X-Forwarded-For`，API 取最右侧代理追加值；Nginx 增加防点击劫持等安全头、代理 `/metrics` 并把请求体上限对齐到 20 MiB。前端修复文章编辑路由复用、自动保存伪恢复/历史恢复到未保存内容丢失、重复提交、过期响应覆盖、远程邮件图片自动加载等状态问题。

## 纯 Rust 邮局系统（Postfix / Haraka 已移除）

- **真实收信**：`api/src/services/inbound_mail.rs` 的 Rust ESMTP 服务直接监听 TCP 25（Compose 为 `25 → api:2525`），不再经过 Postfix 或 Haraka。`RCPT TO` 实时查询 `mailboxes` 表，只接收状态为 `active` 的真实用户邮箱，拒绝未知地址与开放中继；支持多收件人独立副本、点转义、体积/人数/超时限制、HELO/EHLO 与标准 `220/250/354/550/552` 响应。
- **真实发信（Lettre）**：`api/src/services/outbound_mail.rs` 使用 Lettre 构造并发送 MIME 邮件，支持认证 SMTP 中继、hickory-resolver 查询收件域 MX 后直投 25 端口、以及仅记录模式；发往本域有效用户的邮件直接写入对方 `mail_messages`，不经过外部网络。
- **完整写信体验**：每个绑定 `mailboxes` 的账号都有 `我的收件箱` 与 `已发送`。写信窗口参照桌面邮件客户端提供大字编辑区、段落/字体/字号/加粗斜体下划线删除线/颜色/高亮/列表/缩进/对齐/引用/代码块/链接/Emoji/撤销重做/清除格式等富文本工具，支持多选附件与拖拽上传、CC/BCC、发送回执。`POST /api/inbox/send` 以当前登录用户绑定的邮箱作为唯一 `From`，服务端 ammonia 白名单清洗富文本；Lettre 以 `multipart/alternative` + `multipart/mixed` 生成纯文本回退、HTML 正文与附件。附件采用 SHA-256 内容寻址存储，收件箱/已发送/管理员视角可鉴权下载，删除元数据时按引用清理。
- **发件记录与失败重试**：`GET /api/inbox/sent`、`GET/DELETE /api/inbox/sent/{id}`、`POST /api/inbox/sent/{id}/retry` 管理发件记录。发件状态包含 `pending/outbox/sent/failed/bounced`，后台 worker 自动重试临时失败。
- **真实收发信诊断**：`POST /api/inbox/diagnostics` 与后台「检测收发信」按钮执行非模拟探测：本机 Rust ESMTP 的 220/EHLO/QUIT 协议握手、Lettre 中继或本域 MX 连通性、公网 MX:25 抽样，以及通过当前网络通道真实发送一封带唯一编号的测试邮件回自己的收件箱并校验入库。报告区分 `pass/warn/fail/skip`，不会把云服务器封锁的 Gmail/QQ 外发误报为可用；测试邮件会留在收件箱供检查或删除。
- **入站附件**：MIME 入站解析同时解码并保存附件，可在网页详情与管理员视角中下载。文件固定存放在 `UPLOAD_DIR/mail-attachments/<sha256前两位>/<sha256>`，元数据在 `mail_attachments` 表（迁移 V043）。
- **系统通知同源发信**：注册验证、找回密码、订阅通知等系统邮件也由 Lettre 发出，与用户发信共用后台配置的外发通道；未启用外发通道时仅进入 Outbox。
- **全部运行参数后台可改、立即生效**：`GET/PUT /api/admin/mailboxes/delivery-config` 与后台「收信网关 / 发信通道与诊断配置」持久化到数据库 `k_v`，不需要改 `.env` 或重启进程。可修改项包括：
  - 外发模式 `direct`（Lettre MX 直投）/ `relay`（认证 SMTP 中继）/ `outbox`（仅记录）；直投端口与可选受控 MX 路由；中继主机、端口、用户名、只写密码、STARTTLS 开关；发信主机名与系统默认发件人。中继密码不会在 GET/日志中回显，留空保持、可显式清除。
  - 服务器公网 IP（IPv4/IPv6，只用于生成 DNS 指导，不参与路由）与外网 MX:25 抽样探测域名（留空则关闭抽样；默认 `qq.com`）。
  - 出站附件个数上限（默认 10）与合计 MB（默认 8，写信窗口读取同一 DB 限制）；入站保存附件个数上限（默认 20）、单附件 MB（默认 10）、合计 MB（默认 16）。超过入站保存上限的邮件正文仍可读，仅不保存超限附件。
- **环境变量只作首次默认值**：`MAIL_HOSTNAME`、`MAIL_DEFAULT_FROM`、`MAIL_PUBLIC_IP`、`MAIL_DIRECT_DELIVERY`、`MAIL_DIRECT_SMTP_PORT`、`MAIL_DIRECT_MX_OVERRIDE`、`SMTP_HOST/PORT/USERNAME/PASSWORD/STARTTLS` 等仍可作为未保存后台配置前的 bootstrap 默认值；管理员保存后数据库优先。`INBOUND_SMTP_BIND/PORT` 属于进程监听层，仍由部署环境决定。
- **上线检查清单**：后台根据当前邮箱域名、收信主机名与管理员可改的公网 IP 生成可直接粘贴的「记录类型 / 主机记录 / 记录值」：MX（@ → mail.hhzx.top，优先级 10）、A（mail → 191.124.153.54）、SPF TXT（@ → `v=spf1 ip4:191.124.153.54 ~all`）、DMARC TXT（_dmarc → `v=DMARC1; p=none; rua=mailto:admin@hhzx.top`）以及由 IP 服务商设置的 PTR（191.124.153.54 → mail.hhzx.top）。当前版本未实现 DKIM 签名，不提供伪造的 DKIM 公钥记录；改用中继时 SPF 需按中继商要求调整。公网外发仍需出站 TCP 25 可达或认证中继账号。
- **客户端端口（env 开关，默认关闭）**：除 25 入站 ESMTP 外，同一进程还可启动：
  - **SMTP Submission**：`SUBMISSION_ENABLED=true`、`SUBMISSION_PORT=587`（STARTTLS 后 `AUTH PLAIN/LOGIN`）与 `SUBMISSION_SMTPS_PORT=465`（隐式 TLS）。登录名是托管邮箱地址（或 @ 前本地部分），密码是该邮箱所属账号的登录密码；信封发件人被锁定为已认证邮箱，拒绝伪造和开放中继，未知本地收件人返回 550。投递复用现有外发通道（`queue_and_send_user_mail`）：本地收件人直投站内收件箱，外域走后台配置的认证中继或直投；中继尚未配置时进入发件队列等待。
  - **IMAP4rev1**：`IMAP_ENABLED=true`、`IMAP_PORT=993`（IMAPS）与 `IMAP_STARTTLS_PORT=143`（STARTTLS，加密前仅允许 CAPABILITY/NOOP/LOGOUT/ID/STARTTLS）。提供 `INBOX`（`mail_messages`）与 `Sent`（`mail_sent_messages`，只读）两个邮箱；支持 `LOGIN` / `AUTHENTICATE PLAIN`、`LIST/LSUB`、`STATUS`、`SELECT/EXAMINE`、`FETCH/UID FETCH`（UID/FLAGS/RFC822.SIZE/INTERNALDATE/ENVELOPE/BODYSTRUCTURE/BODY[]/BODY[HEADER.FIELDS (...)]/部分读取）、`SEARCH/UID SEARCH`、`STORE/UID STORE`（`\Seen` 写回数据库，`\Deleted` 需 `EXPUNGE` 落库）、`APPEND Sent`。`FETCH` 返回的 MIME 由库内正文/HTML/附件按确定结构重建（不是原始入站字节）；不支持 `IDLE`、`CONDSTORE`、`COPY/MOVE`、自建文件夹。发件与收件箱在网页端与客户端之间共享同一份数据。
  - **TLS**：`MAIL_TLS_CERT_PATH` / `MAIL_TLS_KEY_PATH` 指向覆盖 `mail.hhzx.top` 的完整证书链与私钥 PEM（600 权限）；未配置时 Submission/IMAP 不启动并在日志报错。入站 25 的 `STARTTLS` 使用后台“收信网关”保存的证书（`tls_mode`：`opportunistic`/`mandatory`/`disabled`），后台未保存时回退到上述文件；没有证书时不宣告 STARTTLS，行为与旧版一致。
  - 仍需在云安全组放行入站 465/587/993（可选 143）；出站 25 被封的服务器把后台外发模式设为“认证 SMTP 中继”（465/587 已实测可达），即可无需解封 25 完成发信。
- **原版邮件阅读（iframe 沙箱）**：MIME 解析不再丢弃 `Content-Disposition: inline` / `Content-ID` 的内嵌部件（例如 QQ 邮件的 `cid:` 图片），以 `content_id` + `is_inline` 存入 `mail_attachments`（迁移 V044）。网页阅读对话框通过鉴权附件接口取回内嵌图片并替换为 `blob:` URL，邮件 HTML（含 `<style>` 与原内联样式）在无 `allow-scripts` 的沙箱 iframe 中按原样式渲染；**远程图片/样式/字体默认加载**（与桌面邮件客户端一致），可通过「不加载外部图片」一键切换为严格拦截模式；脚本、表单与 iframe 始终移除。附件列表会标出「内嵌」图片并可下载，普通附件下载保持不变。旧版本已入库、当时被丢弃的内嵌图片无法回溯，需要发件方重发。
- **当前协议范围**：纯 Rust 入站 25 为 ESMTP + 可选 STARTTLS；客户端接入为 SMTP Submission（465/587）与 IMAP4rev1（993/143）；不含 POP3、CalDAV/CardDAV、病毒查杀与智能反垃圾。网页端收信、站内用户互发、富文本、附件下载与 Lettre 外发均为真实邮件格式。

## 站点个性化、友链与访问统计

- **自定义站点图标 / Logo**：后台「站点设置 → 站点信息 → 站点图标 / Logo」可填写 `/uploads/…` 或 `https://…` 图片地址（也可直接上传）；显示在顶部导航、移动端抽屉、后台侧栏，并同步为浏览器标签页 favicon。留空时回退为站点名称首字母徽标。设置键为 `site_logo`。
- **友情链接**：前台 `/links` 页展示启用的友链（公开导航「友链」）；后台「友链管理」（`/admin/links`，需 `settings:manage`）可增删改、排序、隐藏与填写图标/描述。公开接口 `GET /api/links`，管理接口 `GET/POST /api/admin/links`、`PUT/DELETE /api/admin/links/{id}`；数据表 `friend_links`（迁移 V046）。
- **阅读量与点赞的浏览器指纹去重**：前端 `ui/src/utils/fingerprint.ts` 基于 UA、语言、平台、屏幕、时区、硬件并发与 Canvas 签名生成 SHA-256 指纹，随每个 API 请求通过 `X-Browser-Fingerprint` 发送；后端校验后二次哈希，不存原始值。阅读量写入 `article_views` 账本（迁移 V045），同一指纹对同一文章 **12 小时内只计一次**，刷新、前进后退、重复请求均不涨；点赞/取消赞同样优先使用指纹键（登录用户与匿名用户共用同一浏览器身份），并发重复请求不会重复计数。没有指纹头时回退到登录账号或 IP+UA。
- **启动体验与稳定性**：服务端 SSR 壳对爬虫保留，但对启用 JavaScript 的浏览器显示与 SPA 同色的品牌启动页（隐藏 SSR 壳），SPA 挂载后无闪烁切换；若 8 秒内未挂载则回退显示 SSR 壳。路由守卫并行获取站点设置与安装状态并缓存安装状态；API 默认超时 30 秒，对 GET/HEAD 的瞬时网络错误或 5xx 自动重试一次。

## AI 写作 API（DeepSeek Harness 等 Agent 提交文章）

- 独立的 API Key 鉴权（`Authorization: Bearer <令牌>` 或 `X-API-Key`），不依赖网页登录 JWT：`GET /api/ai/meta`、`POST /api/ai/articles`（新建草稿/直接发布/`upsert` 按 slug 幂等更新）、`GET|PUT|DELETE /api/ai/articles/{id}`。
- 分类按名称不存在时自动创建、标签自动关联；默认 `status=draft`（仅可通过 `preview_url` 预览，公开页 404），传 `publish:true` 或 `status:"published"` 才发布并触发通知/SEO/内容同步；请求复用后台文章校验、slug 去重、历史版本、缓存失效逻辑。AI 文章归属 `AI_WRITE_AUTHOR` 指定用户（默认首个用户）。维护模式下 `/api/ai/*` 仍可用。
- **API 管理**：后台新增「API 管理」页（`/admin/api`，`settings:manage`，迁移 `V048ApiTokens` 新建 `api_tokens` 表）：可创建多个专用令牌（`hhzx_…`，完整令牌只在创建时显示一次，数据库仅保存 SHA-256 哈希与前缀）、分别启用/停用/删除、查看最近使用时间；页面同时展示 AI 写作接口、公开只读接口及内容同步 / 邮件管理 / 收信网关对接入口。对应接口：`GET|POST /api/admin/api-tokens`、`PUT|DELETE /api/admin/api-tokens/{id}`。
- 启用方式：推荐在后台「API 管理」新建令牌；也可在 `api.env` 设置至少 16 位的 `AI_WRITE_API_KEY`（可选 `AI_WRITE_AUTHOR`）后重启作为兼容/应急 Key，两者同时有效。缺少 Key、错误、停用 → 401；两者都未配置 → 503。完整字段、curl 示例、DeepSeek Harness 提示词模板见 [`docs/AI_WRITING_API.md`](AI_WRITING_API.md)；附带的 `ops/ai-publish.mjs` 可直接读取 Markdown 文件提交/更新文章。
- 后台菜单整理：原独立侧栏项「收信网关」并入「邮件管理」（`/admin/mailboxes`，页头按钮进入 `/admin/mail-gateway`）；「公众号素材」并入「内容同步」（`/admin/sync`，页头按钮进入 `/admin/wechat-media`），两个子页面直达路由仍保留。

## 界面预览

以下截图均由 0.3 当前版本实际运行生成：使用显式演示数据并补充了文章、封面、评论、订阅与趋势统计。截图演示的是管理员在后台自定义为「海蓝」后的效果；**系统出厂默认主题色为「琥珀黄」`#d6a01c`**，首次安装、演示数据和空设置都会使用黄色主题。

### 前台页面

![首页](./screenshots/home.png)

| 文章阅读页 | 评论区（验证码 / 回复 / 管理令牌） |
| --- | --- |
| ![文章阅读页](./screenshots/article.png) | ![评论区](./screenshots/article-comments.png) |

| 文章归档 | 作者主页 |
| --- | --- |
| ![文章归档](./screenshots/archive.png) | ![作者主页](./screenshots/author.png) |

| 移动端首页 |
| --- |
| ![移动端首页](./screenshots/mobile-home.png) |

### 后台界面

| 后台仪表盘（统计 + 14 天趋势） | 文章管理（状态 / 定时 / 回收站） |
| --- | --- |
| ![后台仪表盘](./screenshots/admin-dashboard.png) | ![文章管理](./screenshots/admin-articles.png) |

| 文章编辑器（Markdown / 封面 / SEO / 发布设置） | 评论管理（审核状态 / 通过 / 驳回） |
| --- | --- |
| ![文章编辑器](./screenshots/admin-editor.png) | ![评论管理](./screenshots/admin-comments.png) |

| 媒体库（压缩与缩略图） | 站点设置（主题颜色 / 首页预览） |
| --- | --- |
| ![媒体库](./screenshots/admin-media.png) | ![站点设置](./screenshots/admin-settings.png) |

| 角色与权限 | 用户管理 |
| --- | --- |
| ![角色与权限](./screenshots/admin-roles.png) | ![用户管理](./screenshots/admin-users.png) |

| 分类管理 | 标签管理 |
| --- | --- |
| ![分类管理](./screenshots/admin-categories.png) | ![标签管理](./screenshots/admin-tags.png) |

| 时间线管理 | 回收站 |
| --- | --- |
| ![时间线管理](./screenshots/admin-timeline.png) | ![回收站](./screenshots/admin-articles-trash.png) |

| 系统维护 · 操作审计 | 系统维护 · 邮件发件箱 |
| --- | --- |
| ![操作审计](./screenshots/admin-audit.png) | ![邮件发件箱](./screenshots/admin-email-outbox.png) |

| 个人资料（邮箱验证状态） |
| --- |
| ![个人资料](./screenshots/admin-profile.png) |

---

## 1. 0.3 新增与修复清单

### 1.1 安全、账号与限流

- **可信代理 IP 限流**：`TRUST_PROXY=true` 时，`ClientIp` 取 `X-Forwarded-For` 最右侧（可信代理追加）的合法 IP，其次 `X-Real-IP`，最后回退到 TCP 对端地址；默认 `false`。内置 Nginx 使用 `proxy_set_header X-Forwarded-For $remote_addr` 覆盖客户端提供值，避免伪造请求头绕过限流。限流同时覆盖登录、注册、评论、订阅、找回密码等入口。
- **字段长度修复**：文章 `cover`、用户 `avatar`、设置 `k_v.value` 改为 `TEXT`；评论、标签、长 Markdown、页脚 HTML、SEO 描述等均有字符数上限校验与友好错误提示。
- **自定义角色登录跳转**：登录后按权限选择落地页（`dashboard:view → /admin`、`article:write → /admin/articles`、`file:upload → /admin/media`……最后回退 `/admin/profile`）；无权限页面进入友好的 403 页，不再把纯作者踢进无权限仪表盘。
- **首次安装向导 `/setup`**：数据库没有任何用户时，除 `/setup` 外全部重定向到安装页；安装接口只允许执行一次，创建首任管理员、系统角色/权限与默认设置，并直接返回登录态。`bootstrap` **不再自动写入演示账号**。
- **演示数据显式初始化**：需要旧版演示账号与示例文章时手动执行 `cargo run --bin seed_demo`；已有用户时脚本拒绝执行，避免在生产库偷偷写入默认账号。
- 密码重置与邮箱验证令牌只存 SHA-256 哈希、单次使用、带过期时间；发信记录进入 Outbox，支持真实 SMTP。新增自动审计中间件：所有已登录的后台/文件/资料写操作成功后会记录操作者、方法路径、资源、IP 与状态码。

### 1.2 内容创作与发布

- **文章标识**：`slug` 唯一索引，自动生成并自动去重（重复时追加 `-2` 等后缀）；详情、评论、RSS、sitemap、分享页均支持 slug。
- **SEO 字段**：SEO 标题、描述、关键词、OG 分享图、Canonical 地址；前台动态更新 `title`、description、keywords、canonical、Open Graph、Twitter Card 与 BlogPosting JSON-LD。
- **自动保存**：编辑器每 0.7 秒将草稿写入浏览器 `localStorage`；刷新或误关后检测到本地版本更新会提示并恢复，也可一键丢弃本地草稿载入服务器版本。
- **版本历史**：每次更新文章前自动保存当前版本（标题、正文、分类、标签、封面、状态、编辑者、时间），每篇最多保留最近 30 个；后台可查看、恢复历史版本，恢复前会把当前内容再存一版，不丢内容。
- **回收站**：删除改为软删除（`deleted_at`），公开端与后台正常列表隐藏，回收站可分页检索、恢复（恢复为草稿）或彻底删除（评论/点赞/历史级联清理）。
- **草稿预览**：每篇文章有随机 `preview_token`，编辑页可复制/打开 `/preview/:token`；预览页可看到草稿 Markdown、标题、SEO 信息，不显示评论区。重新保存不会更换令牌。
- **定时发布**：状态 `2 = 定时发布` + `scheduled_time`；后台任务每 30 秒检查到期文章并自动发布，发布时写入发布时间、触发订阅通知并记录每日统计。
- 状态统一：`0 草稿 / 1 已发布 / 2 定时发布`，兼容旧接口字段。

### 1.3 搜索、归档与作者

- **全文关键字搜索**：公开列表 `keyword`/`q` 在标题、正文 Markdown、摘要、SEO 字段、标签、分类、作者名中匹配，并按标题命中、发布/更新时间相关度排序；仍然只返回 `status=1` 且未删除的文章。
- **排序与筛选**：`sort=latest|oldest|hot|liked`，支持 `year/month/author_id/category_id/tag_id` 组合过滤。
- **归档页 `/archive`**：按年 → 月分组的时间归档，只含公开文章。
- **相关文章**：`GET /api/articles/{idOrSlug}/related`，按相同标签重合度与分类加权推荐；详情内还有上一篇/下一篇。
- **作者主页 `/author/:id`**：公开昵称、头像、加入时间、公开文章数、累计浏览/喜欢（绝不暴露邮箱），下方为该作者公开文章分页。
- 首页支持最新/最多浏览/最多喜欢排序，卡片与导航全部改为 slug 链接。

### 1.4 评论互动

- **算术验证码**：`GET /api/captcha` 返回一次性算术题，10 分钟有效；`COMMENT_CAPTCHA=true`（默认开启）时发评论必须带 `captcha_id/captcha_answer`，错误或重复使用会失败；前端可点击刷新。
- **审核机制**：评论状态 `0 待审核 / 1 已通过 / 2 已驳回`；站点设置 `comment_require_approval` 开启后新评论进入待审核，前台只显示已通过评论；后台按状态筛选，可一键通过/驳回/删除。
- **编辑与撤回**：访客创建评论时获得一次性显示的 `manage_token`，浏览器按文章记录在本地；支持凭令牌编辑/撤回，已登录本人或管理员也可操作。回复仍保持两层（回复的回复自动归并到根评论）。
- **分页**：前台评论分页返回 `{ items, total, page, size }`，每页 10 条，不再一次下发全部评论。
- **通知**：被回复者、文章作者收到站内通知；注册用户还会收到邮件通知（未验证邮箱不强制拦截站内通知）。后台顶栏铃铛每 30 秒刷新未读数，支持单条已读与全部已读。
- 点赞改为 `article_likes` 表按登录用户或访客指纹（IP + User-Agent 哈希）去重，`POST` 点赞、`DELETE` 取消，重复点击不刷数；匿名/登录用户均返回最新 `likes` 与 `liked`。

### 1.5 媒体、性能与数据库

- **媒体库**：上传后用 `image` crate **真实解码**（不再只信任文件头），限制 12000×12000 像素与 256 MB 解码内存；JPEG 质量 85、PNG/WebP 最大边 2560 等比重编码压缩，GIF 保留动画原样；同时生成 480px PNG 缩略图，返回 `{ id, url, thumbnail_url, name, size, original_size, width, height }`。
- 媒体表记录原文件名、尺寸、体积、上传者；后台媒体库支持分页/搜索/复制地址/删除；删除前检查文章封面、OG 图、正文 Markdown、头像与站点设置引用；「清理孤立图片」只删除确实未被引用的文件与记录。
- **N+1 优化**：文章列表标签批量加载、后台/分类/标签统计改为聚合查询、趋势统计只投影统计列并限制最近日期范围、相关文章与归档避免逐条查询。
- **每日趋势**：`daily_stats` 记录浏览/点赞/新文章/评论/新用户/新订阅，后台仪表盘展示最近 14 天浏览、评论、发文趋势柱状图，并统计待审核评论、定时文章、回收站与订阅数。
- **版本化迁移**：新增 `Migrator`（SeaORM Migration + SchemaManager），对 MySQL/SQLite 都幂等检查并补齐新列、新表、索引；启动时自动执行并回填旧文章 slug、预览令牌、旧逗号标签。另提供 `db/blog.sql`（全新结构，无演示账号）与 `db/upgrade_v4.sql`（0.2→0.3 手工升级参考）。

### 1.6 邮件、订阅、审计与备份

- **邮箱验证**：注册、修改邮箱后发送验证邮件；`/verify-email?token=...` 完成验证；个人资料显示验证状态并可重发。
- **找回密码**：`/forgot-password` 提交邮箱始终返回同样结果防枚举；有效邮箱收到 30 分钟重置链接，`/reset-password?token=...` 设置新密码，重置后旧令牌失效。
- **邮件订阅**：页脚输入邮箱 → 写入 `subscribers`（pending）→ 确认邮件（双重确认，24 小时）→ `/newsletter/confirm`；新文章发布自动通知所有已确认订阅者；邮件含退订入口，`/newsletter?email=...` 可申请退订链接，链接到 `/newsletter/unsubscribe`。
- **Outbox / SMTP**：未配置 `SMTP_HOST` 时邮件只写入 `email_outbox`，不再把正文/链接打印到 API 日志；后台「系统维护 → 邮件发件箱」仅通配符管理员可见，摘要中的 `token`/`unsubscribe` 参数脱敏（原始正文只用于 SMTP 重试，数据库文件访问权限仍需严控）。配置 SMTP 后由独立邮件 worker 异步发送，失败会记录错误而不影响主流程（注册/订阅仍成功）。
- **审计日志**：`GET /api/admin/audit-logs`（权限 `audit:view`）分页搜索操作者、动作、详情；新权限已加入基础角色种子。后台「系统维护」页的「邮件发件箱」标签仅通配符管理员可见。
- **备份导出/导入**：`GET /api/admin/backup/export` 导出 JSON（站点设置、分类、标签、文章含 slug/SEO/标签、评论）；`POST /api/admin/backup/import` 合并导入（校验版本、跳过同标题文章、复用/创建分类与标签，不覆盖用户、角色和密码），后台站点设置页提供导出/导入按钮。

### 1.7 主题颜色选择

- **仅管理员可设置**：主题颜色只能在后台「站点设置 → 主题颜色」修改，对应 `settings:manage` 权限；`PUT /api/admin/settings` 对匿名请求返回 401、对普通用户返回 403。前台、移动端抽屉和后台顶栏均不再提供访客/快捷换色入口，旧版本浏览器保存的访客主题色键会被自动清除，主题色对所有访客统一生效。
- **站点主题色**：默认使用黄色主题 **琥珀黄 `#d6a01c`**（首次安装、演示数据、已有数据库缺少/损坏主题色设置、前端兜底均为黄色），另提供松石、海蓝、樱粉、鸢尾、珊瑚、苔绿、石墨 7 个预设和自定义取色器，保存到设置 `theme_color`（后端严格校验 `#RRGGBB` 并规范为小写），立即同步到公开页面、后台、Naive UI 控件与 SSR 分享页。
- **自动派生配色**：根据管理员选择的颜色与浅色/深色模式自动计算 `--accent`、`--accent-strong`、`--accent-soft`、`--accent-bright`、阴影和文字对比色，按钮/头像/导航高亮等同步换色并保持可读性；访客仍可切换自己的浅色/深色显示偏好。

![主题颜色设置](./screenshots/admin-settings.png)

### 1.8 性能优化

- **有界类型化读缓存 + 精确失效**：新增 `ResponseCache`（`api/src/services/cache.rs`），以 `Arc<dyn Any>` 存类型化值，`RwLock` 只在读取/克隆引用时持有，序列化不在锁内进行；容量上限 2048 条，满时先清理过期项，TTL 到期自动失效。缓存公共设置（60 秒）、分类/标签统计（60 秒）、时间线（60 秒）、文章列表（15 秒）、相关文章（30 秒）、sitemap/RSS/robots（60 秒）；文章、分类、标签、时间线、设置、备份导入等写操作按前缀立即失效。业务写路径始终使用最新值，跨实例部署最多容忍对应 TTL 的短暂一致性窗口。
- **仪表盘聚合查询**：原来 11 次独立 `COUNT` 加一次“取回全部文章行再在内存累加浏览/点赞”的查询，合并为 1 条文章条件聚合 SQL（`SUM(CASE WHEN …)`）+ 1 条全局标量子查询；`CAST(... AS SIGNED)` 兼容 MySQL，SQLite 使用 `INTEGER`。聚合 SQL 只扫描索引/必要列，不再把所有文章行加载进内存。
- **相关文章算法优化**：先用 SQL 过滤出“共享标签或同分类”的候选文章（并排除当前文章），再做 `shared_tags * 10 + same_category * 3` 排序；从 O(全站已发布文章数) 的候选加载降为 O(相关候选数)，同时保持原有推荐语义；结果缓存 30 秒并在文章写操作时失效。
- **复合索引（迁移 `V031PerfIndexes`）**：`article(status, deleted_at, publish_time)`、`article(user_id, deleted_at, update_time)`、`comment(article_id, status, comment_id, create_time)`、`comment(status, id)`、`notifications(user_id, read_at, id)`、`email_tokens(token_hash, purpose, used_at)`、`subscribers(status)`。启动或 `cargo run --bin migrate` 自动幂等创建，手工参考见 `db/upgrade_v5.sql`。SQLite `EXPLAIN QUERY PLAN` 已验证文章流使用 `idx_article_feed`，仪表盘聚合使用覆盖索引扫描。
- **减少内存分配与前端请求**：文章卡片不再克隆整篇 Markdown 再计算摘要/阅读时长；前端 `fetchSettings`/`fetchMe` 使用 single-flight 合并同一 tick 的并发请求（路由守卫、Header、页面共享一个 Promise 与结果），文章封面图 `loading="lazy" decoding="async"`。
- **本地基准（Release 构建，SQLite，1004 篇文章，同机回环 HTTP，仅作趋势参考）**：文章列表首请求（冷）约 **51.79 ms**，命中缓存后平均 **2.16 ms** / P50 **1.80 ms**（150 次）；分类冷 9.13 ms → 热平均 **0.94 ms**；RSS 冷 29.51 ms → 热平均 **2.47 ms**；设置冷 2.50 ms → 热平均 **1.28 ms**；未缓存的管理员仪表盘聚合查询 40 次平均 **19.26 ms** / P95 **21.58 ms**。

### 1.9 SEO 完善与发布自动推送

- **发布即推送（异步、不阻塞发布响应）**：文章首次发布、草稿转为已发布、定时文章到期、历史版本恢复为已发布，以及已发布文章内容更新时，后台任务自动把文章 URL 提交到已配置的搜索引擎；草稿和回收站文章绝不推送。失败的推送不会回滚文章发布，可通过后台手动重推。
- **IndexNow（覆盖 Bing / Yandex / Seznam / Naver 等）**：首次初始化默认启用，密钥留空时基于 `JWT_SECRET + PUBLIC_URL` 派生稳定 32 位密钥；后台可直接编辑开关、密钥（支持随机生成）、提交地址与 `keyLocation`，保存后公网验证文件 `/indexnow-key.txt` 立即返回新密钥。Nginx 已增加 `/indexnow-key.txt` 反向代理。
- **百度普通收录 API 推送**：后台填写 API 推送 Token、站点地址与接口地址并保存即可启用，无需改环境变量；Token 仅存入数据库且接口不回显，可随时替换或清除停用。默认站点取 `PUBLIC_URL` 的 origin，按百度要求提交 `site`（不编码）、`token` 与纯文本 URL 列表。响应 JSON 中的 `success`、`remain` 或错误信息会记录到推送日志。
- **Google 的正确做法**：Google 不提供面向普通博客文章的 URL 提交 API（Indexing API 仅支持 JobPosting / BroadcastEvent）；项目通过完善 sitemap、RSS、canonical、结构化数据与内链让 Google 自动发现，并在后台明确标注而非伪造“Google 主动推送成功”。可在 Google Search Console 提交 sitemap。
- **运行时热配置（无需重启）**：新增 `seo_push_settings` 表（迁移 `V034SeoPushSettings`，手工参考 `db/upgrade_v7.sql`），后台「SEO 推送」页直接编辑保存自动推送开关、IndexNow 开关/密钥/端点、百度 Token/站点/端点与 2–30 秒超时。`PUT /api/admin/seo/push-config` 校验后写入数据库，下一条发布/手动重推任务立即读取新设置；环境变量只在首次初始化时作为默认值导入，后续以数据库配置为准。
- **文章是否被收录查询**：新增「文章收录状态」列表与逐篇「检测收录」功能（`article_index_checks` 表，迁移 `V035IndexChecks`，手工参考 `db/upgrade_v8.sql`），结果持久化并显示每篇已发布文章的 Google / Bing / 百度状态、HTTP 状态码、详情与检测时间：
  - **Google**：填写 Search Console URL Inspection API 只读服务账号（`webmasters.readonly`）与 GSC 资源（如 `sc-domain:example.com` 或 `https://example.com/`），后端用 RS256 服务账号 JWT 换取 OAuth 访问令牌（内存缓存）并调用 `urlInspection/index:inspect`，解析 `verdict/coverageState/indexingState/lastCrawlTime`；区分已收录、未收录、待确认与检测异常。
  - **Bing**：填写 Bing Webmaster API Key 与已验证站点地址，调用官方 `GetUrlInfo` 接口，根据 `DocumentSize`、`LastCrawledDate`、`DiscoveryDate` 等信号判断已收录 / 未收录，并展示抓取详情。
  - **百度**：百度搜索资源平台未提供公开的 URL 收录状态查询 API，因此不会伪造结果；检测时返回「需人工核实」，并展示最近一次百度推送是否成功及时间，提示到百度「索引量 / 抓取诊断」人工确认。
  - Bing Key、Google 服务账号 JSON、GSC 资源均可在「SEO 推送 → 通道配置」中热修改，密钥不回显、可单独清除；未配置查询凭证时不影响 IndexNow/百度推送。查询凭证仅 `settings:manage` 管理员可读写，检测接口对普通用户返回 403。
- **推送记录与后台管理**：新增 `seo_push_logs` 表（迁移 `V032SeoPushLogs`，手工参考 `db/upgrade_v6.sql`）记录文章、通道、URL、状态、HTTP 状态码、引擎响应与时间；后台「SEO 推送」页（`/admin/seo`，`settings:manage` 权限）展示通道状态、可视化配置表单、日志筛选与一键重推。接口：`GET/PUT /api/admin/seo/push-config`、`GET /api/admin/seo/push-logs`、`POST /api/admin/seo/push/{articleId}`。
- **结构化数据增强**：分享/预渲染页输出 `BlogPosting` + `BreadcrumbList` `@graph`，补全真实作者、作者主页、头像、发布者 Organization、`inLanguage`、`articleSection`、关键词、`mainEntityOfPage`，以及 `og:site_name`、`og:image:alt`、`twitter:image`、`article:section`、`article:tag`、`article:author` 与 RSS 备用链接；继续过滤 Markdown 原始 HTML。
- **sitemap / RSS / robots 完善**：sitemap 增加有公开文章的作者主页，跳过无公开文章的空白分类/标签；RSS 增加 `atom:link rel=self`、`lastBuildDate`、`generator`、`dc:creator` 与分类/标签；`robots.txt` 禁止抓取 `/api/`、`/preview/`、`/setup`、登录/找回密码/邮箱验证/403/订阅管理等私有路径，仍提供 Sitemap。
- **防软 404 与低质内容**：草稿预览、站内搜索结果页、403、文章不存在页在客户端设置 `noindex, nofollow`；预渲染文章不存在返回真正 404 且带 noindex；预渲染分享页的旧 slug 返回 301 到新地址。
- **slug 变更永久重定向**：新增 `article_slug_history` 表（迁移 `V033SlugHistory`）；文章改 slug 时记录旧地址：`/api/articles/{旧slug}` 返回 `301` 到新 API 地址，前端自动替换浏览器 URL；`/share/article/{旧slug}` 返回 `301` 到 `{PUBLIC_URL}/article/{新slug}`，避免旧收录链接失效。彻底删除文章时清理历史记录。
- **配置项**：`SEO_AUTO_SUBMIT`（默认 `true`）、`INDEXNOW_ENABLED`（默认 `true`）、`INDEXNOW_KEY`、`INDEXNOW_ENDPOINT`、`INDEXNOW_KEY_LOCATION`、`BAIDU_PUSH_TOKEN`、`BAIDU_PUSH_SITE`、`BAIDU_PUSH_ENDPOINT`、`SEO_PUSH_TIMEOUT_SECS`（2–30，默认 8）**仅作为首次初始化默认值**，之后在后台页面热更新即可。仍需在 `api/.env` 固定 `PUBLIC_URL`（正式 HTTPS 域名）、`JWT_SECRET` 与数据库连接；`PUBLIC_URL` 错误会导致推送 URL、sitemap 与验证文件地址错误。

![SEO 收录推送后台](./screenshots/admin-seo.png)

![文章收录状态](./screenshots/admin-seo-index.png)

### 1.10 本轮不足优化：列表预渲染、异步通知与发件箱重试

- **公开列表页服务端预渲染**：在文章分享页之外，新增根级服务端 HTML 页面 `/share/home`、`/share/category/{id}`、`/share/tag/{id}`、`/share/author/{id}`、`/share/archive`、`/share/timeline`。页面由后端直接读取数据库渲染，只包含已发布且未删除的文章，不泄露草稿或回收站；输出完整 `title`、`description`、canonical、Open Graph、Twitter Card、主题色，以及 `CollectionPage + ItemList + BreadcrumbList` JSON-LD。不存在的分类 / 标签 / 作者返回真实 HTTP 404 与 noindex；空列表返回 `noindex,follow`；作者页只展示公开昵称与公开文章，不暴露邮箱或登录名。
- **Nginx 全站公开页爬虫路由**：`/share/` 统一反向代理到 API；该阶段先只对爬虫输出预渲染 HTML，**1.11 起已升级为所有访客统一 SSR + 分页**，旧 `/share/...` 路由继续保留。
- **发布与评论通知异步化**：该阶段先使用进程内 Tokio 任务，**1.11 起已升级为持久化 `notification_jobs` 队列**。
- **邮件发件箱重试**：该阶段提供手动重试，**1.11 起继续保留手动重试，并增加自动退避重试、最大次数与永久退信抑制**。

### 1.11 深度优化：统一 SSR、持久队列、媒体响应式、可观测性与 CI

- **所有访客统一服务端渲染 + 真 404**：新增公开路由 `/`、`/article/{slug}`、`/category/{id}`、`/tag/{id}`、`/author/{id}`、`/archive`、`/timeline`。Nginx 将这些路由全部代理到 API，不再按 User-Agent 区分；所有列表完整分页（首页 10、分类/标签/作者 10、归档 50、时间线 20 条），输出 rel prev/next、canonical、分页导航和 `ItemList` 位置。未知文章、分类、标签、作者及越界页码返回真实 HTTP 404 + noindex。配置 `SPA_INDEX_FILE` 后，HTML 内同时输出 SSR 首屏（`#ssr-shell`）与前端资源；普通浏览器先看到服务端内容，Vue 挂载到 `#app` 后自动隐藏 SSR 节点并接管交互，实现统一首屏与真实状态码 + SPA 渐进增强。Docker API 镜像现在多阶段构建前端并把 `dist/index.html` 放到 `/app/spa-index.html`，Compose 构建上下文改为仓库根目录。
- **持久化通知队列与自动重试**：新增 `notification_jobs` 表（迁移 `V036DurableQueue`、手工参考 `db/upgrade_v9.sql`），记录类型、JSON 负载、去重键、状态、尝试次数、下次执行时间与最近错误。发布文章/评论时在事务提交后落库任务，15 秒后台 worker 处理；支持文章版本/评论 ID 去重、指数退避（1、2、4…最高 60 分钟，最多 8 次）以及 `processing` 超过 10 分钟的任务崩溃回收。`email_outbox` 新增尝试次数、下次重试时间、最近尝试时间与退信时间；SMTP 临时失败自动指数退避（5 分钟起、最高 24 小时，默认最多 5 次），日志显示 `bounced` 时把已确认订阅者置为 `bounced` 抑制后续群发，手动重试拒绝已发送/已退信记录。未配置 SMTP 时仍只进 Outbox，不会循环重试。
- **文章收录定时批量复检**：`INDEX_CHECK_INTERVAL_HOURS`（默认 24，0 关闭）与 `INDEX_CHECK_BATCH_SIZE`（默认 20）控制后台每小时扫描一次；仅选择从未检测或上次检测早于间隔的已发布文章，未配置 Google/Bing 凭证时直接跳过。新增 `POST /api/admin/seo/index-check-batch`（`settings:manage`，可传 `limit`、`stale_hours`）与后台「批量复检」按钮；单篇检测、凭据缓存与结果持久化沿用现有实现。百度仍无公开收录状态 API，保持人工核实。
- **Prometheus 指标**：新增公开根级 `/metrics`，输出 HTTP 请求总数、4xx/5xx、并发请求、累计耗时、进程运行时间、缓存命中/未命中/条目数、已发布文章数、待处理/失败通知任务、失败/退信邮件数。设置 `METRICS_TOKEN` 后必须携带 `Authorization: Bearer <token>`；否则开放给内网或反向代理，建议在网关限制 `/metrics` 访问。
- **媒体响应式与 CDN 前缀**：上传时除 480 缩略图外再生成最大边 960 的 `-medium` 变体并写入 `medium_url`（迁移 `V037MediaMedium`、手工参考 `db/upgrade_v10.sql`）；文章卡片和详情封面使用 `srcset`（960w/2560w），旧图片缺少 medium 时自动回退原图。`MEDIA_PUBLIC_URL` 可把新上传 URL 指到兼容 `/uploads/...` 路径的 CDN/对象存储网关，并同步用于删除与引用检测。该实现仍以上传服务器生成文件为前提，不是直传 S3 的 SigV4 客户端。
- **异地自动备份**：新增 `POST /api/admin/backup/offsite`（`settings:manage`）及后台每 5 分钟检查一次的定时任务。配置 `BACKUP_REMOTE_URL`（可含 `{filename}` 占位符）、`BACKUP_REMOTE_TOKEN`、`BACKUP_INTERVAL_HOURS` 后，把与后台导出一致的版本化 JSON 通过 HTTP PUT 上传到 WebDAV、对象存储网关或预签名地址，并在 `offsite_backup_last_at` 记录成功时间以避免重复；JSON 本身不加密，远端需自行启用加密与生命周期。
- **自动化验证与 CI**：Playwright 回归套件（`ui/e2e`）从早期 4 个用例扩展到 9 个：覆盖公开 SSR/分页/真 404、指标端点、后台发件箱重试与 SEO 批量复检按钮，以及后台「收信网关」动态保存邮件参数、注册自动分配邮箱、后台邮箱管理、真实 SMTP 收信 → 收件箱阅读/净化/删除、管理员查看任意邮箱收件等完整链路。CI 包含前端单测/类型/构建、SQLite 后端 fmt/clippy/test、MySQL 8.4 迁移与启动健康检查、E2E 作业（Chrome headless + 临时 SQLite 演示数据，默认监听 `127.0.0.1:2525` 供收信 E2E 投递）。MySQL CI 作业依赖 GitHub Actions 托管 MySQL 服务，本地未执行 MySQL 实机流程，Docker/Postfix 镜像也需在具备 Docker 的主机上构建验证。
- **数据库全文搜索索引（取代文章内容 LIKE）**：新增 `services/search.rs` 与迁移 `V038FullTextSearch`（手工升级参考 [`upgrade_v11.sql`](C:\Users\hhzx\Desktop\hhzx_blog\db\upgrade_v11.sql)）。**SQLite** 创建 FTS5 外部内容表 `article_fts`（`title/markdown/seo_title/seo_description/seo_keywords`，trigram 分词），并用 `AFTER INSERT/UPDATE OF .../DELETE` 触发器与 `article` 表自动同步；**MySQL** 创建 InnoDB FULLTEXT 索引 `ft_article_search`，优先使用内置 `ngram` 解析器支持中文，无法启用时回退默认解析器。搜索请求先走全文索引取出候选文章 ID，再应用原有的状态/删除/分类/作者/标签/归档过滤与相关度排序，正文不再执行 `%keyword%` 全表 LIKE。SQLite 少于 3 个 Unicode 字符（trigram 最小长度）、MySQL 1 个字符以及索引暂不可用时，才回退到规范化 LIKE 查询；标签/分类/作者名称仍使用小表 LIKE 匹配。新增集成测试覆盖新建、中文/英文检索、双字短词回退、引号安全、更新触发器、软删除过滤、物理删除触发器及 FTS 表丢失后的降级回退。
- **仍待外部基础设施**：缓存、限流、验证码仍为单进程内存实现，尚未接入 Redis；多实例部署前仍需迁移到共享缓存/限流/验证码服务。其余静态资源仍由 Nginx 提供，需确保 `/assets/` 与 `SPA_INDEX_FILE` 指向同一次前端构建。

### 1.12 内容多平台同步（微信公众号草稿箱 + 通用 Webhook）

- **同步目标管理**：新增 `sync_targets` 与 `sync_logs` 表（迁移 `V039ContentSync`，手工升级参考 [`upgrade_v12.sql`](C:\Users\hhzx\Desktop\hhzx_blog\db\upgrade_v12.sql)）。后台新增「内容同步」页面（`/admin/sync`，`settings:manage` 权限），可添加、编辑、启停、删除同步目标，配置密钥不回显，留空保持原值，支持一键测试连接。
- **自动触发与重试**：文章首次发布、定时发布、已发布文章更新时，在发布响应返回前只创建 `sync_logs` 持久化记录和 `content_sync` 后台任务，不执行外部网络请求；每个目标按文章更新时间生成版本避免重复入队。现有 durable worker 负责执行，失败按 1/2/4…分钟指数退避，最多 5 次；后台可查看每次同步状态、HTTP 状态、远端 ID、错误详情，并可手动重试单条记录或按文章 ID 手动同步。
- **微信公众号适配器（`platform = wechat_mp`）**：使用公众号 `cgi-bin/token` 获取并缓存 access_token；若同一文章之前已有成功草稿则调用 `draft/update` 更新原草稿，否则调用 `draft/add` 新建草稿。**封面自动选择并上传为永久图片素材（`material/add_material?type=image`）**：① 文章封面 `cover`；② 无封面时自动取正文第一张 Markdown/HTML 图片（可关闭，`use_content_cover`）；③ 仍无图时按文章标题自动生成 900×383 PNG 封面（`generate_cover`，内置开源字体 ZCOOL XiaoWei，底色跟随站点主题色）；④ 以上都不可用时回退到目标配置的默认 `thumb_media_id`。相同图片按 SHA-256 复用已上传的 media_id，不重复占用素材额度。正文由安全 Markdown 渲染，站内 `/uploads/...` 图片改写为 `PUBLIC_URL` 绝对地址；写入标题、作者、摘要、原文地址。**仅同步到公众号草稿箱，不自动群发/发表**，需要公众号具备草稿箱接口权限、服务器公网出口 IP 已加入公众号 IP 白名单；正文外链图片不会自动转存为微信图片素材，发表前请在公众号后台检查排版。
- **公众号素材管理**：新表 `wechat_media`（迁移 `V047WechatMedia`）记录每个公众号目标已上传的永久图片素材（media_id、名称、微信 URL、大小、来源：文章封面 / 正文首图 / 标题生成 / 手动上传 / 微信已有、关联文章与内容哈希）。后台新增「公众号素材」页（`/admin/wechat-media`，`settings:manage`）：按公众号目标查看素材卡片、**从微信同步已有图片素材**（`material/batchget_material`）、**手动上传图片**（png/jpg/jpeg/gif/bmp ≤10MB，上传到 `material/add_material`）、**设为默认封面**（更新目标 `default_thumb_media_id`）、**删除**（同时调用微信 `material/del_material` 并清理本地记录，若为默认封面则一并清除）。对应接口：`GET /api/admin/wechat/media`、`POST /api/admin/wechat/media/refresh`、`POST /api/admin/wechat/media/upload`、`POST /api/admin/wechat/media/{id}/default`、`DELETE /api/admin/wechat/media/{id}`。
- **通用 Webhook 适配器（`platform = webhook`）**：向自定义 HTTPS 地址 POST `article.published` JSON，正文同时包含 Markdown 与安全渲染 HTML、标题/摘要/封面/分类/标签/作者/发布时间/原文链接；支持可选 `Authorization: Bearer <token>` 与 `X-Hhzx-Signature: sha256=<HMAC_SHA256(body)>` 签名（实现位于 `services/content_sync.rs`，附 RFC 4231 测试向量）；接收端返回 2xx 即成功，可返回 `{ "id": "...", "url": "..." }` 写入同步日志。适合对接自建系统、n8n、Zapier 类自动化或支持的 Webhook 内容平台。
- **平台边界**：国内主流内容平台大多不向普通个人博客开放文章发布 API。知乎专栏、掘金、CSDN、简书、今日头条、百家号、搜狐号、网易号、小红书、B站专栏、微博等均没有面向普通个人开发者的稳定公开发文接口（或需企业合作/特定权限与人工审核），本项目不通过模拟登录或非公开接口绕过平台限制；这类平台可通过通用 Webhook 对接自建自动化网关，在遵守目标平台规则的前提下处理。

### 1.13 邮箱地址自动分配与后台邮箱管理

- **注册自动分配邮箱地址**：默认开启。新用户注册时，系统在同一数据库事务内按「用户名小写@默认域名」分配站内邮箱（例如 `alice@mail.example.com`），并写入 `mailboxes` 表；若候选地址已被其他邮箱、预留地址或账号联系邮箱占用，会自动尝试 `-2`、`-3` 等后缀，避免注册因地址冲突失败。`user.email` 字段仍是联系邮箱，不会被站内邮箱覆盖；注册返回的 `mailbox`、`GET /api/auth/me` 与 `GET /api/mailboxes/me` 都会展示当前用户绑定的邮箱。
- **自动分配可配置、可关闭**：后台「邮箱管理 → 注册自动分配规则」可热修改默认域名和自动分配开关，保存到 `k_v` 的 `mailbox_domain` / `mailbox_auto_assign`，下一条注册立即生效，无需重启或改 `.env`。Docker Compose 部署的数据库设置就是唯一运行时来源；`MAILBOX_DOMAIN`、`MAILBOX_AUTO_ASSIGN` 等环境变量仅作为后端在尚未保存后台设置时的兜底初始值（未配置时回退 `hhzx.local`，仅用于本地开发）。修改域名只影响之后新建的地址，不会改写已有邮箱；未显式设置收信主机名时，收信网关也会跟随该默认域名。
- **联系邮箱可选**：自动分配开启时，注册可以不填联系邮箱，仍会获得站内邮箱并成功注册；填写了联系邮箱时仍照常发送验证邮件。自动分配关闭时注册必须提供联系邮箱。为保持账号可找回，若用户既没有联系邮箱也没有绑定邮箱，个人资料/后台用户编辑会拒绝将该联系邮箱清空。
- **邮箱可用于登录**：所有用户都可以用「用户名或联系邮箱」登录；绑定且状态为 `active` 的站内邮箱地址也可以作为登录账号，大小写不敏感。邮箱被管理员停用后不能再用该地址登录，但原用户名/联系邮箱登录和已签发 JWT 不受影响。
- **后台邮箱管理 `/admin/mailboxes`**：新增独立权限 `mailbox:manage`（管理员通配符 `*` 自动拥有）及侧栏入口。页面包含邮箱总数/已绑定/未绑定/正常与停用统计、注册自动分配规则、关键词搜索、状态筛选、绑定情况筛选和分页列表。
- **创建与生命周期管理**：`POST /api/admin/mailboxes` 支持填写完整地址（可用其他域名）、仅填写前缀（自动拼接当前默认域名）或两者都留空（自动生成唯一地址）；可选择绑定一个已存在用户，也可以不绑定用户（`user_id = null`），用于共享地址、预留地址或外部用途。`PUT /api/admin/mailboxes/{id}` 支持修改地址、显示名称、备注、状态和绑定用户；`user_id: null` 表示解绑，省略字段表示保持原值。一个用户最多绑定一个邮箱，重复绑定返回 409；地址在邮箱目录和不同账号的联系邮箱之间必须唯一。`DELETE` 删除邮箱，`GET /api/admin/mailboxes/stats` 返回汇总，`GET /api/admin/mailboxes/user-options` 为绑定选择器提供用户搜索（含已绑定邮箱提示）。
- **数据保留与安全约束**：删除用户时不会删除其站内邮箱，而是在同一事务中改为未绑定，方便管理员重新分配或保留地址；停用邮箱只禁止该邮箱地址登录。为避免失去唯一找回方式，用户没有联系邮箱时不能解绑或删除其唯一绑定邮箱（需先补充联系邮箱或改绑到其他用户）。所有 `/api/admin/mailboxes*` 写操作自动进入操作审计；普通用户访问后台接口返回 403，未登录返回 401。
- **职责划分**：邮箱目录负责地址分配、绑定、状态和登录标识；真实对外收信由 1.14 的内置 Postfix 网关、收信服务和站内收件箱完成，站内验证/找回密码/订阅通知等系统发信仍由既有 SMTP / Outbox 完成。系统不会自动把站内分配的地址写成 `user.email` 用于验证或找回密码。
- **迁移与数据**：`V040Mailboxes` 幂等创建 `mailboxes` 表及 `address`、`user_id` 唯一索引和状态/域名索引；手工参考 `db/upgrade_v13.sql`，全新 MySQL 初始化脚本 `db/blog.sql` 同步包含新表与 `mailbox:manage` 权限。显式执行 `seed_demo` 时为演示管理员和普通用户各分配一个 `@hhzx.local` 邮箱；历史已存在账号不强制补发，管理员可为未分配用户创建并绑定。

### 1.14 真实对外收信：内置 Postfix 网关、后台动态配置与站内收件箱

> 历史说明：本节描述旧版 Postfix 方案。当前版本已改为上面的「纯 Rust 邮局系统」，`ops/postfix` 与 Compose 的 `postfix` 服务已删除，邮件由 Rust ESMTP 与 Lettre 直接处理。

- **内置 Postfix 网关（Docker Compose 默认启用）**：新增 `ops/postfix/` 镜像与 `postfix` 服务，Docker Compose 将宿主机 TCP `25` 映射到 `postfix:25`；API 的收信端口 `2525` 只在 Compose 内部网络暴露，不再直接发布到公网。完整链路为：**外部 MTA → 内置 Postfix:25（STARTTLS、实时校验域名/收件人）→ 内部 Rust 收信服务 `api:2525` → `mail_messages` → 我的收件箱**。
- **Postfix 不写死任何邮件参数**：Postfix 不把域名、主机名、TLS、体积上限等固化在 Compose 环境变量或镜像里，而是由后端把后台保存的设置发布到共享命名卷 `mta_runtime` 的私有运行时文件 `/app/mta-runtime/runtime.json`（权限 0600）；Postfix 容器后台监听该文件，发现变化后重新渲染 `main.cf`/TLS/传输映射，执行 `postfix check` 并自动 `postfix reload`。API 重启后会在首次循环重新发布当前数据库设置；Postfix 启动时等待后端运行时文件就绪。
- **后台「收信网关」`/admin/mail-gateway`**：管理员（`mailbox:manage`）可在页面直接配置并保存：
  - 是否启用真实对外收信（关闭时 Rust 监听停止、Postfix 拒收外部收件；重新开启自动恢复）；
  - 对外收信主机名（MX 主机名，用于 SMTP 欢迎语、Received 头、TLS 校验与自签证书 CN/SAN；未设置时跟随邮箱默认域名）；
  - 单封邮件最大体积（1–50 MB）、单封最多收件人（1–100）、SMTP 会话超时（10–300 秒）；
  - STARTTLS 模式：`opportunistic`（机会性加密，推荐）/ `mandatory`（强制 TLS，拒绝明文）/ `disabled`（停用 TLS）；
  - TLS 证书链 PEM 与私钥 PEM：可在后台上传/替换/清除。接口只返回 `tls_cert_configured` / `tls_key_configured` 标记，**绝不回显证书或私钥内容**；未上传时 Postfix 按当前主机名自动生成自签证书。清除后恢复自签兜底。
- **后端配置接口与热生效**：`GET/PUT /api/admin/mailboxes/inbound-config`（需 `mailbox:manage`）校验主机名、范围、TLS 模式与 PEM 格式后写入 `k_v`（键 `inbound_enabled`、`inbound_hostname`、`inbound_max_message_mb`、`inbound_max_recipients`、`inbound_timeout_secs`、`inbound_tls_mode`、`inbound_tls_cert_pem`、`inbound_tls_key_pem`），并通过 `AppState.inbound_notify` 唤醒收信监督任务。`services/mta_settings.rs` 统一解析“内置默认值 < 数据库设置”，`services/inbound_mail.rs::run_supervised` 根据变更热启动、停止或重配 Rust 收信监听并原子写出 Postfix 运行时文件，无需重启 API/Postfix 容器。修改「邮箱管理」的默认域名也会自动刷新未显式设置的主机名。
- **Postfix 动态域名/收件人校验**：镜像安装 `postfix`、`postfix-mysql`、`openssl`、`jq`；通过 MySQL 映射实时查询 `mailboxes`：
  - `relay_domains`：仅接受存在 `status='active'` 邮箱的域名；
  - `relay_recipient_maps`：仅接受精确存在且 `active` 的邮箱地址（含未绑定用户的邮箱），未知/停用地址在 Postfix 入站阶段即被拒绝；
  - `transport_maps`：把已接受域名的邮件投递给 `smtp:[api]:<后端收信端口>`（端口同样来自后端运行时配置）。
  这样新增/停用邮箱、后台新增其他域名都无需重启 Postfix；`mynetworks` 仅回环，配合 `reject_unauth_destination` 不会成为开放中继。Postfix 设置入站客户端速率/连接限制与 `smtpd_timeout`，启用 `smtpd_helo_required`、`disable_vrfy_command`，不支持 AUTH/匿名转发。
- **Rust 收信服务**：`api/src/services/inbound_mail.rs` 在后台监督任务下运行，接收 Postfix 转发的内部邮件。支持 `EHLO/HELO`、`MAIL FROM`、`RCPT TO`、`DATA`、`RSET`、`NOOP`、`VRFY`、`HELP`、`QUIT`、`SIZE`/`8BITMIME`、多收件人、重复 RCPT 幂等、点转义、会话超时、单封大小与收件人数限制、最大并发连接数；只接受 `active` 站内邮箱，未绑定邮箱亦可收信，外域/不存在/停用地址返回 `550`，超限返回 `552` 且不入库，数据库事务成功后才回 `250`，失败返回 `451`。每个本地收件人得到独立副本与独立已读状态，并追加带 HELO/IP/主机名/队列 ID/时间的 `Received` 头。
- **MIME 解析与存储**：使用 `mailparse` 解析 RFC 5322/MIME：RFC 2047 编码主题与显示名、`multipart/alternative`、`multipart/mixed`、字符集转换、quoted-printable、base64 正文。`mail_messages` 表保存 `message_id`、SMTP 信封发件人、解析后的发件人名称/地址、收件邮箱、主题、摘要、纯文本正文、HTML 正文、原始大小、对端 IP、收件时间与已读时间。仅 HTML 正文时自动派生可读文本摘要，解析失败回退原始内容不 panic；正文/HTML 为兼容 MySQL `TEXT` 各截断约 60 KB 并注明；当前版本提取纯文本/HTML 正文，**不保存附件**（附件部分被忽略，不提供下载）。
- **用户收件箱 `/admin/inbox`**：所有登录用户侧栏可见「我的收件箱」。`GET /api/inbox/messages` 返回绑定邮箱的分页 `{ mailbox, items, total, unread, page, size }`，支持主题/发件人/信封发件人/摘要/正文搜索与 `unread_only=true`；`GET /api/inbox/messages/{id}` 校验归属并返回正文同时标记已读；`POST /api/inbox/messages/read-all` 全部已读；`DELETE /api/inbox/messages/{id}` 删除单封。列表不下发正文，跨用户猜 ID 返回 404；未登录返回 401。
- **管理员查看任意邮箱收件**：后台「邮箱管理」行内「收件」进入 `/admin/inbox?mailbox_id=...`，可查看绑定用户或未绑定邮箱收到的全部邮件。后台接口 `GET /api/admin/mailboxes/{id}/messages`、`GET/DELETE /api/admin/mailboxes/{id}/messages/{messageId}`、`POST /api/admin/mailboxes/{id}/messages/read-all`（均需 `mailbox:manage`）；管理员打开邮件同步标记该邮箱副本已读。删除邮箱级联删除其 `mail_messages`；删除用户保留邮箱与邮件并转为未绑定，管理员仍可查看。
- **安全阅读**：详情默认显示纯文本；HTML 可切换网页视图，前端 `sanitizeEmailHtml`（DOMPurify）移除脚本、样式、表单、内嵌框架、SVG/事件处理属性及 `javascript:` 链接并提示外部图片仍可能由发件方服务器加载。删除/清空操作需确认。
- **上线步骤（全部参数在后台，无需 `.env` 邮件参数）**：
  1. 首次部署只需按 `.env.example` 配置基础设施：`MYSQL_PASSWORD`、`JWT_SECRET`、`PUBLIC_URL` 以及需要时的出站 `SMTP_*`；**不需要设置 `MAILBOX_*`、`INBOUND_*` 或任何证书/主机名环境变量**。
  2. 执行 `docker compose up -d --build`。内置 `postfix` 服务随栈启动，默认发布宿主机 `TCP 25`；`api` 的 `2525` 仅内部可见，由 Postfix 转发。
  3. 打开后台完成首次安装/登录 → **邮箱管理**：设置默认邮箱域名、自动分配开关并确认/调整邮箱地址（后台设置立即写入数据库）。
  4. 打开后台 **收信网关**：按向导配置收信开关、MX 主机名、体积/人数/超时限制、STARTTLS 模式；需要受信任证书时直接粘贴证书链与私钥并保存。保存后约 2–5 秒自动同步并热重载 Postfix 与收信监听。
  5. 按「收信网关 → 上线检查清单」显示的域名/主机名在域名服务商配置 DNS：`邮箱域名 MX 10 后台配置的主机名`，为主机名配置指向服务器公网 IP 的 `A`/`AAAA` 记录，建议配置 `PTR` 反向解析，并在防火墙/云安全组放行入站 `TCP 25`。
  6. 向任一正常状态邮箱发测试邮件，在「我的收件箱」或「邮箱管理 → 收件」查看；系统发信（验证码、找回密码、订阅通知）仍使用独立出站 `SMTP_*`。
- **协议与边界**：内置 Postfix 提供 STARTTLS（可后台配置模式/证书）、动态收件人校验、入站连接/速率限制；但不提供 IMAP/POP3、附件存储、病毒查杀、垃圾邮件智能过滤、SPF/DKIM/DMARC 校验或对外发信队列；自签证书仅适合测试或机会性加密，生产建议在后台上传受信任证书（如 Let's Encrypt fullchain + 对应私钥）。云厂商封禁 25 时仍需改用可用端口/转发或前置云邮件网关。`INBOUND_SMTP_*` 环境变量仅保留为无后台配置/非 Compose 直接运行时的底层兜底，后台保存值始终优先。
- **迁移与测试**：`V041InboundMail` 幂等创建 `mail_messages` 及 `(mailbox_id, received_at)`、`(mailbox_id, read_at)` 索引；全新 `db/blog.sql` 与手工参考 `db/upgrade_v14.sql` 同步。集成测试覆盖真实 TCP SMTP 收信、MIME/点转义/独立副本、管理员收件、后台收信设置持久化、TLS 材料只写不回显、运行时文件同步、监听热启停与 SMTP banner/SIZE 热更新；`ops/postfix/docker-entrypoint.sh` 通过 `sh -n` 语法校验。

### 1.15 统一控制 API：调整全站功能与运维动作

- **独立权限与统一入口**：新增 `control:manage` 权限（内置管理员通配符 `*` 自动拥有，可在「角色权限」授予自定义角色）。所有控制接口位于 `/api/admin/control/*`，匿名返回 401、无权限返回 403，成功写操作自动写操作审计。完整字段、请求示例和动作说明见 [docs/CONTROL_API.md](CONTROL_API.md)。
- **全站总览 `GET /api/admin/control/overview`**：一次返回 `features`（功能开关）、`site`（全部站点设置）、`mailbox_policy`（域名/自动分配）、`mta`（收信网关，证书只回显配置标记）、`seo_push`（脱敏后的索引配置）、`sync_targets`（同步目标脱敏列表）、`stats`（有 `dashboard:view` 时返回仪表盘聚合统计）、`runtime`（对外 URL、内部收信绑定、出站 SMTP 是否配置、运行时文件是否启用、缓存条目数）以及 `endpoints`（全部下游管理 REST 接口索引：文章/分类/标签/评论/媒体/用户/角色/时间线/设置/邮件/SEO/同步/备份/审计）。
- **功能开关 `GET/PUT/PATCH /api/admin/control/features`**：保存于 `k_v` 的 `feature_*` 键，`PATCH/PUT` 均为部分更新，立即失效 5 秒读缓存并在同一 API 进程即时生效。共 11 项：
  - `maintenance_mode` + `maintenance_message`：维护模式，公开 API 返回 `503` JSON、公开 SSR 页面返回真实 `503` 维护页（`noindex`）；`/api/health`、登录、`/setup`、`/api/settings`、`/api/capabilities`、订阅确认/退订、`/metrics` 仍可用，后台 API 不受影响。
  - `registration_enabled`：关闭后普通注册返回 403，不影响已有账号登录与首次安装；
  - `comments_enabled`、`comment_captcha_enabled`：关闭/开启评论与动态验证码（验证码默认仍取 `COMMENT_CAPTCHA` 配置，后台开关优先）；
  - `likes_enabled`、`subscriptions_enabled`：关闭点赞/取消点赞与新订阅（历史数据保留，已有订阅退订仍可用）；
  - `search_enabled`：关闭带 `keyword`/`q` 的公开搜索；
  - `uploads_enabled`：关闭图片上传，已有媒体不受影响；
  - `rss_enabled`、`sitemap_enabled`：关闭时 `/rss.xml`、`/sitemap.xml` 返回 404。
- **公开能力发现 `GET /api/capabilities`**：无需登录返回当前功能开关，供前端或其他系统调整界面与调用策略；维护模式下仍可读取。
- **跨模块配置写接口**：
  - `PUT /api/admin/control/site`：更新完整站点设置（复用 `SiteSettings` 校验与缓存失效）；
  - `PUT /api/admin/control/mailbox-policy`：更新邮箱域名/注册自动分配并通知收信监督任务；
  - `PUT /api/admin/control/mail-gateway`：更新后台「收信网关」全部参数/TLS，并自动热同步 Postfix 与收信服务；
  - `PUT /api/admin/control/seo-push`：更新 IndexNow/百度/Bing/Google 配置并保持敏感值脱敏；
  - `PUT /api/admin/control/sync-targets/{id}`：委托现有同步目标校验逻辑更新单个目标。
- **运维动作 `POST /api/admin/control/actions/{action}`**（JSON 请求体，可带 `limit`/`stale_hours`）：
  - `cache.clear` 清空进程缓存；`articles.publish_due` 立即发布到期定时文章；
  - `jobs.run_once` 执行一轮持久任务+邮件重试；`emails.retry_due` 立即重试到期发件箱；
  - `media.cleanup_orphans` 清理孤立媒体；`mailboxes.assign_missing` 为既有未分配用户按默认域名补发邮箱（幂等）；
  - `mta.resync` 通知收信监督任务热重载；`backup.offsite.run` 立即异地备份（未配置返回 400）；
  - `seo.index_check_batch` 批量复检文章收录（受 `limit` 和 `stale_hours` 限制）。
  未知动作返回 400 并列出支持项；所有动作复用现有后台服务逻辑，不执行任意代码。
- **验证**：集成测试覆盖权限隔离、总览内容、站点/邮箱策略/收信网关/SEO 更新、功能开关的每项实际拦截效果、维护模式对公开 API/SSR/指标/登录的影响、幂等补发邮箱、各动作成功与错误路径以及审计日志；详见 `api/tests/api_integration.rs::control_api_adjusts_all_features_configuration_and_runs_actions`。

---

## 2. 快速开始

### 2.1 本地开发（SQLite 零配置）

要求：Rust 1.94+（edition 2024）、Node.js 20.19+。

```bash
cd api
cp .env.example .env
# 编辑 .env，至少设置随机 JWT_SECRET，并可选：DATABASE_URL=sqlite://hhzx_dev.db?mode=rwc
cargo run
```

另开终端启动前端：

```bash
cd ui
npm install
npm run dev
```

打开 `http://localhost:5173`：

1. 首次启动数据库为空，会自动跳转 `http://localhost:5173/setup`；
2. 填写站点名称与管理员账号/邮箱/密码，完成安装后直接进入后台；若服务端配置了 `SETUP_TOKEN`，同时填写“安装令牌”；
3. 若想体验 0.2 的演示数据，可在 API 目录显式运行：

```bash
cargo run --bin seed_demo
# 管理员 hhzx / Admin@123456，普通用户 user1 / User@123456
```

> `seed_demo` 只在数据库没有任何用户时工作；已有站点请勿执行。演示密码仅用于本地体验，请立即修改。

### 2.2 Docker Compose（MySQL + API + 内置 Postfix + Nginx）

```bash
cp .env.example .env
# 只填写基础设施凭据与地址：MYSQL_ROOT_PASSWORD、MYSQL_PASSWORD、JWT_SECRET、PUBLIC_URL 等
docker compose up -d --build
```

- `db/blog.sql` 在 MySQL 数据卷首次初始化时执行：只创建结构、基础角色/权限、默认分类和设置，**不写入任何用户或示例文章**。
- 启动后访问 `http://localhost:8080/setup` 完成首次安装；公网新部署建议先在根 `.env` 设置随机 `SETUP_TOKEN` 并在安装页填写，安装完成后移除。
- Compose 同时启动内置 `postfix` 收信网关并把宿主机 `25` 端口映射到 `postfix:25`；`api:2525` 只在内部网络可达。安装后登录后台，在 **邮箱管理** 配置邮箱域名与自动分配，在 **收信网关** 配置主机名、收信开关、体积/会话限制、STARTTLS 模式与证书；保存后自动热同步到 Postfix 与收信服务。**不需要在根目录 `.env` 写任何邮箱或收信参数。**
- Nginx 将 `/api/`、`/uploads/`、`/share/`（文章与全部公开列表预渲染页）、`/sitemap.xml`、`/rss.xml`、`/robots.txt`、`/indexnow-key.txt` 代理到 API；普通浏览器访问首页、文章与各列表页仍加载 SPA，常见搜索引擎/社交爬虫 User-Agent 会被重写到后端对应的 `/share/...` 预渲染页面。`TRUST_PROXY=true` 让 API 从 `X-Forwarded-For` 取真实访客 IP 做限流。
- 需要真实发信时在根目录 `.env` 配置 `SMTP_HOST/SMTP_PORT/SMTP_USERNAME/SMTP_PASSWORD/SMTP_FROM/SMTP_STARTTLS`；不配置则用 Outbox 模式。

### 2.3 MySQL 手工初始化 / 从 0.2 升级

全新安装：在 MySQL 8+ 执行 `db/blog.sql`，配置 `DATABASE_URL=mysql://用户:密码@主机:3306/hhzx_blog` 后启动 API，再打开 `/setup`。

从 0.2 旧库升级（推荐）：

```bash
cd api
cargo run --bin migrate   # 或直接启动 API，启动时也会自动迁移
```

迁移会幂等补列、建表、建索引、修改长字段为 TEXT，并回填 slug/预览令牌/旧标签。`db/upgrade_v4.sql` 是等价的手工 SQL 参考，仅在无法运行二进制且确认当前仍是 0.2 结构时执行一次（先备份）。0.3 的 `upgrade_v2.sql`/`upgrade_v3.sql` 仍保留给更早版本逐级升级。

---

## 3. 配置项（api/.env）

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `HOST` / `PORT` | `127.0.0.1` / `8888` | API 监听地址；Docker 内为 `0.0.0.0` |
| `DATABASE_URL` | 无（必填） | `mysql://…` 或 `sqlite://…?mode=rwc` |
| `JWT_SECRET` | 无（必填） | 至少 32 位、非示例占位符 |
| `JWT_TTL_HOURS` | `72` | 1–720 |
| `ALLOWED_ORIGINS` | 本地 5173/8080 | 逗号分隔 CORS 来源 |
| `UPLOAD_DIR` / `MAX_UPLOAD_MB` | `./uploads` / `5` | 上传目录 / 单张原始文件大小上限（1–20 MB） |
| `TRUST_PROXY` | `false` | 仅在 API 只接受可信反向代理访问时设 `true`；取 `X-Forwarded-For` 最右侧代理追加 IP。内置 Nginx 已用 `$remote_addr` 覆盖该头 |
| `PUBLIC_URL` | `http://localhost:8080` | 对外站点地址，用于邮件链接、canonical、sitemap、RSS、分享页 |
| `COMMENT_CAPTCHA` | `true` | 评论算术验证码开关（测试可设 `false`） |
| `SMTP_HOST` | 空 | 为空时邮件进入 `email_outbox`（正文不写日志、发件箱仅超级管理员可读且摘要脱敏） |
| `SETUP_TOKEN` | 空 | 可选的一次性安装令牌；公网新实例建议设置，在 `/setup` 页面或安装请求 `setup_token` 字段提交 |
| `SMTP_PORT` / `SMTP_STARTTLS` | `587` / `true` | SMTP 端口与 STARTTLS |
| `SMTP_USERNAME` / `SMTP_PASSWORD` / `SMTP_FROM` | 空 / 空 / `Hhzx Blog <no-reply@localhost>` | SMTP 认证与发件人 |
| `MAILBOX_DOMAIN` / `MAILBOX_AUTO_ASSIGN` | 取 `SMTP_FROM` 域名或 `hhzx.local` / `true` | 仅无后台配置时的兜底初始值；Compose 运行时以 **后台「邮箱管理」** 保存的数据库设置为准，无需写入 `.env` |
| `INBOUND_SMTP_BIND` / `INBOUND_SMTP_PORT` | `127.0.0.1` / `2525` | 容器内部收信监听地址/端口（基础设施连接参数）；Compose 注入 `0.0.0.0:2525`，由内置 Postfix 转发 |
| `MTA_RUNTIME_FILE` | Compose 注入 `/app/mta-runtime/runtime.json` | 后端发布后台设置给内置 Postfix 的共享运行时文件路径（内部基础设施参数） |
| `INBOUND_SMTP_ENABLED` / `INBOUND_SMTP_HOSTNAME` / `INBOUND_SMTP_MAX_MESSAGE_MB` / `INBOUND_SMTP_MAX_RECIPIENTS` / `INBOUND_SMTP_TIMEOUT_SECS` | `true` / 默认邮箱域名 / `10` / `25` / `60` | 仅无后台配置或非 Compose 直接运行时的兜底值；实际运行参数全部在 **后台「收信网关」** 配置并热同步，后台保存后优先 |
| `TLS_CERT_PATH` / `TLS_KEY_PATH` | 空 | 同时配置时由 Axum 直接提供 HTTPS |
| `SEO_AUTO_SUBMIT` / `INDEXNOW_ENABLED` | `true` / `true` | 首次初始化默认值；运行时在后台「SEO 推送 → 通道配置」热修改 |
| `INDEXNOW_KEY` / `INDEXNOW_ENDPOINT` / `INDEXNOW_KEY_LOCATION` | 派生 32 位 key / `https://api.indexnow.org/indexnow` / `{PUBLIC_URL}/indexnow-key.txt` | 首次初始化默认值；可在后台直接编辑密钥与地址 |
| `BAIDU_PUSH_TOKEN` / `BAIDU_PUSH_SITE` / `BAIDU_PUSH_ENDPOINT` | 空 / `PUBLIC_URL` origin / `http://data.zz.baidu.com/urls` | 首次初始化默认值；可在后台填写/清除 Token 并即改即用 |
| `SEO_PUSH_TIMEOUT_SECS` | `8` | 首次初始化默认值（2–30 秒），后台可热修改 |
| `BING_WEBMASTER_API_KEY` / `BING_SITE_URL` | 空 / `PUBLIC_URL` | Bing 收录查询首次初始化默认值；后台可热修改/清除，Key 不回显 |
| `GOOGLE_SERVICE_ACCOUNT_JSON` 或 `GOOGLE_SERVICE_ACCOUNT_FILE` / `GOOGLE_SITE_URL` | 空 / `{PUBLIC_URL}/` | Google 收录查询首次初始化默认值；服务账号 JSON 仅存数据库且不回显 |
| `RUST_LOG` | `hhzx_blog_api=info,tower_http=info` | 日志过滤 |

---

## 4. 公开接口速查（均以 `/api` 为前缀）

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/setup/status` | `{ needs_setup }` |
| POST | `/setup/install` | 首次安装（仅空库可用，返回 token/user/roles/permissions） |
| POST | `/auth/login` `/auth/register` | 登录 / 注册（已有用户后开放注册） |
| POST | `/auth/verify-email` | 邮箱验证 `{ token }` |
| POST | `/auth/forgot-password` `/auth/reset-password` | 找回 / 重置密码 |
| GET | `/captcha` | 获取评论算术验证码 |
| GET | `/mailboxes/policy` | 当前邮箱分配规则 `{ domain, auto_assign }`（注册页展示用） |
| GET | `/articles` | 列表/全文搜索/排序/归档筛选；返回 `PageData<ArticleCard>` |
| GET | `/articles/{idOrSlug}` | 公开详情（含 SEO、`liked`、`prev`、`next`） |
| POST/DELETE | `/articles/{idOrSlug}/like` | 点赞 / 取消（按访客去重） |
| GET | `/articles/{idOrSlug}/related` | 相关文章 |
| GET/POST | `/articles/{id}/comments` | 分页评论 / 发评论（带 `captcha_id/captcha_answer`） |
| PUT/DELETE | `/comments/{id}` | 凭 `manage_token`（body 或 `x-comment-token`）或登录本人/管理员编辑、撤回 |
| GET | `/preview/{token}` | 草稿预览 |
| GET | `/archives` | 年/月归档 |
| GET | `/authors/{id}` | 公开作者资料 |
| GET | `/categories` `/tags` `/timeline` `/settings` | 站点公开数据 |
| POST | `/subscriptions` `/subscriptions/confirm` `/subscriptions/unsubscribe` `/subscriptions/unsubscribe-request` | 订阅全流程 |
| GET/POST | `/notifications` `/notifications/read-all` `/notifications/{id}/read` | 登录用户站内通知 |
| — | 根级 `/share/article/{slug}`、`/share/home`、`/share/category/{id}`、`/share/tag/{id}`、`/share/author/{id}`、`/share/archive`、`/share/timeline`、`/sitemap.xml`、`/rss.xml`、`/robots.txt`、`/indexnow-key.txt` | 文章 SSR/分享页（旧 slug 301）、公开列表预渲染页、站点地图、RSS、robots、IndexNow 验证文件 |

后台接口均需 `Authorization: Bearer <token>` 与对应权限；主要新增：`/api/files` 上传（`file:upload`，普通用户只能列出/删除本人媒体）、`/api/admin/media*` 媒体（全站列表删除及孤立清理需 `media:manage`）、`/api/admin/articles/trash|revisions*|restore|purge`、`/api/admin/comments/{id}/approve|reject`、`/api/admin/audit-logs`、`/api/admin/subscribers`、`/api/admin/backup/export|import`、`/api/admin/seo/push-config`（GET/PUT）、`/api/admin/seo/push-logs`、`/api/admin/seo/push/{articleId}`、`/api/admin/seo/article-index`、`/api/admin/seo/index-check/{articleId}`（均需 `settings:manage`）；`/api/admin/emails` 与 `/api/admin/emails/{id}/retry` 仅通配符 `*` 管理员可访问。所有写操作自动写审计日志（`audit:view` 可查看）。

邮箱相关接口：`GET /api/mailboxes/me`（登录用户查看自己的邮箱）；后台 `GET/POST /api/admin/mailboxes`、`GET/PUT/DELETE /api/admin/mailboxes/{id}`、`GET /api/admin/mailboxes/stats`、`GET /api/admin/mailboxes/user-options`、`GET/PUT /api/admin/mailboxes/config`（均需 `mailbox:manage`）。

收件箱接口（需登录）：`GET /api/inbox/messages`、`GET/DELETE /api/inbox/messages/{id}`、`POST /api/inbox/messages/read-all`。管理员查看任意邮箱邮件：`GET /api/admin/mailboxes/{id}/messages`、`GET/DELETE /api/admin/mailboxes/{id}/messages/{messageId}`、`POST /api/admin/mailboxes/{id}/messages/read-all`（均需 `mailbox:manage`）。

统一控制 API（需 `control:manage`，完整文档见 [docs/CONTROL_API.md](CONTROL_API.md)）：`GET /api/admin/control/overview`；`GET/PUT/PATCH /api/admin/control/features`；`PUT /api/admin/control/site`、`/mailbox-policy`、`/mail-gateway`、`/seo-push`、`/sync-targets/{id}`；`POST /api/admin/control/actions/{action}`。公开功能开关：`GET /api/capabilities`。

---

## 5. 前端页面

- 公开：`/` 首页、`/article/:idOrSlug`、`/preview/:token`、`/category/:id`、`/tag/:id`、`/archive`、`/author/:id`、`/timeline`、`/login`、`/forgot-password`、`/reset-password`、`/verify-email`、`/newsletter/:action?`、`/forbidden`。
- 首次安装：`/setup`。
- 后台：仪表盘（统计 + 14 天趋势 + 通知铃铛）、**我的收件箱**（所有登录用户可用，支持搜索、只看未读、全部已读、纯文本/净化网页视图、删除）、文章管理（状态筛选 + 回收站）、文章编辑器（Markdown 分屏、标签、封面、Slug/SEO/OG/Canonical、状态/定时、本地自动保存、版本历史抽屉、预览链接、源图上传）、分类、标签、评论审核、媒体库、用户、**邮箱管理**（自动分配规则 + 邮箱统计/搜索/筛选、创建/编辑/启停/绑定解绑/删除、每行「收件」进入任意邮箱的管理员收件视图）、角色权限、时间线、站点设置（含评论审核开关、备份导入导出）、系统维护（操作审计/邮件发件箱）、个人资料（展示我的邮箱地址、邮箱验证状态与重发）。注册页会自动展示当前分配域名和预览地址，支持不填联系邮箱直接注册。

---

## 6. 质量验证

本次 0.3 已在本地实际执行并通过：

```bash
# 后端
cd api
cargo clippy --all-targets -- -D warnings
cargo test          # 34 组集成测试（在原有 29 组基础上新增委托 RBAC/发件箱脱敏、找回密码与 JWT 撤销、媒体与仪表盘权限、评论复审/通知门控、首次安装令牌与并发安装、订阅确认过期等回归）+ 22 项单元测试（缓存/IP/SMTP 退信分类/HMAC 标准向量/邮箱地址校验/MIME 收信解析与恶意输入/Markdown URL 白名单/封面下载地址校验/MTA TLS 配置校验/功能开关合并）
cargo build --release

# 前端
cd ui
npm test            # 16 个测试文件、45 项单测（在原有工具函数/去重/净化测试上新增编辑器自动保存与历史恢复、Setup/登录防重入、Article/Home 请求竞态、AdminUsers/AdminAudit/AdminMailGateway 权限与失败态、通知已读、评论回复/复审等）
npm run type-check
npm run build-only
npm run e2e         # 需要 API/Vite 已启动；CI 自动安装 Chromium，本地可设 E2E_BROWSER_PATH 指向 Edge/Chrome

# 浏览器端到端（Edge headless + Playwright，ui/e2e 共 9 个用例）
# 覆盖：公开 SSR/404/指标、后台发件箱与 SEO、后台收信网关保存全部邮件参数、
# 注册自动分配邮箱与后台邮箱管理、真实 SMTP 投递 → 收件箱列表/纯文本与净化 HTML 阅读/
# 已读状态/删除、管理员查看邮箱收件。
# 另有历史浏览器专项覆盖首次安装、文章版本/评论/订阅/媒体/SEO、主题色权限隔离等。
```

后端测试覆盖：首次安装不可重复、空库禁止注册；**统一控制 API 的权限隔离、全站总览、站点/邮箱/收信网关/SEO 配置更新、11 项功能开关的实际拦截效果、维护模式 503 与允许名单、幂等补发邮箱、缓存/队列/发件/媒体/收信同步/SEO 动作、错误动作与审计日志**；**后台「收信网关」设置的默认值/权限隔离/范围与 PEM 校验、TLS 只写不回显/保留与清除、数据库持久化、内置默认值跟随邮箱域名、共享运行时 JSON 原子发布、收信监听热启停与 banner/SIZE 热更新**；**站内邮箱自动分配、冲突后缀、联系邮箱跨表唯一、后台创建/绑定/解绑/启停/删除与权限隔离**；**真实 TCP SMTP 收信（EHLO/SIZE/8BITMIME、多 RCPT 独立副本、大小写与重复 RCPT、点转义、RFC2047 编码主题/发件人、HTML-only 文本提取、552 超限与 550 非本站/停用邮箱拒收）、收件箱隔离/搜索/未读/全部已读/删除、管理员查看未绑定邮箱与邮箱删除级联邮件**；slug 去重/SEO/定时发布/版本历史恢复/回收站恢复与彻底删除/草稿预览/相关/归档/作者/搜索/排序/SSR/sitemap/RSS/robots；验证码、审核、令牌编辑与撤回、回复通知、全部已读；邮箱验证、找回密码、订阅确认/通知/退订、审计日志、发件箱、备份导入导出；媒体真实 PNG 压缩/缩略图/孤立清理；原有文章归属、RBAC、设置、时间线、旧密码迁移与上传安全检查；旧版 SQLite 库原地迁移（补列/建表/保留旧数据并回填 slug、预览令牌与旧逗号标签）；主题色默认值与权限隔离；**缓存失效与仪表盘聚合统计一致性**；**发布触发 IndexNow + 百度异步推送（本地 Mock 校验请求体、密钥文件、权限隔离、草稿不推送、草稿发布触发、手动重推与日志筛选）**；**运行时 SEO 配置 PUT 热更新（非法参数拒绝、Token 不回显/可清除、关闭后立即停止推送、更换密钥后验证文件与下一次提交立即生效）**；**文章收录检测（本地 Mock Google OAuth/URL Inspection 与 Bing GetUrlInfo：已收录/未收录解析、Token 缓存、百度人工提示、结果持久化与筛选、权限隔离、草稿拒绝、无效服务账号拒绝、清除凭证后返回未配置查询）**；**全部公开列表预渲染（首页/分类/标签/作者/归档/时间线 200、title/canonical/JSON-LD/主题色、过滤草稿、未知分类/标签/作者真实 404 与 noindex）**；**异步通知（发布后轮询收到订阅邮件、评论后轮询收到站内通知）**；**发件箱重试（普通用户 403、记录不存在 404、未配置 SMTP 400、已发送重复重试 400、SMTP 失败原地更新状态/错误且不新增行并保留创建时间）**；**旧 slug 的 API 与预渲染 301 重定向**；另有缓存 TTL/类型隔离/前缀失效/命中计数、邮箱地址校验、MIME 解析、MTA TLS 配置与功能开关合并单元测试。

---

## 7. 项目结构

```text
hhzx_blog/
├─ api/
│  ├─ src/
│  │  ├─ controller/      # auth/article/comment/seo/media/backup/audit/...
│  │  ├─ entity/          # SeaORM 实体（含 likes/revisions/media/notifications/mailboxes/...）
│  │  ├─ services/        # 分析统计、发信、邮箱分配、MTA设置同步、内置收信 SMTP、通知、审计、slug/摘要工具
│  │  ├─ migrations.rs    # 0.3 幂等结构迁移
│  │  ├─ database.rs      # 连接、SQLite schema、RBAC 种子、backfill、显式 seed_demo
│  │  ├─ router.rs        # /api 与根级 SEO 路由
│  │  └─ bin/{migrate,seed_demo}.rs
│  └─ tests/api_integration.rs
├─ ui/
│  ├─ src/{api,components,layouts,router,stores,types,utils,views}
│  ├─ e2e/                 # Playwright 回归套件
│  └─ nginx.conf           # 统一 SSR/API/上传反代，后台与登录加载 SPA
├─ db/
│  ├─ blog.sql            # 0.3 全新结构（无演示账号）
│  ├─ upgrade_v2.sql / upgrade_v3.sql / upgrade_v4.sql
├─ ops/postfix/           # 内置收信 Postfix：Dockerfile、运行时配置 watcher、TLS 目录
├─ docs/CONTROL_API.md    # 统一控制 API 字段、示例与动作手册
├─ docs/screenshots/
├─ docker-compose.yml
└─ .env.example
```

## 8. 已知说明

- 未配置 SMTP 时邮件不会真正发出，只进入 `email_outbox` 且正文不写日志。为避免一次性令牌经发件箱泄露，后台发件箱仅通配符管理员可见且 API 预览脱敏；本地开发验证找回密码/订阅确认应配置捕获型 SMTP，或直接查看本地 SQLite 的 `email_outbox.body_text`（原始正文仅因 SMTP 重试需要而保留，数据库访问权限必须严控）。
- 公开页现在由 API 统一输出分页 SSR HTML 与真实状态码；普通浏览器通过 `SPA_INDEX_FILE` 指向的前端构建接管为 SPA（非 Vue 同构 hydration，接管前隐藏 SSR 节点）。没有 Nginx/API 反代时应直接访问服务端页面或自行配置等价路由，并让 `/assets/` 指向同一次前端构建；旧 `/share/...` 页面仍可单独访问但只保留先前首屏覆盖范围。
- 通知任务落库并由 worker 持久处理，但发送语义为至少一次：多实例同时运行 worker 时文章任务可被多次领取（任务领取按行条件更新，单实例不会重复；邮件手动重试仅进程内互斥），生产多实例建议只运行一个 worker 或引入数据库租约/专业队列。SMTP 永久退信按错误文本分类，未接入 IMAP 退信邮箱或厂商退信 webhook；`bounced` 仅抑制订阅群发，不阻止账号类事务邮件继续尝试。
- 自定义页脚 HTML 仍为高权限功能，内容原样输出并可执行脚本；写入权限已收紧为通配符 `*` 超级管理员（含备份导入），普通 `settings:manage` 委托账号只能查看不能修改。请只粘贴可信代码并保护超级管理员账号。
- 上传的 GIF 保留原文件以维持动画，其余位图会重编码压缩；原始媒体大小仍受 `MAX_UPLOAD_MB` 限制。
- 站内邮箱地址由 `mailboxes` 表管理，支持分配、绑定用户、启停和作为登录标识；收到的邮件保存在 `mail_messages`，用户可在「我的收件箱」阅读，管理员可在「邮箱管理 → 收件」查看任意邮箱（含未绑定邮箱）的邮件。Docker Compose 默认内置 Postfix 网关（端口 25、STARTTLS、动态收件人校验）+ Rust 收信服务，所有邮件参数在后台「收信网关」配置并自动热同步；不保存附件、正文截断至约 60 KB、不校验 SPF/DKIM/DMARC、不提供病毒/智能垃圾邮件过滤。不会自动替换账号的联系邮箱，也不会把站内通知改成投递到站内收件箱（系统通知仍通过发信 SMTP / Outbox 发送到 `user.email`）。

## License

[MIT](../LICENSE)
