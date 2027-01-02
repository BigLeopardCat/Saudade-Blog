# Saudade v2 双端共享 `/api/v1/` API 契约（SSOT 真源）

- **状态**：已上线生产基线（`main` 分支；网页前端与 Agent 运行时对 `/api/protect*` 业务调用均已归零）
- **适用范围**：`Saudade-Blog`（Rust 后端提供）与 `saudade-blog-agent`（Python LangGraph 工具、DBOS Worker、外部 MCP 与 RAG 消费）
- **机器校验路由全表**：[docs/route-inventory.txt](route-inventory.txt)（由 `cargo test --test route_inventory` 自动守卫，防止文档与实际挂载漂移）

---

## 1. 通用协议约定

- **标准 HTTP 状态码**：`200 OK`、`201 Created`、`204 No Content`、`400 Bad Request`、`401 Unauthorized`、`403 Forbidden`、`404 Not Found`、`409 Conflict`、`422 Unprocessable Entity`、`429 Too Many Requests`、`500/503`。
- **统一响应信封**：
  - 成功：`{ "data": <T>, "meta"?: { "total"?: 12, "page"?: 1, "page_size"?: 10, "idempotent_replay"?: false } }`
  - 失败：`{ "error": { "code": "string", "message": "可读中文说明" } }`
- **标准请求头**：
  - `Authorization: Bearer <jwt_or_delegation_token>`
  - `Idempotency-Key: <string(8..128)>`（写操作统一支持，按 `(actor_id, method, path, key)` 去重，载荷哈希冲突返回 `409 Conflict`）
  - `X-Request-ID: <trace_id>`（全链路追踪透传）

---

## 2. 公开域（`/api/v1/public/*`，无需登录）

- `GET /api/v1/public/articles`：聚合公开文章列表（含分类、标签、统计与摘要），支持 `q` / `category_id` / `tag` / `sort=latest|views|likes` / `top_only` / `page` / `page_size`
- `GET /api/v1/public/articles/{id}`：单篇公开文章完整 Markdown 正文、聚合元信息与标题目录（`headings`）
- `GET /api/v1/public/site-overview`：站点作者与社交信息、分类标签树、最新公告、最新说说与已审核留言
- `GET /api/v1/public/support/topics`：公开帮助中心主题目录
- `GET /api/v1/public/fishing/leaderboard?sort=inventory|stolen|crab`：钓鱼小游戏全站排行榜（带短时缓存与限流）

---

## 3. 已登录个人域（`/api/v1/me/*`，需有效用户身份）

| 端点前缀 | 方法 | 说明 |
| :--- | :---: | :--- |
| `/api/v1/me/profile` · `/password` · `/avatar` | `GET`/`PATCH`/`PUT`/`POST` | 个人资料读写、密码修改与头像上传 |
| `/api/v1/me/inbox` · `/activity` · `/quota` · `/quota/apply` | `GET`/`POST` | 收件箱概览（分页上限 `100`）、个人活动、对话额度查询与申请 |
| `/api/v1/me/favorites` · `/favorites/{article_id}` | `GET`/`POST`/`DELETE` | 收藏列表、单篇状态查询、收藏与取消收藏 |
| `/api/v1/me/notifications` · `/{id}` · `/announcement` · `/summary` · `/read` · `/state` | `GET`/`POST`/`DELETE` | 通知分页/详情、待弹公告、未读汇总、标记已读、批量状态与批量删除本人通知副本（单次上限 `100`） |
| `/api/v1/me/messages` · `/{id}` · `/read` · `/state` · `/drafts` · `/drafts/{id}` | `GET`/`POST`/`DELETE` | 站内信读写、批量状态、草稿管理与批量删除（单次上限 `100`） |
| `/api/v1/me/talks` · `/board` · `/board/{id}` | `GET`/`DELETE` | 个人说说与河灯留言查看/撤回 |
| `/api/v1/me/support/{cases,cases/{id},cases/{id}/action,escalations,attachments*}` | `GET`/`POST` | 客服工单、附件上传读取与 ADR-0043 异步升级提交 |
| `/api/v1/me/fishing` · `/fishing/cast` · `/fishing/reel` | `GET`/`POST` | 服务端权威钓鱼状态、抛竿签发与收杆结算（防作弊 + 追加账本） |
| `/api/v1/me/chat-preferences` | `GET`/`PUT` | 看板娘偏好设置与用户级审批策略（`strict` / `standard` / `trust` + 服务端不可降级 `safety_floor`） |

---

## 4. 管理员域（`/api/v1/admin/*`，需 `admin` / `superadmin`）

- **聚合读与报表**：
  - `GET /api/v1/admin/{overview,diagnostics,reports,moderation,quota-requests,accounts,todos,announcements,talks,board,comments}`
  - `GET /api/v1/admin/stats/{notes,notes/periods,users,support}`
  - `GET /api/v1/admin/support/cases` · `/cases/{id}` · `POST /cases/{id}/action`
- **文章、编辑器与内容写**：
  - `GET/POST /api/v1/admin/articles`、`GET/PATCH /api/v1/admin/articles/{id}`、`POST /api/v1/admin/articles/actions`
  - `GET/POST /api/v1/admin/notes`、`GET /notes/count`、`POST /notes/drafts/autosave`、`PUT /notes/{id}`、`GET /notes/{id}/editor`
  - `GET/POST/DELETE /api/v1/admin/talks`、`PATCH /talks/{id}`
  - `POST /api/v1/admin/moderation/actions`、`POST /api/v1/admin/comments/{id}/reply`
  - `POST/DELETE /api/v1/admin/taxonomy/{resource}`、`PATCH/DELETE /api/v1/admin/taxonomy/{resource}/{id}`
  - `POST/DELETE /api/v1/admin/announcements`、`PATCH /announcements/{id}`
  - `POST/PUT/DELETE /api/v1/admin/todos`、`PATCH /todos/{id}`
  - `POST /api/v1/admin/quota-requests/{id}/review`、`POST /api/v1/admin/accounts/{id}/action`
  - `GET/PATCH /api/v1/admin/settings`
