# Hhzx Blog

一款可自托管的个人博客与邮件系统：写文章、做 SEO、发邮件、同步公众号，也可以通过 AI 写作 API 让 DeepSeek Harness 直接投稿。

[在线体验](https://www.hhzx.top) · [完整功能说明](docs/DETAILS.md) · [AI 写作 API](docs/AI_WRITING_API.md) · [控制 API](docs/CONTROL_API.md)

![Hhzx Blog 首页](docs/screenshots/home.png)

## 功能

- **写作与发布**：Markdown 分屏编辑、自动保存、版本历史、草稿预览、定时发布、回收站、SEO 字段、封面与标签。
- **阅读与互动**：统一 SSR 与真实 404、全文搜索、归档/时间线/作者页、相关文章、评论审核与验证码、点赞、RSS、sitemap。
- **媒体与统计**：图片压缩、缩略图与响应式变体、媒体库、阅读量与 14 天趋势、操作审计。
- **邮件系统**：纯 Rust 收发信，支持 ESMTP（25）、STARTTLS、SMTP Submission（465/587）、IMAP（993/143）、站内邮箱自动分配、富文本写信、附件与收发诊断。
- **内容分发**：微信公众号草稿同步与素材管理（无封面可自动生成 900×383 封面）、通用 Webhook、IndexNow / 百度自动推送。
- **AI 写作 API**：后台「API 管理」创建、停用令牌，让 DeepSeek Harness 或任意 Agent 创建草稿、更新、发布文章。
- **运维与安全**：RBAC 权限、JWT、限流、维护模式、备份导入导出与异地备份、Prometheus 指标、配置热更新。

## 技术栈

- 后端：Rust 1.94+、Axum 0.8、SeaORM 2，SQLite / MySQL
- 前端：Vue 3、Vite、Naive UI、Pinia
- 部署：Docker Compose（MySQL + API + Nginx），也可本地 SQLite 零配置运行

## 快速开始

### 本地开发

要求：Rust 1.94+、Node.js 20.19+。

```bash
cd api
cp .env.example .env   # 设置 JWT_SECRET；DATABASE_URL 可用 sqlite://hhzx_dev.db?mode=rwc
cargo run
```

另开终端启动前端：

```bash
cd ui
npm install
npm run dev
```

打开 `http://localhost:5173/setup` 完成首次安装。

### Docker Compose

```bash
cp .env.example .env   # 至少填写 MYSQL_ROOT_PASSWORD、MYSQL_PASSWORD、JWT_SECRET、PUBLIC_URL
docker compose up -d --build
```

启动后访问 `http://localhost:8080/setup` 完成首次安装。

## 文档

- [完整功能说明与更新记录](docs/DETAILS.md)
- [AI 写作 API：DeepSeek Harness 投稿](docs/AI_WRITING_API.md)
- [统一控制 API](docs/CONTROL_API.md)
- [环境变量示例](.env.example)

## License

[MIT](LICENSE)
