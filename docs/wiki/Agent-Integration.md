# 接入 Agent v2 时核对四条链路

博客负责账号、权限、业务数据与数据库事务，Agent v2（原生 LangGraph 3 节点）负责模型推理、Hybrid RAG 检索与 DBOS 后台定时任务。核心博客可完全独立运行；接入 Agent 不会把登录签名或无约束管理权限交给模型。

## 1. 身份断言与分作用域委托

- **短期身份断言（`X-Agent-Assertion`）**：Rust 校验浏览器会话后签发，双方共享 `AGENT_ASSERTION_SECRET`（与结算/内网回调密钥 `RUN_SETTLE_SECRET`、`INTERNAL_MESSAGE_SECRET` 严格按域隔离）。
- **分作用域委托（`BLOG_DELEGATION_SECRET` 仅 Rust 持有）**：
  - `Scope::Tools`（5 分钟）：供交互式 Agent 工具调用 `/api/v1/*` 统一接口（文章、图库、审核、待办、公告、统计、个人信箱与设备遥测等），严禁访问 `/api/v1/chat/*` 与 `/api/v1/internal/*`。
  - `Scope::Background`（14 天）：供独立 `saudade-scheduler` DBOS Worker 拉取受控只读站点指标，并通过 `POST /api/v1/admin/automation-results` 幂等投递站内通知，以及调用经管理员事前审批的定时写端点（`POST /api/v1/admin/automation-actions`、`POST /api/protected/automation-announcements`），未知路由默认拒绝。
- 浏览器只访问博客域名下的 Runs API 单轨网关（`/api/v1/chat/runs`、`/api/v1/chat/runs/{run_id}/{events,resume,cancel}` 与 `/api/v1/chat/conversations/{id}/{messages,rewind}`），永不直连内部 Agent 端口（默认 `127.0.0.1:8010`）；公网 Nginx 对 `/api/v1/internal/*` 一律返回 `404`。

## 2. 看板娘静态组件与偏好设置

看板娘源码维护于 Agent 仓；本仓通过 `frontend/widget.lock.json` 固定提交与子树哈希。构建前依次执行 `npm run fetch:widget` 与 `npm run vendor:live2d`，不要直接修改博客仓内拉取出的副本。只改 Python 服务不要求更新组件锁。

已登录用户可通过对话窗口左下角设置面板（`GET/PUT /api/v1/me/chat-preferences`）按需切换审批档位（`strict` / `standard` / `trust`），高危底线工具（`safety_floor`，含永久删除、账号风控、全站公告、付费生图、硬件指令与定时写任务 `schedule_action`）由服务端强制锁定，不可降级跳过确认。

## 3. 统一 `/api/v1/*` 读写与单轨静态 HITL

- **Tier 0（只读）**：文章搜索、阅读（管理员可读草稿）、站点总览、图库查看、主机诊断与多维报表并行直出，无确认弹窗。
- **Tier 1（常规可逆写）**：收藏/标已读、文章草稿与润色/上下架/置顶、说说、分类标签与配色、待办、图库整理与审核通过/驳回等携带确定性 `Idempotency-Key` 直接执行并返回回执（`strict` 档位下可全量升档确认）。
- **Tier 2（高影响写）**：删除文章/图片/目录/通知、发公告、公开回复评论、账号冻结/禁言/改角色、付费 AI 生图、运营记忆写操作（`ops_memory`）、定时写任务（`schedule_action`）/永久取消（`cancel_schedule`）与 IoT 硬件指令，均经 LangGraph 原生 `interrupt()` 弹出中文确认卡，并在多标签页间同步结算状态。
- 公开文章新建、更新、上架/下架与删除后，Rust 在事务提交后异步推送 HMAC-SHA256 签名事件至 Agent `/internal/v1/rag/events`（使用 `AGENT_INTERNAL_BASE`），触发秒级增量 RAG 刷新。

## 4. DBOS 后台定时任务与任务面板

启用 `SCHEDULING_ENABLED=true` 并启动独立 Worker（`saudade-scheduler.service`）后：
- 管理员可在聊天中通过 `manage_schedule` 管理周期提醒与站点简报，通过强制确认的 `schedule_action` 安排周期或一次性（`run_at`）定时发布公告/说说/文章、清理旧通知与超时工单，并通过 `cancel_schedule` 永久移除计划；
- 主站 `GET /api/chat/tasks` 实时聚合管理员的 DBOS 定时任务与生图任务，并支持在任务面板直接暂停、恢复、立即试跑或取消。

详细契约与配置见：[v2 统一接口契约](https://github.com/BigLeopardCat/Saudade-Blog/blob/main/docs/v2-api-contract.md)、[配置导航](https://github.com/BigLeopardCat/Saudade-Blog/blob/main/docs/configuration.md)、[安全边界](https://github.com/BigLeopardCat/Saudade-Blog/blob/main/docs/security-boundary.md) 与 [Agent Wiki](https://github.com/BigLeopardCat/saudade-blog-agent/wiki)。
