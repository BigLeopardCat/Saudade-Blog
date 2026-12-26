# 博客宿主架构决策记录（ADR）

本目录记录 `Saudade-Blog`（Rust/Axum 后端 + React 前端 + Nginx 边缘层）的核心长期架构取舍。Agent 侧决策（ADR-0038 ~ ADR-0044）维护于 `saudade-blog-agent` 的 [docs/adr/README.md](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/adr/README.md)。

| 编号 | 决策主题 | 状态 |
| :--- | :--- | :--- |
| [ADR-0001](adr-0001-unified-v1-api-and-single-entry-authz.md) | 统一 `/api/v1/*` 契约、单入口 RBAC 校权与按用途隔离密钥 | **已采纳并全量落地** |
| [ADR-0002](adr-0002-dynamic-seo-and-public-etag-cache.md) | 数据库单源动态 HTML/SEO 注入与 `/api/public/*` 弱 ETag 缓存 | **已采纳并全量落地** |
| [ADR-0003](adr-0003-edge-rate-limiting-and-trusted-proxy-boundary.md) | 边缘限速、可信代理 IP 收敛与分级资源边界 | **已采纳并全量落地** |
