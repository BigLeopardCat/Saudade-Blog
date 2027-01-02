# Saudade-Blog 演进路线图

> 主线分支 `main` 已全面运行 v2 架构（原 v0.3 归档基线保留于只读标签 `v0.3-prod-frozen`）。路线图用于记录已验收里程碑与后续开源规划，不代表所有未来项均已上线。

---

## 已完成里程碑

- **M0–M4 · v2 双仓架构重构与灰度上线（已完成）**
  - 建立统一的 `/api/v1/{public,me,admin,chat,internal}` 契约、`Idempotency-Key` 幂等中间件（`0042_api_idempotency.sql`）与真实 PostgreSQL 集成测试（`tests/v1_api_pg.rs`）。
  - 下线 12 个废弃 Python 胶水脚本与前端混用重依赖（MUI/Emotion），统一收敛至 React 18 + Ant Design。
  - 打通文章变更 HMAC-SHA256 RAG Webhook 增量同步与 LangGraph v2 原生 SSE / 三级 HITL 审批代理。
- **Stage 1–4 · 可观测性、韧性、跨仓契约门禁（已完成）**
  - 新增 `/api/v1/admin/{diagnostics,reports}` 主机监控与多维流量/用户报表。
  - 将 `Deploy Blog` 升级为基于临时 PostgreSQL 16 的真实 v2 跨仓端到端契约门禁（现已覆盖 8 项核心契约）与自动发布门禁。
  - 统一 `sqlx` 参数类型、消除历史 v0.3 404/405 巡检噪音，实现生产日志零 4xx/5xx 基线。
- **Stage 5 · 受控能力扩展与动态 SEO/GEO（已完成）**
  - **文章写作协作（Stage 5.1）**：`GET/PATCH /api/v1/admin/articles/{id}` 与 `POST /api/v1/admin/articles`（新建仅存草稿，不自动发布）。
  - **图床相册管理（Stage 5.2）**：`GET /api/v1/admin/gallery` 与 `POST /api/v1/admin/gallery/actions`（复用原生事务锁、引用栅栏与异步存储清理）。
  - **DBOS 后台任务协同（Stage 5.3）**：补全 `Scope::Tools` / `Scope::Background` 委托白名单并接回真实定时任务面板（`/api/chat/tasks`、`/api/chat/schedules/cancel`）。
  - **动态 SEO & GEO**：新增 PostgreSQL 动态 `/rss.xml`、`/llms.txt`、`/article/{id}.md` 与 Schema.org JSON-LD（`WebSite` / `Blog` / `BlogPosting`），并保持开源配置完全隔离。

- **v1.0.0 正式发版与体验精修（已完成）**
  - 完成连续线上 SLO 验收并在双仓发布 `v1.0.0` 正式 Tag 与预构建包。
  - 统一升级 Rust 1.100+ 工具链，补全客服工单数据报表（`/api/v1/admin/stats/support`）、后台侧边栏 2 档悬浮交互与错误溯源反馈闭环。
- **v1.1 安全纵深、交互式导览与全量 `/api/v1/*` 收敛（已完成）**
  - 完成全站安全加固：`RUN_SETTLE_SECRET` 密钥隔离、委托白名单与 14 天 TTL 收紧、可信代理 IP 收敛、端点级防重放 HMAC、公网 `/api/v1/internal/*` 404 隔离、Nginx/`fail2ban` 扫描器蜜罐与评论/留言/工单隐形表单蜜罐、PG 连接级 `statement_timeout`。
  - 落地用户级聊天偏好与可配置审批档位（`/api/v1/me/chat-preferences` + 不可降级 `safety_floor`）、受控定时写执行端点（`/api/v1/admin/automation-actions`）、ADR-0043 异步运营协作预审端点、ADR-0044 声明式聚光灯导览引擎（`site-tours.json`）与同心圆盘钓鱼小游戏。
  - 完成文档与 OpenAPI 3.1 契约治理，清理历史 `/api/protect*` 冗余说明并建立博客仓 `docs/adr/` 与 `docs/runbooks/`。

---

## 后续规划

- **管理后台国际化完善**：逐步补全 `/dashboard/*` 英文界面翻译，实现前后台完整双语体验。
- **社区与开源体验持续打磨**：完善 Docker Compose 一键快速体验文档、主题定制示例与更多开箱即用的导出/迁移工具。
