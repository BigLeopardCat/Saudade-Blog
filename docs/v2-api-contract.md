# Saudade v2 双端共享 `/api/v1/` API 契约

- **状态**：M1 实施基线（`v2` 分支）
- **适用范围**：`Saudade-Blog`（Rust 后端提供）与 `saudade-blog-agent`（Python LangGraph 工具与 RAG 消费）

---

## 1. 通用协议约定

- **标准 HTTP 状态码**：`200 OK`、`201 Created`、`204 No Content`、`400 Bad Request`、`401 Unauthorized`、`403 Forbidden`、`404 Not Found`、`409 Conflict`、`422 Unprocessable Entity`、`500/503`。
- **统一响应结构**：
  - 成功：`{ "data": <T>, "meta": { "total"?: 12, "page"?: 1, "page_size"?: 10, "idempotent_replay"?: false } }`
  - 失败：`{ "error": { "code": "string", "message": "可读中文说明" } }`
- **标准请求头**：
  - `Authorization: Bearer <jwt_or_delegation_token>`
  - `Idempotency-Key: <string(8..128)>`（写操作支持；Agent 发起的 Tier 1 / Tier 2 写请求统一携带，按 `(actor_id, method, path, key)` 唯一去重，请求体哈希不一致返回 `409 Conflict`，重复提交直接重放首次成功响应）
  - `X-Request-ID: <trace_id>`（全链路追踪透传）

---

## 2. 公开聚合读（`/api/v1/public/*`，无需登录）

### `GET /api/v1/public/articles`
单次聚合查询公开文章列表，避免 Agent 再发起 N+1 次分类/标签/统计查询。
- **Query**：`q?`（标题/摘要/正文/标签模糊匹配）、`category_id?`、`tag?`、`sort=latest|views|likes`（默认 `latest`）、`top_only?=bool`、`page=1`、`page_size=10`（上限 50）
- **Response `data`**：`ArticleCard[]`
  ```json
  {
    "id": 42,
    "title": "深入理解 Rust 异步",
    "summary": "文章简介或正文前 240 字摘录",
    "url": "/article/42",
    "category": { "id": 3, "name": "Rust" },
    "tags": ["Rust", "Tokio"],
    "is_top": true,
    "stats": { "views": 1280, "likes": 45, "favorites": 18, "comments": 6 },
    "created_at": "2026-10-01T12:00:00",
    "updated_at": "2026-10-02T09:30:00"
  }
  ```

### `GET /api/v1/public/articles/{id}`
返回单篇公开文章的完整 Markdown 正文、聚合元信息与轻量标题目录（`headings: [{level, title}]`），供 `read_article` 按需返回全文或目录/章节。

### `GET /api/v1/public/site-overview`
- **Query**：`include=about,taxonomy,announcements,talks,guestbook`（逗号分隔，默认全量）、`limit=10`（上限 30）
- **Response `data`**：一次返回站点作者与社交信息、分类标签树、最新公告、最新说说、最新已审核留言。

---

## 3. 已登录个人域（`/api/v1/me/*`，需有效用户身份）

| 端点 | 方法 | 风险级别 | 说明 |
| :--- | :---: | :---: | :--- |
| `/api/v1/me/inbox` | `GET` | Tier 0 | `?kind=overview\|notifications\|messages&unread_only=true&limit=20` |
| `/api/v1/me/activity` | `GET` | Tier 0 | `?kind=favorites\|guestbook&limit=20` |
| `/api/v1/me/favorites/{article_id}` | `POST` / `DELETE` | Tier 1 | 收藏 / 取消收藏文章（幂等） |
| `/api/v1/me/notifications/read` | `POST` | Tier 1 | `{ "ids": [1, 2] }`（空数组或省略表示全部标已读） |
| `/api/v1/me/messages/read` | `POST` | Tier 1 | `{ "ids": [1, 2] }`（空数组或省略表示全部标已读） |
| `/api/v1/me/notifications` | `DELETE` | Tier 2 | `{ "ids": [1, 2] }`（永久删除本人通知副本，需 HITL + `Idempotency-Key`） |

---

## 4. 管理员域（`/api/v1/admin/*`，需 `admin` / `superadmin`）

