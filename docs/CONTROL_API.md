# Hhzx Blog 统一控制 API

统一控制 API 面向自动化脚本、运维面板和外部管理系统，用一组稳定的 `/api/admin/control/*` 接口读取全站配置、调整功能开关、修改各模块运行时参数并触发后台维护动作。所有写操作都会进入操作审计日志。

## 1. 认证与权限

1. 使用管理员账号登录获取 JWT：

   ```bash
   curl -s -X POST http://127.0.0.1:8888/api/auth/login \
     -H 'Content-Type: application/json' \
     -d '{"username":"hhzx","password":"Admin@123456"}'
   ```

   响应中的 `data.token` 用于后续请求。

2. 请求头携带 `Authorization: Bearer <token>`。

3. 控制接口需要 **`control:manage`** 权限：
   - 内置「管理员」角色通过通配符 `*` 自动拥有；
   - 其他自定义角色可在后台「角色权限」或 `PUT /api/admin/roles/{id}` 中授予；
   - 未登录返回 `401`，已登录但无权限返回 `403`；
   - 所有响应使用统一包装：`{"code":200,"message":"请求成功","data":...}`。

4. 基础地址默认 `http://127.0.0.1:8888/api`（Docker 经 Nginx 时为 `http://localhost:8080/api`）。

## 2. 接口总览

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/admin/control/overview` | 一次返回全站功能开关、站点设置、邮箱策略、收信网关、SEO、同步目标、统计、运行时信息和全部下游 REST 接口索引 |
| GET | `/api/admin/control/features` | 读取功能开关 |
| PUT / PATCH | `/api/admin/control/features` | 部分更新功能开关与维护模式；省略字段保持原值 |
| PUT | `/api/admin/control/site` | 更新全部站点设置（请求体同 `/api/admin/settings`，与 `SiteSettings` 完整结构一致） |
| PUT | `/api/admin/control/mailbox-policy` | 更新邮箱域名与注册自动分配策略 |
| PUT | `/api/admin/control/mail-gateway` | 更新内置 Postfix/收信网关参数与 TLS 证书 |
| PUT | `/api/admin/control/seo-push` | 更新 IndexNow/百度/Bing/Google 收录查询配置（请求体同 `/api/admin/seo/push-config`） |
| PUT | `/api/admin/control/sync-targets/{id}` | 更新单个内容同步目标（请求体同 `/api/admin/sync/targets/{id}`，可只传 `{"enabled":false}`） |
| POST | `/api/admin/control/actions/{action}` | 执行运维动作；请求体为 JSON（无参数时传 `{}`） |
| GET | `/api/capabilities` | **公开**：返回当前功能开关，供前端/第三方展示与适配；维护模式下仍可访问 |

## 3. 功能开关 `/api/admin/control/features`

`PATCH` 或 `PUT` 均为**部分更新**：只修改传入字段。返回完整功能开关对象。

| 字段 | 默认值 | 控制效果 |
| --- | --- | --- |
| `maintenance_mode` | `false` | 开启后公开 API 返回 `503` JSON、服务端渲染公开页面返回 `503` 维护页 HTML；健康检查、登录、初始化、`/api/settings`、`/api/capabilities`、`/api/mailboxes/policy`、订阅确认/退订及 `/metrics` 仍可用。后台 API 不受影响，管理员可登录关闭维护模式。 |
| `maintenance_message` | `站点正在维护中，请稍后访问。` | 维护模式显示给访客的提示，最多 300 字符；提交空白恢复默认提示 |
| `registration_enabled` | `true` | `false` 时 `POST /api/auth/register` 返回 `403`；不影响已有用户登录和首次安装 `/setup` |
| `comments_enabled` | `true` | `false` 时新评论/回复返回 `403`；历史评论仍可读，编辑/撤回不受影响 |
| `comment_captcha_enabled` | 取 `COMMENT_CAPTCHA` 初始值 | 控制评论算术验证码；`GET /api/captcha` 的 `required` 与 `POST /api/articles/{id}/comments` 校验同步生效 |
| `likes_enabled` | `true` | `false` 时文章点赞与取消点赞返回 `403`；历史点赞数保留 |
| `subscriptions_enabled` | `true` | `false` 时新订阅申请返回 `403`；已有订阅的确认/退订链接仍可用 |
| `search_enabled` | `true` | `false` 时带 `keyword`/`q` 的公开文章搜索返回 `403`；普通文章列表仍可用 |
| `uploads_enabled` | `true` | `false` 时 `POST /api/files` 上传返回 `403`；媒体库已有内容与清理不受影响 |
| `rss_enabled` | `true` | `false` 时 `/rss.xml` 返回 `404` |
| `sitemap_enabled` | `true` | `false` 时 `/sitemap.xml` 返回 `404` |

示例：关闭评论与搜索、开启维护模式并立即生效：

```bash
curl -s -X PATCH http://127.0.0.1:8888/api/admin/control/features \
  -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{
    "maintenance_mode": true,
    "maintenance_message": "系统升级中，预计 10 分钟恢复",
    "comments_enabled": false,
    "search_enabled": false
  }'
```

恢复全部功能：

```bash
curl -s -X PUT http://127.0.0.1:8888/api/admin/control/features \
  -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"maintenance_mode":false,"comments_enabled":true,"search_enabled":true}'
