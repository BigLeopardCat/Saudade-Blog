# 博客客服

访客在 `/support` 查看公开常见问题。登录后可提问或直接提交工单，从「我的咨询与工单」查看历次回复。咨询可转为工单，沿用原编号和历史。管理员在 `/dashboard/support` 按状态筛选并回复，已解决的记录可以重新打开。

## 接口（统一 `/api/v1/*`）

公开帮助条目来自 `GET /api/v1/public/support/topics`（亦兼容 `/api/public/support/topics`）。每个条目含稳定的 `id`、问题、答复和站内路径。其他接口需要博客登录身份；管理员队列走后台的实时角色校验，普通账号只能访问自己提交的记录。

| 操作 | 请求 |
| --- | --- |
| 列出我的记录 | `GET /api/v1/me/support/cases` |
| 发起咨询或工单 | `POST /api/v1/me/support/cases` |
| 读取一条记录及时间线 | `GET /api/v1/me/support/cases/{id}` |
| 回复、转工单、解决、重开或评分 | `POST /api/v1/me/support/cases/{id}/events` / `/rating` |
| 客服队列、详情、处理与报表 | `GET/POST /api/v1/admin/support/cases*`、`GET /api/v1/admin/stats/support` |
| 内部异步协作预审与超时归档 | `GET/POST /api/v1/internal/escalations/*`（端点级时间戳 HMAC-SHA256） |

创建请求包含 `kind`（`question` 或 `ticket`）、`subject`（1–120 字）、`body`（1–4000 字）和客户端生成的 UUID `requestId`。身份与发送方标签由服务端确定。列表可按 `status` 筛选，以编号倒序返回，详情页中的事件按时间顺序展示。两者每页最多 30 条，用返回的 `nextBefore` 作为下一次请求的 `before` 读取更早的数据。

追加事件时提供最新的 `version`、新的 `requestId` 和 `action`。只有 `reply` 携带非空正文。客户回复后进入 `waiting_staff`，客服回复后进入 `waiting_user`。活动咨询可执行 `escalate` 转为待客服处理的工单。活动记录可 `resolve`，已解决记录需先 `reopen` 才能续写。

重试同一次操作沿用原请求编号与请求体。成功回包丢失时重试可取回原记录。并发更新使用数据库行锁和版本校验，旧版本或重复编号与原意图冲突返回 HTTP 409。事件和新状态一起提交。其他用户的私有编号返回 404。后台访问要求当前账号是管理员或超级管理员。

## 发布与验证

已有站点先以表所有者在 `public` schema 执行 [0040 客服迁移](../scripts/migration/pg/0040_customer_support.sql)，再发布后端和前端。新安装的数据库按编号清单自动初始化。应用回退时保留客服数据。每个账号每分钟最多提交 30 次写请求，超限返回 HTTP 429。

在已初始化的独立 PostgreSQL 中配置 `TEST_PG_URL` 与测试专用 `JWT_SECRET`，执行 `cargo test --locked --test customer_support_pg`。该测试使用实际路由和三个合成身份，覆盖咨询、并发重复提交、转工单、人工回复、状态冲突、关闭重开和私有记录隔离。

## 与泠月喵 Agent 及异步运营协作联动

- **站内咨询与工单（`my_support`）**：登录用户在看板娘对话中可直接查询帮助、提工单、查进度或给出满意度评分。
- **异步运营协作（ADR-0043）**：对于需要站长审批的事项（如额度调整、异议申诉），用户侧 Agent 通过 `request_operator_decision` 发起异步协作工单；站长可在 `/dashboard/support` 或通过外部 Blog MCP（`ops_list_escalations` / `ops_resolve_escalation`）审批，结果自动回写站内通知。
- **0-Token 确定性白名单预审**：后台 `saudade-scheduler` 守护线程定期通过带防重放签名的 `/api/v1/internal/escalations/*` 检查待处理协作单，默认 Fail-Closed；仅在管理员于 `ops_memory` 显式开启 `pretriage.quota_adjust` 规则且满足全部硬性条件时自动放行并记录审计日志。
