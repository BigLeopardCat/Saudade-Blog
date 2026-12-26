# Saudade-Blog v2 后端联动重构方案

> **状态**：**已全量落地（Expand 阶段收官）**——网页前端与 Agent 运行时对 `/api/protect*` 的业务接口调用均已归零（仅保留 2 处历史下载静态路径前缀）；现行接口真源见 [v2-api-contract.md](v2-api-contract.md) 与 [route-inventory.txt](route-inventory.txt)。

本方案与 `saudade-blog-agent` 的 [ADR-0040](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/adr/adr-0040-v2-architecture.md) / [ADR-0041](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/adr/adr-0041-v2.1-runtime-convergence.md) 配套执行，核心目标是消除“网页一套、Agent 一套”的双份维护负担，让博客后端成为清晰、标准的单一数据与业务真源。

## 1. 统一 `/api/v1/` 路由规范

| 前缀 | 受众与鉴权 | 核心资源 |
| :--- | :--- | :--- |
| `/api/v1/public/*` | 公开只读 | 聚合文章列表/搜索（含分类、标签、统计、摘要）、单篇正文、站点概览（公告/说说/留言/分类标签/关于） |
| `/api/v1/me/*` | 已登录用户（JWT / 短期断言） | 收藏、收件箱（通知/站内信）、我的留言 |
| `/api/v1/admin/*` | 管理员（RBAC 强校验） | 站点概览统计、文章管理、评论/留言审核、分类标签、公告、待办、账号管理 |
| `/api/v1/internal/*` | 内网服务间（独立签名） | RAG 增量同步回调 / 游标导出、后台委托任务通知投递 |

## 2. 核心瘦身改动

1. **统一 `Idempotency-Key` 幂等中间件**：以通用幂等表 + 业务权限与版本号校验，替代 10 组 `*-actions/prepare` 专供接口。
2. **事件驱动 RAG 同步**：文章发布/更新/下架/删除后异步通知 Agent 按单篇增量更新索引，废除全表 `sha256` 导出。
3. **精简聊天代理与表结构**：Rust 负责鉴权、短期断言签发、限流、SSE 转发与展示用消息存储；执行态与 HITL 审批挂起态单一收归 Agent 的 LangGraph `PostgresSaver`。
4. **标准 HTTP 语义**：统一错误状态码与 JSON 载荷，清理 `/api/protect/` 与 `/api/protected/` 历史命名分裂。
