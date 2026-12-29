# 仓库协作规则

本文件供人类开发者与各 AI 编码助手共享。主线（`main`）后端架构与接口规范见 [docs/v2-backend-plan.md](docs/v2-backend-plan.md) 和 [ROADMAP.md](ROADMAP.md)。

## 1. 后端核心纪律

- **统一 `/api/v1/` 资源接口**：网页前端与 Agent 已全量切换至 `/api/v1/*`（`/api/v1/public/*`、`/api/v1/me/*`、`/api/v1/admin/*`、`/api/v1/chat/*`、`/api/v1/internal/*`），严禁新增 `/api/protect*` 旧轨或平行读接口；路由真源见 [docs/route-inventory.txt](docs/route-inventory.txt) 与 [docs/v2-api-contract.md](docs/v2-api-contract.md)。
- **聚合读减少 N+1 往返**：文章列表与搜索默认一次返回分类、标签、浏览/点赞/收藏统计与简短摘要。
- **标准幂等与安全边界**：写操作统一通过通用 `Idempotency-Key` 中间件 + RBAC 鉴权 + 乐观锁保障安全；跨域内部签名密钥（`AGENT_ASSERTION_SECRET`、`RUN_SETTLE_SECRET`、`RAG_WEBHOOK_SECRET`、`MCP_MINT_SECRET`、`INTERNAL_MESSAGE_SECRET`）按域隔离并附时间戳防重放。
- **事件驱动 RAG 同步**：文章变更后经 `domain_event` Outbox 与轻量 HMAC Webhook 通知 Agent 增量重建索引，不再全表跑 `sha256` 导出。
- **状态单一真源**：Rust 仅保存业务数据、额度结算与展示用聊天记录，不复制 Agent 执行态与 HITL 挂起态（单一归属 LangGraph `PostgresSaver` 与 Runs API）。
- 改代码、切分支或发布前，核对仓库根、当前分支、本地改动及相关工作树；优先从更新后的 `origin/main` 开展工作，只暂存本任务文件并核对远端更新。

## 2. 代码质量与验证环境

- **统一本地校验入口**：提交前按改动面运行 `./scripts/dev/verify.sh --frontend` / `--migrations` / `--rust`（或 `--all`）；脚本内置磁盘余量保护与 Rust `--release` 约束。
- Rust 新代码遵循 `cargo fmt --check` 与 `cargo clippy --lib --bins --release -- -D warnings`，使用标准 HTTP 状态码与统一响应结构。
- **生产服务器资源保护**：维护机同时是生产服务器，严禁在本机跑 `target/debug` 全量编译或 `cargo clean`；本地仅做有界定向检查，完整编译、跨仓契约与浏览器测试交给 CI（`.github/workflows/deploy.yml`）。
- 开发工作树不是生产发布目录；凭据与内部运维拓扑留在私有运行配置，严禁入 Git。

## 3. 分支与跨仓协作

- `main` 即生产主线，与 `saudade-blog-agent` 的 `main` 主线保持契约联动（`deploy.yml` 固定对端提交 SHA 跑跨仓契约演练，`frontend/widget.lock.json` 固定看板娘子树；对端修改 `live2d-widgets` 后需同步更新 `widget.lock.json` 并运行 `npm run fetch:widget -- --check`）。
- 跨仓契约变更遵循 **Expand & Contract**（先兼容扩展服务端，再切换前端，最后下线旧轨）；重大架构/安全变更先写 ADR 再实现。
- **跨仓单一事实源（SSOT）分工**：本仓维护 HTTP `/api/v1/*` 契约（[docs/v2-api-contract.md](docs/v2-api-contract.md)）、路由清单（[docs/route-inventory.txt](docs/route-inventory.txt)）、数据安全边界与部署运维；`saudade-blog-agent` 维护 ADR 决策集（`docs/adr/`）、Runs/SSE 协议、工具静态风险策略与 Playbook，两仓只留链接指针、不重复抄表。
- 提交信息、PR 标题与 PR 正文统一使用英文 Conventional Commits（标题 ≤ 60 字符）；推送前由 `.githooks/pre-push` 自动拦检凭据与 `.env`。
- 功能分支从 `main` 切出，合并后立即删除；临时 `git worktree` 交付即清。