- **图库、上传与 AI 生图**：
  - Agent 聚合图库轨：`GET /api/v1/admin/gallery`（单次上限 `100`）、`POST /api/v1/admin/gallery/actions`（支持事务级 `batch_move` 多目标批量移图与 `merge_folder` 目录合并，含递归防环与重名冲突校验）
  - 后台图库控制台与上传：`POST /api/v1/admin/uploads`、`GET /api/v1/admin/images/r2`、`GET /api/v1/admin/gallery/images`、`PUT /images/{id}`、`GET/POST/DELETE /folders*`、`GET/POST /transfers*`、`POST /image-actions*`
  - AI 生图工作台：`GET /api/v1/admin/image-generation/{options,articles/{id},jobs,jobs/{id}}`、`POST /jobs`、`DELETE /jobs/{id}`、`POST /jobs/{id}/{approve,accept,reject,retry}`
- **后台定时任务回执与受控执行**：
  - `POST /api/v1/admin/automation-results`（按 `runId` 幂等投递 DBOS 定时简报与提醒）
  - `POST /api/v1/admin/automation-actions`（按 `runId` 幂等执行经管理员事前审批的 5 类定时动作：发说说、发布文章、清理旧通知、归档超时工单等）

> **委托令牌作用域边界**（真源实现见 [src/auth_jwt/delegation/permissions.rs](../src/auth_jwt/delegation/permissions.rs)）：
> - `Scope::Tools`（5 分钟）：供交互式 Agent 工具使用，放行上述 `/api/v1/*` 聚合读、设备遥测与受控写，严禁访问 `/api/v1/chat/*` 与 `/api/v1/internal/*`。
> - `Scope::Background`（14 天）：供独立 DBOS Worker 使用，仅放行显式只读白名单（`BACKGROUND_READS`）及 `POST /api/v1/admin/automation-results`、`POST /api/v1/admin/automation-actions`、`POST /api/protected/automation-announcements` 等受控端点。
> - `Scope::Steward`（ADR-0042/0043 硬边界）：仅允许只读 `GET`、`POST /api/v1/admin/automation-results` 及可逆待办写入（`POST /api/v1/admin/todos`、`PATCH /api/v1/admin/todos/{id}`），其余写操作一律在 Rust 边界硬拒绝 `403`。

---

## 5. Runs API 单轨聊天网关（`/api/v1/chat/*`，ADR-0041）

- `POST /api/v1/chat/runs`：创建并启动一次 Agent Run（Rust 校验登录态、查配额、签发短期 `X-Agent-Assertion` 并透传至 Agent `/v1/threads/{thread_id}/runs`）
- `GET /api/v1/chat/runs/{run_id}`：查询 Run 当前状态
- `GET /api/v1/chat/runs/{run_id}/events`：代理 SSE 事件流（支持 `Last-Event-ID` 断线续流，按 `id:` → `event:` → `data:` 顺序输出）
- `POST /api/v1/chat/runs/{run_id}/resume`：提交 HITL 审批决定（`approve` / `edit` / `reject`）恢复 LangGraph `interrupt()`
- `POST /api/v1/chat/runs/{run_id}/cancel`：协作取消运行中的 Run
- `GET /api/v1/chat/conversations/{id}/messages`：读取会话历史消息
- `POST /api/v1/chat/conversations/{id}/rewind`：回退指定轮次历史

> 详细 SSE 事件载荷与恢复语义维护于 Agent 仓 [chat-stream-protocol.md](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/chat-stream-protocol.md)。

---

## 6. 内网服务同步（`/api/v1/internal/*`，独立域密钥 HMAC 验签）

> 公网 Nginx 入口对 `/api/v1/internal/*` 强制返回 `404` 并写入蜜罐日志，仅允许受控内网直连访问。

- `GET /api/v1/internal/rag/articles`：按 `(updated_at, id)` 游标增量导出公开文章（配合 Rust 异步推送 `POST ${AGENT_INTERNAL_BASE}/internal/v1/rag/events`）
- `GET /api/v1/internal/events`：`domain_event` Outbox 增量消费接口
- `POST /api/v1/internal/runs/{run_id}/settle`：Agent Run 终态幂等结算回调
- `POST /api/v1/internal/messages`：内网通知/站内信投递
- `POST /api/v1/internal/mcp/mint-delegation`：外部 MCP Control Plane 委托令牌签发
- `POST /api/v1/internal/fishing/grant-bait`：泠月喵赏鱼饵内网发放
- `GET/POST /api/v1/internal/escalations/{pending-injection,mark-injected,expire-stale,pending-pretriage,{id}/auto-approve}`：ADR-0043 异步升级注入、TTL 归档与 0-Token 白名单预审端点

---

## 7. 动态 SEO / GEO 公开源（无需登录）

- `GET /sitemap.xml`：动态 XML 站点地图
- `GET /rss.xml`：标准 RSS 2.0 订阅源（最新 50 篇公开文章）
- `GET /llms.txt`：面向大模型检索器的 `llmstxt.org` Markdown 导航索引
- `GET /article/{id}.md`：单篇公开文章的 YAML Frontmatter + 原始 Markdown 正文（私密或草稿返回 `404`）
