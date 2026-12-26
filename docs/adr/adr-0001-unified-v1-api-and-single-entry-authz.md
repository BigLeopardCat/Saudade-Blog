# ADR-0001：统一 `/api/v1/*` 契约、单入口 RBAC 校权与按用途隔离密钥

- **状态**：已采纳并全量落地
- **关联文档**：[v2-api-contract.md](../v2-api-contract.md)、[openapi.yaml](../openapi.yaml)、[security-boundary.md](../security-boundary.md)

## 背景

早期版本中，网页前端混用 `/api/protect/*` 与 `/api/protected/*`，Agent 侧又存在多套专供 `*-actions/prepare` 路由，导致权限检查、幂等逻辑与数据结构分散维护；同时服务间内部调用一度复用单一签名密钥。

## 决策

1. **统一 `/api/v1/{public,me,admin,chat,internal}` 命名空间**：
   - 所有新接口与前端业务请求收敛至 `/api/v1/*`，统一 JSON 信封（`data` / `error`）与 `Idempotency-Key` 数据库幂等中间件（`0042_api_idempotency.sql`）；
   - 通过 `route-inventory.txt` 快照测试自动守卫路由变更。
2. **身份解析单一出口与实时数据库校权**：
   - 令牌解析入口严格收敛为 `src/authz.rs` 规定的唯一路径，并由单元测试守卫；
   - `require_user()` / 管理员守卫均从 PostgreSQL 实时核验账号角色、冻结状态与令牌代次（`token_generation`），绝不盲信 JWT claim；未知角色与缺失代次一律 Fail-Closed。
3. **分作用域委托与密钥用途严格隔离**：
   - 宿主持有 `JWT_SECRET`（登录）与 `BLOG_DELEGATION_SECRET`（委托），绝不共享给 Agent；
   - `AGENT_ASSERTION_SECRET` 仅用于签发 60 秒身份断言 JWT；`RUN_SETTLE_SECRET` 独立用于 Run 终态结算、钓鱼鱼饵授予及 `/api/v1/internal/escalations/*` 端点级时间戳防重放 HMAC；
   - 委托令牌按 `Scope::Tools`、`Scope::Background`（14 天，仅巡检只读与通知投递）与 `Scope::Steward`（外部 MCP 短命委托）独立划定白名单。

## 影响

- 前端与 Agent 共享一套业务真源，维护面大幅收缩；
- 任一内部密钥泄露不再能跨用途伪造身份断言或越权执行写操作。
