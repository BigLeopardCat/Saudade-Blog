<div align="center">

# Saudade Blog

[English](README.md) · **简体中文**

[![构建与检查](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml/badge.svg?branch=main)](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml)
[![最新发行版](https://img.shields.io/github/v/release/BigLeopardCat/Saudade-Blog?label=release&color=2563EB)](https://github.com/BigLeopardCat/Saudade-Blog/releases/latest)
[![Rust 1.92+](https://img.shields.io/badge/Rust-1.92%2B-CE422B?style=flat&logo=rust&logoColor=white)](Cargo.toml)
[![代码许可: GPL-2.0-or-later](https://img.shields.io/badge/code-GPL--2.0%2B-64748B?style=flat)](LICENSE)

[![在线演示](https://img.shields.io/badge/-%E5%9C%A8%E7%BA%BF%E6%BC%94%E7%A4%BA-7C3AED?style=for-the-badge)](https://saudade.site/)
[![项目文档](https://img.shields.io/badge/-%E9%A1%B9%E7%9B%AE%E6%96%87%E6%A1%A3-4F46E5?style=for-the-badge)](docs/README.md)
[![工程案例](https://img.shields.io/badge/-%E5%B7%A5%E7%A8%8B%E6%A1%88%E4%BE%8B-475569?style=for-the-badge)](docs/engineering-cases.md)

</div>

可独立部署的个人博客与内容管理应用，覆盖写作发布、阅读检索、图库和站内互动；可选接入 Agent 协作与 AI 生图。

后端使用 **Rust / Axum / SeaORM / PostgreSQL**，前端使用 **React / TypeScript / Vite**。业务数据、权限和事务由博客管理，模型执行由独立的 [Saudade Blog Agent](https://github.com/BigLeopardCat/saudade-blog-agent) 提供。

在线站点展示实际部署；后台管理和协作编辑需要管理员身份。

公开页面与对话框支持中英文界面切换，记住用户选择并同步其他标签页；文章、分类名称和用户内容保留原文。后台管理尚未完整翻译。

## 界面预览

### 博客首页

![Saudade 博客首页：导航、文章入口与看板娘](docs/assets/readme/blog-home-zh-CN.jpg)

浏览文章、分类和标签，通过搜索查找内容；左下角的泠月喵提供对话入口。

### 看板娘对话框

![泠月喵对话框：会话工具栏、快捷提问与消息输入](docs/assets/readme/lingyue-chat-zh-CN.jpg)

从快捷入口认识博客、查找文章或一起读文，也可直接输入问题。登录后可按权限使用写作协作和管理操作，需要确认的写入会先展示方案。

图片为 [saudade.site](https://saudade.site/) 公开界面的实际截图；界面可切换中英文，文章内容保留原文。更多操作见[使用教程](docs/wiki/Home.md)。

## 从这里开始

| 我想做什么 | 入口 |
| --- | --- |
| 阅读、写作、用图库或和看板娘对话 | [使用指南](docs/user-guide.md) · [任务教程](docs/wiki/Home.md) |
| 安装或维护站点 | [部署入口](deploy/README.md) · [配置](docs/configuration.md) · [兼容与升级](docs/compatibility-and-upgrades.md) |
| 看懂系统或改代码 | [系统架构](docs/architecture.md) · [代码导读](docs/code-reading.md) · [贡献指南](CONTRIBUTING.md) |

核心博客可独立部署。Agent、AI 审核、生图、R2 和 IoT 按需要接入。[可选能力](docs/architecture.md#可选能力)

### v2 统一 `/api/v1/*` 契约与 Agent 协同

博客后端作为统一的 **Rust BFF** 为 [Saudade Blog Agent v2](https://github.com/BigLeopardCat/saudade-blog-agent) 提供标准化接口面（契约见 [v2-api-contract.md](docs/v2-api-contract.md)）：

- **统一信封与聚合读取**：`/api/v1/public/{articles,site-overview}`、`/api/v1/me/*`、`/api/v1/admin/*`，单跳返回结构化卡片数据与 Markdown 目录。
- **标准 HTTP 幂等写与事务通知**：基于数据库迁移 [0042_api_idempotency.sql](scripts/migration/pg/0042_api_idempotency.sql) 与 `Idempotency-Key` 保护所有写操作；公告发布/删除、审核裁决与账号管理复用同一事务链路同步派发站内通知与弹窗提醒，并由真库 PostgreSQL 集成测试覆盖。
- **精简 SSE 代理与 RAG Webhook**：`/api/v1/chat/stream` 与 `/api/v1/chat/approval` 直接透传 LangGraph v2 原生流式与三级 HITL 事件；文章新建、更新、删除与上架/下架同步推送 HMAC-SHA256 签名事件至 Agent 触发增量 RAG 刷新。
- **前端统一组件栈**：统一收敛至 Ant Design（已移除混用的 MUI/Emotion/Roboto 与冗余 `lodash`/`@ant-design/charts` 依赖），并优化全局滚动渲染与分块体积。

## 安装与发布验证

从 [最新发行版](https://github.com/BigLeopardCat/Saudade-Blog/releases/latest) 获取 Linux amd64 容器归档或原生安装包。按[预构建安装指南](deploy/prebuilt.md)校验 SHA256SUMS，再按 manifest 固定的版本安装。容器安装需要 Docker Engine 与 Docker Compose 2.30+。

默认安装核心博客并绑定回环地址。公开域名、TLS、首个管理员及可选 Agent 按[容器指南](deploy/docker/README.md)配置。现有 systemd 实例按[部署和升级指南](docs/deployment-and-ops.md)操作。

[公开 PR 检查](https://github.com/BigLeopardCat/Saudade-Blog/actions) 验证 Rust、临时 PostgreSQL、前端类型与组件、Playwright 浏览器，以及容器安装、备份恢复与失败回退。仅博客安装和启用 Agent 的组合分别验证，不依赖维护者服务器或私有密钥。浏览器测试使用真实组件和合成接口数据；隔离验收不等于真实流量表现或所有线上操作已经完成。

配套 Agent 的模型任务通过率、缓存与时延见 [Agent 发布证据](https://github.com/BigLeopardCat/saudade-blog-agent/releases)；这些指标不代替博客自身的功能与部署验收。

## 开发起步

需要 Rust 1.92+、Node 24.22.1（见 `.node-version`）和 PostgreSQL 16。

```sh
git clone https://github.com/BigLeopardCat/Saudade-Blog.git
cd Saudade-Blog
cp .env.example .env
```

创建开发数据库与应用角色，按[开发指南](CONTRIBUTING.md)应用 PostgreSQL 基线及编号迁移。填写 `DATABASE_URL`、随机 `JWT_SECRET` 和本站地址，再启动：

```sh
cargo run
```

另开终端运行前端：

```sh
cd frontend
npm ci
npm run fetch:widget
npm run vendor:live2d
npm run dev
```

看板娘源码在 Agent 仓库；本仓通过 `frontend/widget.lock.json` 固定提交与子树哈希。组件下载先于 Live2D vendor 准备，构建缺失资源时应失败。

## 文档

- **使用与配置：** [使用指南](docs/user-guide.md) · [Wiki 教程](https://github.com/BigLeopardCat/Saudade-Blog/wiki) · [配置](docs/configuration.md)
- **开发与排障：** [文档索引](docs/README.md) · [代码导读](docs/code-reading.md) · [排障](docs/troubleshooting.md)
- **英文与案例：** [English guide](docs/en/README.md) · [中文工程案例](docs/engineering-cases.md) · [English cases](docs/en/engineering-cases.md)

界面、接口、配置与运维说明随源码维护；Wiki 按写作、图库、安装与恢复组织教程，
[源稿](docs/wiki/Home.md)随 PR 评审。截图使用合成数据，不包含真实账号、私信与密钥。

## 贡献与许可

提交采用 `type(scope): 中文说明`，完整检查见 [CONTRIBUTING.md](CONTRIBUTING.md)。后续方向见 [ROADMAP.md](ROADMAP.md)，用户可见变化见 [CHANGELOG.md](CHANGELOG.md)，安全问题见 [SECURITY.md](SECURITY.md)。

博客代码按 [GPL-2.0-or-later](LICENSE) 分发，来源与第三方声明见 [THIRD-PARTY.md](THIRD-PARTY.md)。Agent 聊天组件代码使用 MIT，角色及美术资源另有许可，见 [Agent 资源许可](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/frontend/ASSETS-LICENSE.md)。
