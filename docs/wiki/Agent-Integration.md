# 接入 Agent v2 时核对四条链路

博客负责账号、权限、业务数据与数据库事务，Agent v2（原生 LangGraph 3 节点）负责模型推理、Hybrid RAG 检索与 DBOS 后台定时任务。核心博客可完全独立运行；接入 Agent 不会把登录签名或无约束管理权限交给模型。

## 1. 身份断言与分作用域委托

- **短期身份断言（`X-Agent-Assertion`）**：Rust 校验浏览器会话后签发，双方共享 `AGENT_ASSERTION_SECRET`。
- **分作用域委托（`BLOG_DELEGATION_SECRET` 仅 Rust 持有）**：
  - `Scope::Tools`（5 分钟）：供交互式 Agent 工具调用 `/api/v1/*` 统一接口（文章、图库、审核、待办、公告、统计、个人信箱等），严禁访问 `/api/v1/chat/*` 与 `/api/v1/internal/*`。
  - `Scope::Background`（30 天）：供独立 `saudade-scheduler` DBOS Worker 拉取只读站点指标并通过 `POST /api/protected/automation-results` 幂等投递站内通知，严禁执行任何业务写接口。
- 浏览器只访问博客域名下的 `/api/v1/chat/{stream,approval}`，永不直连内部 Agent 端口（默认 `127.0.0.1:8010`）。

## 2. 看板娘静态组件

看板娘源码维护于 Agent 仓；本仓通过 `frontend/widget.lock.json` 固定提交与子树哈希。构建前依次执行 `npm run fetch:widget` 与 `npm run vendor:live2d`，不要直接修改博客仓内拉取出的副本。只改 Python 服务不要求更新组件锁。

## 3. 统一 `/api/v1/*` 读写与三级 HITL

- **Tier 0（只读）**：文章搜索、阅读（管理员可读草稿）、站点总览、图库查看、主机诊断与多维报表并行直出，无确认弹窗。
- **Tier 1（低风险可逆写）**：单篇置顶/改标签、新建分类/标签、待办增改、单张图片移动/改名/设封面等携带标准 `Idempotency-Key` 直接执行并返回回执。
- **Tier 2（高影响写）**：删除文章/图片/目录、批量变更（>1 项）、起草或更新文章内容、发公告、审核、账号风控、定时任务写操作与外部 MCP 硬件指令，均经 LangGraph 原生 `interrupt()` 弹出中文确认卡，管理员批准后才带幂等键写入宿主。
- 公开文章新建、更新、上架/下架与删除后，Rust 异步推送 HMAC-SHA256 签名事件至 Agent `/internal/v1/rag/events`（使用 `AGENT_INTERNAL_BASE`），触发秒级增量 RAG 刷新。

## 4. DBOS 后台定时任务与任务面板

启用 `SCHEDULING_ENABLED=true` 并启动独立 Worker（`saudade-scheduler.service`）后：
- 管理员可在聊天中查看、创建、暂停、恢复、取消或试跑定时提醒与站点只读巡检简报；
- 主站 `GET /api/chat/tasks` 实时聚合管理员的 DBOS 定时任务与生图任务，并支持通过 `POST /api/chat/schedules/cancel` 在任务面板直接取消。

详细契约与配置见：[v2 统一接口契约](https://github.com/BigLeopardCat/Saudade-Blog/blob/main/docs/v2-api-contract.md)、[配置导航](https://github.com/BigLeopardCat/Saudade-Blog/blob/main/docs/configuration.md)、[安全边界](https://github.com/BigLeopardCat/Saudade-Blog/blob/main/docs/security-boundary.md) 与 [Agent Wiki](https://github.com/BigLeopardCat/saudade-blog-agent/wiki)。
