<div align="center">

# Saudade Blog

[English](README.md) · **简体中文**

[![构建与检查](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml/badge.svg?branch=main)](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml)
[![Rust 1.100+ / React 18](https://img.shields.io/badge/Rust_1.100%2B-React_18-CE422B?style=flat&logo=rust&logoColor=white)](Cargo.toml)
[![代码许可: GPL-2.0+](https://img.shields.io/badge/license-GPL--2.0%2B-64748B?style=flat)](LICENSE)

[在线演示](https://saudade.site/) · [项目文档](docs/README.md) · [工程案例](docs/engineering-cases.md) · [Wiki 教程](https://github.com/BigLeopardCat/Saudade-Blog/wiki)

</div>

面向单机长期稳定运行的开源个人博客与内容管理平台，覆盖版本化写作发布、数据库单源动态 SEO/GEO、公开读缓存、图床相册管理、站内互动，并可选接入 **LangGraph v2.1** 智能助手与 OAuth 2.1 MCP 运营工作流。

后端采用 **Rust / Axum / SeaORM / PostgreSQL**，前端采用 **React / TypeScript / Vite / Ant Design**。业务数据、账号权限与数据库事务完全归属博客宿主；异步 Run 运行时、Hybrid RAG、MCP Server、DBOS 定时巡检与 Live2D 看板娘组件由独立仓库 [Saudade Blog Agent](https://github.com/BigLeopardCat/saudade-blog-agent) 提供。

> **运行时单一事实源**：站点全称、简介与署名统一存于 PostgreSQL（`web_info`），请求期动态注入 `index.html`、`/rss.xml` 与 `/llms.txt`（后台保存即时生效，无需重编前端；`SITE_*` / `VITE_SITE_*` 仅作回退），源码零个人硬编码。

---

## 界面预览

### 博客首页

![Saudade 博客首页：导航、文章入口与看板娘](docs/assets/readme/blog-home-zh-CN.jpg)

浏览文章、分类和二级标签，支持全文搜索与中英文界面跨标签页同步切换；左下角的泠月喵提供对话入口。

### 看板娘对话框

![泠月喵对话框：会话工具栏、快捷提问与消息输入](docs/assets/readme/lingyue-chat-zh-CN.jpg)

游客可直接探索站点与共读文章；登录用户可查看收件箱与收藏；管理员可协作起草/润色文章、整理图库相册、审核评论留言、管理待办公告，或配置 DBOS 定时巡检提醒（高影响操作统一弹出人工确认卡）。

> 截图来自 [saudade.site](https://saudade.site/) 实际公开界面；更多分步教程见 [Wiki 教程](docs/wiki/Home.md)。

---

## 核心特性

| 领域 | 能力说明 |
| --- | --- |
| **写作与阅读体验** | Markdown 编辑器、草稿/发布版本保护、封面焦点裁剪与文字叠加、分类/二级标签选色盘、沉浸阅读模式、原生可拖拽缩放全屏 Mermaid 画布 |
| **动态 SEO 与 GEO** | 请求期由 PostgreSQL `web_info` 动态注入 `index.html` 元信息与 JSON 引导（`GET /_site/index.html`，后台修改即时生效）、规范 `Link` 响应头、`/rss.xml`、`/llms.txt`、`/article/{id}.md` 与 Schema.org JSON-LD |
| **图床与相册管理** | 本地持久化存储或可选 Cloudflare R2、多级相册目录、引用栅栏防误删、两阶段审阅 AI 生图 |
| **检索与社区互动** | PostgreSQL 16 `pg_trgm` GIN + 复合索引加速全站/个人中心/后台 12 域聚合检索、文章评论（含管理员直复）、河灯留言板、说说动态、Markdown 公告弹窗、读者账号与站内信箱 |
| **可选 Agent v2.2 协同** | 统一 `/api/v1/*` BFF、异步 `/api/v1/chat/runs*` 可续传 SSE 网关、Outbox `/api/v1/internal/events` 增量索引源、分作用域委托与 MCP 令牌签发、DBOS 定时任务面板 |
| **性能与交付保障** | **Rust Edition 2024**、`/api/public/*` 弱 ETag `304` 缓存、前端 `React.lazy` + Vite 8 Rolldown 稳定分包（`index.js 71.6 kB`）、原子软链/双二进制自动回滚发布、固定 SSH 主机指纹与 `Idempotency-Key` 幂等 |

核心博客可**零 AI 依赖独立运行**；Agent、R2 图床、AI 审核、生图、DBOS 定时任务与 IoT 设备均为按需开关。

```mermaid
flowchart LR
    Browser["React + Ant Design"] --> Proxy["nginx / TLS"]
    Proxy --> Host["Rust 宿主 BFF (/api/v1/* + SEO/GEO)"]
    Host <--> DB[("PostgreSQL")]
    Host --> Media["本地图库 / 可选 R2"]
    Host <-->|"X-Agent-Assertion + 分级委托令牌"| Agent["可选 Python Agent v2"]
    Agent <-->|"DBOS 持久化调度"| Scheduler["可选 DBOS Worker"]
```

---

## 统一 `/api/v1/*` 契约与跨仓质量门禁

博客后端为 Web 前端与 [Saudade Blog Agent v2](https://github.com/BigLeopardCat/saudade-blog-agent) 提供同一套高内聚 REST / SSE 契约（详见 [v2-api-contract.md](docs/v2-api-contract.md)）：

- **单跳聚合读**：`/api/v1/public/{articles,site-overview}`、`/api/v1/me/{inbox,activity}` 以及 `/api/v1/admin/{overview,diagnostics,reports,articles,gallery,moderation,accounts,todos,announcements}`。
- **标准幂等与引用安全**：全部写接口由 [0042_api_idempotency.sql](scripts/migration/pg/0042_api_idempotency.sql) 与 `Idempotency-Key` 去重保护，结合 RBAC、分作用域委托白名单（`src/auth_jwt/delegation/permissions.rs`）与图库引用栅栏防误删。
- **异步 Run 流式与 Outbox 事件**：`/api/v1/chat/runs*` 透传 ADR-0041 异步 Run 生命周期（`202 Accepted`、`Last-Event-ID` 续传、取消与审批恢复）并经 `/api/v1/internal/runs/{id}/settle` 终态落库；公开文章变更写入 Outbox 事件（`/api/v1/internal/events`）驱动 Agent 增量更新 `pgvector`。
- **8 项跨仓 E2E 契约门禁**：每次 CI 都在临时 PostgreSQL 16 中联动编译主站与 Agent，端到端验证聊天落库、HITL 批准/拒绝、RBAC、幂等重放与 409 冲突、并发背压、RAG Webhook、草稿创作编辑与图库引用保护。

---

## 从这里开始

| 我想做什么 | 入口 |
| --- | --- |
| 阅读、写作、管理图库或和看板娘对话 | [使用指南](docs/user-guide.md) · [Wiki 场景教程](docs/wiki/Home.md) |
| Docker 或预构建包安装站点 | [部署入口](deploy/README.md) · [预构建安装](deploy/prebuilt.md) · [配置导航](docs/configuration.md) |
| 看懂架构、契约或参与贡献 | [系统架构](docs/architecture.md) · [代码导读](docs/code-reading.md) · [贡献指南](CONTRIBUTING.md) |

---

## 本地开发起步

环境要求：**Rust 1.100+**、Node（见 [.node-version](.node-version)）和 **PostgreSQL 16**：

```sh
git clone https://github.com/BigLeopardCat/Saudade-Blog.git
cd Saudade-Blog
cp .env.example .env
```

1. 创建开发数据库与应用角色，按 [CONTRIBUTING.md](CONTRIBUTING.md) 应用 PostgreSQL 基线及编号迁移。
2. 在 `.env` 填写 `DATABASE_URL`、随机 `JWT_SECRET` 和 `SITE_URL`，启动后端：

```sh
cargo run
```

3. 另开终端拉取固定版本的看板娘挂件并启动前端：

```sh
cd frontend
npm ci
npm run fetch:widget
npm run vendor:live2d
npm run dev
```

---

## 文档与社区

- **使用与运维**：[使用指南](docs/user-guide.md) · [Wiki 教程](https://github.com/BigLeopardCat/Saudade-Blog/wiki) · [配置导航](docs/configuration.md) · [部署与运维](docs/deployment-and-ops.md) · [排障](docs/troubleshooting.md)
- **架构与开发**：[文档总索引](docs/README.md) · [v2 统一契约](docs/v2-api-contract.md) · [代码导读](docs/code-reading.md) · [中文工程案例](docs/engineering-cases.md)
- **配套 Agent**：[Saudade Blog Agent v2](https://github.com/BigLeopardCat/saudade-blog-agent) · [Agent 文档](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/README.md) · [Agent Wiki](https://github.com/BigLeopardCat/saudade-blog-agent/wiki)
- **协作规范**：[CONTRIBUTING.md](CONTRIBUTING.md) · [ROADMAP.md](ROADMAP.md) · [CHANGELOG.md](CHANGELOG.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)

提交遵循 Conventional Commits（`type(scope): 说明`，标题 `<= 60` 字符）。欢迎提交 Issue 与 Pull Request。

---

## 开源许可

博客代码按 [GPL-2.0-or-later](LICENSE) 分发，第三方依赖声明见 [THIRD-PARTY.md](THIRD-PARTY.md)。Agent 聊天组件代码遵循 MIT 许可，角色与美术资源许可见 [Agent 资源许可](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/frontend/ASSETS-LICENSE.md)。
