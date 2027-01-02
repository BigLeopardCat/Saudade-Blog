<div align="center">

# Saudade Blog

**一款面向单机长期运行的开源个人博客与内容平台**

Rust Edition 2024 + React 18 + PostgreSQL 16 · 可选联动 LangGraph Agent 与 OAuth 2.1 MCP

[English](README.md) · **简体中文**

[![构建与部署](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml/badge.svg?branch=main)](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml)
[![Rust 2024](https://img.shields.io/badge/Rust-Edition_2024-CE422B?style=flat&logo=rust&logoColor=white)](Cargo.toml)
[![React 18 · Vite 8](https://img.shields.io/badge/React_18-Vite_8-61DAFB?style=flat&logo=react&logoColor=0f172a)](frontend/package.json)
[![PostgreSQL 16](https://img.shields.io/badge/PostgreSQL-16-4169E1?style=flat&logo=postgresql&logoColor=white)](docs/architecture.md)
[![License: GPL-2.0+](https://img.shields.io/badge/License-GPL--2.0%2B-64748B?style=flat)](LICENSE)

[在线演示](https://saudade.site/) · [快速安装](#快速开始) · [架构概览](#系统架构) · [文档导航](docs/README.md) · [工程案例](docs/engineering-cases.md) · [配套 Agent](https://github.com/BigLeopardCat/saudade-blog-agent)

</div>

---

## 界面预览

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/readme/blog-home-zh-CN.jpg" alt="Saudade 博客首页" />
      <br />
      <sub><b>博客首页</b> · 大封面文章卡片、二级彩色标签、全域检索与 Live2D 看板娘</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/readme/lingyue-chat-zh-CN.jpg" alt="可选 AI 助手与 RAG 溯源引用" />
      <br />
      <sub><b>可选 AI 助手</b> · 实时工具执行步骤、单轨 HNSW RAG 回答与可点击来源引用胶囊</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/readme/article-mermaid.jpg" alt="文章详情页与沉浸阅读模式" />
      <br />
      <sub><b>长文排版与沉浸阅读</b> · 完整标题呈现、内容概述、目录导航、一键沉浸阅读与交互式 Mermaid 图表</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/readme/community-board.jpg" alt="河灯留言板" />
      <br />
      <sub><b>河灯留言板</b> · 沉浸夜湖河灯交互，搭配说说动态、评论回复与渔帆暗涌式钓鱼玩法</sub>
    </td>
  </tr>
</table>

> 截图采自生产站点 [saudade.site](https://saudade.site/)。核心博客可**零 AI 依赖独立运行**；Agent、R2 图床、AI 审核、生图、DBOS 定时任务与 IoT 设备均为按需开关。

---

## 核心亮点

- **沉浸阅读与现代写作**：Markdown 版本化草稿/发布、封面焦点裁剪与文字叠加、分类/二级标签选色盘、一键沉浸阅读模式，以及原生支持拖拽/缩放/全屏的 Mermaid 图表画布。
- **动态 SEO / GEO 与极速首屏**：站点标题、简介与署名统一存于 PostgreSQL `web_info`，由 Rust 请求期动态注入 `index.html`、`/rss.xml`、`/llms.txt` 与 `/article/{id}.md`（后台保存即时生效，无需重编前端）；后端提供 `/api/public/*` 弱 ETag 缓存，前端经 `React.lazy` 与 Vite 8 Rolldown 稳定分包将首页入口压至 **71.6 kB**。
- **全域毫秒检索与图库治理**：内置 PostgreSQL 16 `pg_trgm` GIN + 复合索引，覆盖全站聚合搜索、个人中心消息搜索与后台 12 域统一搜索；图库支持本地存储或可选 Cloudflare R2、多级相册目录与引用栅栏防误删。
- **社区互动与站内闭环**：文章评论（支持管理员直复与评论锚点防偏移）、河灯留言板、说说动态、Markdown 公告弹窗、读者个人中心（通知/信箱/收藏/额度）与休闲钓鱼小游戏。
- **生产级安全与原子交付**：统一 `/api/v1/*` 契约 + `Idempotency-Key` 幂等中间件、按域隔离的内部签名密钥、可信代理 IP 校验、Nginx 边缘限速与低交互蜜罐/`fail2ban` 自动封禁、表单隐形蜜罐静默丢弃与 `/api/v1/internal/*` 公网 `404` 隔离；CI 覆盖 Rust 2024 严格 Clippy、真 PG16 集成测试、3 分片 Playwright E2E、跨仓 8 项契约演练，以及原子软链/双二进制自动回滚发布。

---

## 系统架构

博客宿主独占全部业务数据、账号权限与数据库事务；可选的 [Saudade Blog Agent](https://github.com/BigLeopardCat/saudade-blog-agent) 仅通过受控 `/api/v1/*` 与短寿命委托令牌接入。

```mermaid
flowchart LR
    UI["React 18 + Ant Design"] --> Nginx["Nginx · TLS · 边缘限速"]
    Nginx --> Rust["Rust 2024 / Axum 宿主网关"]
    Rust <--> PG[("PostgreSQL 16")]
    Rust --> Media["本地图库 / 可选 R2"]
    Rust <-->|"HMAC 断言 + 分域委托"| Agent["可选 LangGraph Agent"]
    Agent <-->|"Outbox 增量事件"| PG
```

| 仓库 | 核心职责 | 技术栈 |
| :--- | :--- | :--- |
| **`Saudade-Blog`**（本仓） | 业务数据、鉴权与 RBAC、`/api/v1/*` BFF、动态 SEO/GEO、Web 前端、发布与回滚 | Rust 2024 · Axum · SeaORM · React 18 · Vite 8 |
| **[`saudade-blog-agent`](https://github.com/BigLeopardCat/saudade-blog-agent)**（可选） | LangGraph 异步 Run 运行时、单轨 Hybrid RAG、OAuth 2.1 MCP Server、DBOS 调度、Live2D 挂件 | Python 3.12 · FastAPI · LangGraph · `pgvector` · MCP |

---

## 目录结构

```text
Saudade-Blog/
├── src/
│   ├── routes/v1/          # 统一 /api/v1/* 业务、搜索、Run 代理与 Outbox 接口
│   ├── auth_jwt/           # JWT/HttpOnly 鉴权与分作用域委托白名单
│   └── entity/             # SeaORM 实体与数据库模型
├── frontend/
│   ├── src/                # React 18 + TypeScript 源码（按路由与重组件懒加载）
│   ├── tests/              # 60 组契约测试 + 50 组 Vitest 单测 + Playwright E2E
│   └── widget.lock.json    # 看板娘挂件跨仓版本与子树哈希锁
├── scripts/
│   ├── migration/pg/       # PostgreSQL 16 编号迁移（含 0054 搜索索引、0055 聊天偏好表）
│   ├── deploy/             # R2 产物打包与原子软链/二进制回滚发布脚本
│   └── dev/verify.sh       # 本地统一校验入口（前端 / 迁移 / Rust）
├── deploy/                 # Docker Compose 一键安装、Nginx 模板与 systemd 隔离配置
└── docs/                   # 架构、ADR、Runbooks、OpenAPI 规格与 Wiki 教程
```

---

## 快速开始

### 方式一：Docker 一键部署（推荐）

需要 Linux、Git、Docker Engine 与 Docker Compose 2.30+：

```sh
git clone --branch main https://github.com/BigLeopardCat/Saudade-Blog.git
cd Saudade-Blog
bash deploy/install.sh --site-url http://localhost:8080
```

> 默认绑定 `127.0.0.1:8080`；如需同时启用 Agent、DBOS 定时任务或容器 TLS，详见 [Docker 部署文档](deploy/docker/README.md) 与 [预构建安装指南](deploy/prebuilt.md)。

### 方式二：本地源码开发

环境要求：**Rust 1.100+（Edition 2024）**、Node（见 [.node-version](.node-version)）与 **PostgreSQL 16**：

```sh
# 1. 克隆并准备环境变量
git clone https://github.com/BigLeopardCat/Saudade-Blog.git
cd Saudade-Blog
cp .env.example .env
# 在 .env 配置 DATABASE_URL、随机 JWT_SECRET 与 SITE_URL，并按 CONTRIBUTING.md 执行 PG 迁移

# 2. 启动 Rust 后端
cargo run

# 3. 另开终端拉取固定版本的看板娘组件并启动前端
cd frontend
npm ci
npm run fetch:widget
npm run vendor:live2d
npm run dev
```

<details>
<summary><b>查看本地质量校验与跨仓契约门禁说明</b></summary>

```sh
# 统一本地校验（支持 --frontend / --migrations / --rust / --all）
./scripts/dev/verify.sh --frontend
```

- **统一契约真源**：完整路由与规范见 [docs/v2-api-contract.md](docs/v2-api-contract.md)、[docs/openapi.yaml](docs/openapi.yaml) 与 [docs/route-inventory.txt](docs/route-inventory.txt)。
- **跨仓 E2E 门禁**：CI 在临时 PostgreSQL 16 中联动主站与 Agent，端到端验证聊天落库、HITL 审批/拒绝、RBAC、幂等重放与 409 冲突、并发背压、RAG Webhook、文章起草编辑与图库引用保护。

</details>

---

## 文档导航

| 我想了解 | 推荐入口 |
| :--- | :--- |
| 日常写作、图库、互动与后台功能 | [使用指南](docs/user-guide.md) · [Wiki 场景教程](docs/wiki/Home.md) |
| 安装、配置、备份恢复与故障排查 | [部署入口](deploy/README.md) · [配置导航](docs/configuration.md) · [运维 Runbooks](docs/runbooks/README.md) · [排障](docs/troubleshooting.md) |
| 系统架构、安全边界与接口契约 | [系统架构](docs/architecture.md) · [安全边界](docs/security-boundary.md) · [v2 接口契约](docs/v2-api-contract.md) · [架构决策 ADR](docs/adr/README.md) |
| 代码导读、测试规范与参与贡献 | [代码导读](docs/code-reading.md) · [前端测试](docs/frontend-testing.md) · [CONTRIBUTING](CONTRIBUTING.md) · [CHANGELOG](CHANGELOG.md) |

---

## 开源许可

博客代码遵循 [GPL-2.0-or-later](LICENSE) 许可，第三方声明见 [THIRD-PARTY.md](THIRD-PARTY.md)。可选看板娘组件代码采用 MIT 许可，角色美术资源许可详见 [Agent 资源许可](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/frontend/ASSETS-LICENSE.md)。