```

开关保存在 `k_v`（`feature_*` 键），无需迁移或重启；同一 API 进程立即生效，多实例部署最多有 5 秒读缓存窗口。公开端可随时调用 `GET /api/capabilities` 获取同一个功能开关对象。

## 4. 其余可调配置

### `PUT /api/admin/control/site`

请求体为完整 `SiteSettings`，与 `PUT /api/admin/settings` 相同。建议先 `GET /api/admin/control/overview` 取 `data.site`，修改字段后整体提交；会自动刷新站点设置缓存。

```bash
curl -s -X PUT http://127.0.0.1:8888/api/admin/control/site \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"site_name":"我的博客", "...":"完整 SiteSettings 字段"}'
```

### `PUT /api/admin/control/mailbox-policy`

```json
{"domain":"mail.example.com","auto_assign":true}
```

与后台「邮箱管理 → 注册自动分配规则」等价；同时通知收信监督任务同步默认主机名。

### `PUT /api/admin/control/mail-gateway`

请求体与 `PUT /api/admin/mailboxes/inbound-config` 相同，字段：`enabled`、`hostname`、`max_message_mb`、`max_recipients`、`timeout_secs`、`tls_mode`（`opportunistic`/`mandatory`/`disabled`）、可选 `tls_cert_pem`、`tls_key_pem`、`clear_tls`。证书/私钥只写不回显，保存后自动同步 Postfix 与 Rust 收信服务。

### `PUT /api/admin/control/seo-push`

请求体与 `PUT /api/admin/seo/push-config` 相同（见 `SeoPushUpdatePayload` / 后台 SEO 页面）。敏感 Token 不会在响应中回显。

### `PUT /api/admin/control/sync-targets/{id}`

请求体为 `TargetPayload` 的可选字段，例如仅启停：

```json
{"enabled": false}
```

## 5. 运维动作 `/api/admin/control/actions/{action}`

统一请求体为 JSON（无参数传 `{}`），可用 `limit`、`stale_hours` 控制有界批处理大小。返回 `{action,message,data}`。

| action | 作用 / `data` |
| --- | --- |
| `cache.clear` | 清空当前 API 进程内存缓存，`{"cleared":true}` |
| `articles.publish_due` | 立即扫描并发布到期定时文章，`{"published":n}` |
| `jobs.run_once` | 立即执行一轮持久化通知/内容同步任务及到期邮件重试，`{"jobs_processed":n,"emails_retried":n}` |
| `emails.retry_due` | 立即重试到期失败/outbox 邮件；`limit` 1–100（默认 20），`{"attempted":n,"limit":n}` |
| `media.cleanup_orphans` | 清理未被文章/用户/设置引用的媒体记录与文件，返回 `{"deleted_count":n,"freed_bytes":n}` |
| `mailboxes.assign_missing` | 为当前没有邮箱的所有既有用户按后台默认域名补发邮箱（幂等；已有邮箱用户跳过），返回 `assigned`、`skipped`、`domain`、`items` |
| `mta.resync` | 唤醒收信监督任务重新读取数据库配置、同步运行时文件与 Postfix，`{"notified":true}` |
| `backup.offsite.run` | 立即执行一次异地备份上传（需配置 `BACKUP_REMOTE_URL`）；未配置返回 `400`，成功返回 `url`、`bytes`、`exported_at` |
| `seo.index_check_batch` | 批量复检文章收录；`limit` 1–100，`stale_hours` 0–8760（默认取后台配置），`{"checked":n,"stale_hours":h,"limit":n}`；未配置 Google/Bing 凭证时返回 `checked:0` |

未知动作返回 `400` 并列出支持的动作。批量动作都有上限，不会一次扫描整库；正在运行中的队列 worker 仍会按自身调度周期工作。

## 6. 全功能 REST 接口索引

`GET /api/admin/control/overview` 的 `data.endpoints` 会列出全部下游管理接口（分组、方法、路径、描述），当前包括：

- 内容：文章 CRUD/回收站/历史版本、分类、标签、媒体库、时间线；
- 互动：评论审核/删除；
- 账号：用户、角色、权限；
- 站点：`/api/admin/settings` 与各类功能开关；
- 邮件：邮箱目录、分配策略、收信网关、任意邮箱收件箱、发件箱、订阅者；
- SEO：推送配置/日志/手动推送、文章收录状态/单篇与批量复检；
- 分发：微信公众号/Webhook 同步目标、同步日志、手动重试/同步；
- 运维：备份导出/合并导入/异地备份、审计日志、仪表盘统计。

内容 CRUD 等资源型操作请直接使用索引中对应 REST 接口；全局开关、跨模块配置和运维动作使用本页的 `/api/admin/control/*`。所有 `/api/admin/*` 成功写操作都会在审计日志记录操作者、方法路径、资源、IP、状态码。

## 7. 状态码

| 状态码 | 场景 |
| --- | --- |
| `200` | 成功（响应包装内 `code=200`） |
| `400` | 字段校验失败、未知动作、未配置所需外部服务 |
| `401` | 未登录或 Token 无效/过期 |
| `403` | 缺少权限，或对应功能开关已关闭 |
| `404` | 资源不存在（如不存在的同步目标）或 RSS/sitemap 被关闭 |
| `503` | 站点处于维护模式（公开 API/公开 SSR 页面） |

> 管理员 Token 具备站点完全控制能力，请只在受信网络/自动化系统中保存，并通过 HTTPS 反向代理或 VPN 访问后台 API。
