# 仓库协作规则（v2 双仓联动主线）

本文件供人类开发者与各 AI 编码助手共享。v2 后端重构目标与接口规范见 [docs/v2-backend-plan.md](docs/v2-backend-plan.md) 和 [ROADMAP.md](ROADMAP.md)。

## 1. v2 后端核心纪律

- **统一 `/api/v1/` 资源接口**：网页前端与 Agent 共用同一套清晰 REST API（`/api/v1/public/*`、`/api/v1/me/*`、`/api/v1/admin/*`、`/api/v1/internal/*`），严禁新增 Agent 专供的平行读接口或 `*-actions/prepare` 两阶段路由。
- **聚合读减少 N+1 往返**：文章列表与搜索默认一次返回分类、标签、浏览/点赞/收藏统计与简短摘要。
- **标准幂等与安全边界**：写操作统一通过通用 `Idempotency-Key` 中间件 + RBAC 鉴权 + 乐观锁保障安全，替代碎片化的定制事务路由。
- **事件驱动 RAG 同步**：文章变更后异步推送轻量 Webhook 给 Agent 增量重建索引，不再全表跑 `sha256` 导出。
- **状态单一真源**：Rust 仅保存业务数据与展示用聊天记录（`conversation` / `chat_message`），不复制 Agent 执行态与 HITL 挂起态（单一归属 LangGraph `PostgresSaver`）。
- 改代码、切分支或发布前，核对仓库根、当前分支、本地改动及相关工作树；优先从更新后的 `origin/main` 开展工作，只暂存本任务文件并核对远端更新。

## 2. 代码质量与验证环境

- Rust 新代码遵循 `cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings`，使用标准 HTTP 状态码与统一响应结构。
- **生产服务器资源保护**：维护机同时是生产服务器，严禁在本机跑 `vite build`、`cargo build --release`、`cargo clean` 或全量 Rust 编译/测试；本地仅做有界定向检查，完整编译和测试交给 CI。
- 开发工作树不是生产发布目录；凭据留在私有运行配置，严禁入 Git。

## 3. 分支与跨仓协作

- `v0.3-prod-frozen` 为线上冻结基线；v2 改造统一基于 `v2` 分支推进，与 `saudade-blog-agent` 的 `v2` 分支保持契约联动。
- 功能分支合并后立即删除，临时 `git worktree` 交付即清。