### 聚合读（Tier 0）
- `GET /api/v1/admin/overview?days=7`：站点总览（文章数/公开数/草稿数、近 N 日访问与点赞、待审核评论/留言数、账号总数、未完成待办数）
- `GET /api/v1/admin/diagnostics`：博客宿主服务器指标（CPU/负载/内存/磁盘/运行时长）与 `blog` / `database` / `agent` 服务健康状态
- `GET /api/v1/admin/reports?kind=users|notes|daily|week|month|year&limit=12`：用户活跃明细、文章累计排行与近 30 天日趋势、自然周/月/年分期报表
- `GET /api/v1/admin/articles?q=&status=&category_id=&page=1&page_size=20`：含私密与草稿的聚合文章列表
- `GET /api/v1/admin/moderation?resource=comment|guestbook&status=pending|approved|rejected&limit=20`
- `GET /api/v1/admin/accounts?q=&role=&status=&limit=20`
- `GET /api/v1/admin/todos?include_done=false&limit=50`
- `GET /api/v1/admin/announcements?limit=20`

### 统一资源写（按 Tier 1 / Tier 2 分级，全量支持 `Idempotency-Key`）
- `POST /api/v1/admin/articles/actions`：`{ "action": "publish"|"unpublish"|"pin"|"unpin"|"set_tags"|"delete", "article_ids": [42], "tags"?: ["Rust"], "category_id"?: 3 }`
- `POST /api/v1/admin/moderation/actions`：`{ "resource": "comment"|"guestbook", "action": "approve"|"reject"|"delete", "ids": [10], "reason"?: "" }`
- `POST /api/v1/admin/taxonomy/{resource}` / `PATCH /api/v1/admin/taxonomy/{resource}/{id}` / `DELETE /api/v1/admin/taxonomy/{resource}/{id}`（`resource = category | tag`）
- `POST /api/v1/admin/announcements` / `PATCH /api/v1/admin/announcements/{id}` / `DELETE /api/v1/admin/announcements`（`{ "ids": [1] }`）
- `POST /api/v1/admin/todos` / `PATCH /api/v1/admin/todos/{id}` / `DELETE /api/v1/admin/todos`（`{ "ids": [1] }`）
- `POST /api/v1/admin/accounts/{id}/action`：`{ "action": "freeze"|"unfreeze"|"mute"|"unmute"|"set_role"|"notify", "role"?: "user", "duration_hours"?: 24, "title"?: "", "content"?: "" }`

---

## 5. 内网服务同步（`/api/v1/internal/*`）

### Rust → Agent：文章变更 RAG 增量 Webhook
- **目标**：`POST ${AGENT_INTERNAL_BASE}/internal/v1/rag/events`
- **认证**：`X-Internal-Signature: sha256=<hex(HMAC(RAG_WEBHOOK_SECRET, body))>`
- **载荷**：
  ```json
  {
    "event": "upsert",
    "article_id": 42,
    "updated_at": "2026-12-12T19:30:00+08:00"
  }
  ```
- **行为**：在文章创建、更新、发布状态变更、删除事务提交后异步 `tokio::spawn` 发送（超时 3s，失败记 warn 不阻塞写请求）。

### Agent → Rust：增量/冷启动语料拉取
- `GET /api/v1/internal/rag/articles?updated_after=<iso8601>&after_id=0&limit=50`
- 按 `(updated_at ASC, id ASC)` 游标分页返回公开文章（含 `id, title, summary, content, category_name, tags, updated_at`），无需全表跑 `sha256`。

---

## 6. v2 精简聊天与审批网关（`/api/v1/chat/*`）

- `POST /api/v1/chat/stream`：Rust 验登录态、查配额、签发短期 `X-Agent-Assertion`、落用户消息、透传 Agent SSE 流（`token` / `tool_start` / `tool_end` / `client_action` / `approval_request` / `done` / `error`），在 `done` 时落助手回复。
- `POST /api/v1/chat/approval`：`{ "conversation_id": 12, "decision": "approve" | "reject", "feedback"?: "..." }` → 转发至 Agent 恢复对应 `thread_id` 的 LangGraph `interrupt()` 并流式返回后续结果。
