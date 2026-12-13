<div align="center">

# Saudade Blog

[English](README.md) · **简体中文**

[![构建与检查](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml/badge.svg?branch=main)](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml)
[![最新发行版](https://img.shields.io/github/v/release/BigLeopardCat/Saudade-Blog?label=release&color=2563EB)](https://github.com/BigLeopardCat/Saudade-Blog/releases/latest)
[![Rust 1.92+](https://img.shields.io/badge/Rust-1.92%2B-CE422B?style=flat&logo=rust&logoColor=white)](Cargo.toml)
[![React 19 + Vite](https://img.shields.io/badge/React_19-Vite-61DAFB?style=flat&logo=react&logoColor=111827)](frontend/package.json)
[![代码许可: GPL-2.0-or-later](https://img.shields.io/badge/code-GPL--2.0%2B-64748B?style=flat)](LICENSE)

[![在线演示](https://img.shields.io/badge/-%E5%9C%A8%E7%BA%BF%E6%BC%94%E7%A4%BA-7C3AED?style=for-the-badge)](https://saudade.site/)
[![项目文档](https://img.shields.io/badge/-%E9%A1%B9%E7%9B%AE%E6%96%87%E6%A1%A3-4F46E5?style=for-the-badge)](docs/README.md)
[![Wiki 教程](https://img.shields.io/badge/-Wiki_%E6%95%99%E7%A8%8B-0D9488?style=for-the-badge)](https://github.com/BigLeopardCat/Saudade-Blog/wiki)
[![工程案例](https://img.shields.io/badge/-%E5%B7%A5%E7%A8%8B%E6%A1%88%E4%BE%8B-475569?style=for-the-badge)](docs/engineering-cases.md)

</div>

面向单机长期稳定运行的开源个人博客与内容管理平台，覆盖版本化写作发布、动态 SEO/GEO 索引、图床相册管理、站内互动，并可选接入 **LangGraph v2** 智能助手与 DBOS 后台巡检。

后端采用 **Rust / Axum / SeaORM / PostgreSQL**，前端采用 **React / TypeScript / Vite / Ant Design**。业务数据、账号权限与数据库事务完全归属博客宿主；模型推理、Hybrid RAG 检索、定时巡检与 Live2D 看板娘组件由独立仓库 [Saudade Blog Agent](https://github.com/BigLeopardCat/saudade-blog-agent) 提供。

> **开源配置隔离**：站点文案（`VITE_SITE_*`、`SITE_*`）、域名与密钥均在构建或部署期通过环境变量注入，源码零个人硬编码；任意 Fork 与 PR CI 均以中立开源默认配置干净构建。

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
| **写作与分类体系** | Markdown 编辑器、草稿/发布版本保护、封面焦点裁剪、分类及主/子二级标签 |
| **动态 SEO 与 GEO** | 直连 PostgreSQL 动态生成 `/rss.xml`、`/llms.txt` 索引与 `/article/{id}.md` 原文；内置 Schema.org JSON-LD（`WebSite` / `Blog` / `BlogPosting`）、Open Graph 与动态 `robots.txt` |
| **图床与相册管理** | 本地持久化存储或可选 Cloudflare R2、多级相册目录、引用栅栏防误删、两阶段审阅 AI 生图 |
| **阅读与社区互动** | 站内检索、文章评论、河灯留言板、全站公告、读者账号、站内通知与私信 |
| **可选 Agent v2 协同** | 统一 `/api/v1/*` BFF、分作用域委托令牌（`Scope::Tools` / `Scope::Background`）、三级 HITL SSE 代理、HMAC RAG 增量同步与 DBOS 定时任务面板 |
| **运维与交付保障** | 固定源码 CI 构建、预构建 Docker/原生包、独立最小权限服务账号、标准 `Idempotency-Key` 幂等与备份恢复演练 |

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
- **精简 SSE 与 RAG Webhook**：`/api/v1/chat/{stream,approval}` 直接透传 LangGraph v2 原生流式与三级 HITL 事件；公开文章变更实时推送 HMAC-SHA256 签名事件触发 Agent 增量索引刷新。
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

环境要求：**Rust 1.92+**、Node（见 [.node-version](.node-version)）和 **PostgreSQL 16**：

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
