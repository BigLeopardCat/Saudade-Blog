# Saudade-Blog 演进路线图

> 主线分支 `main` 已全面运行 v2 架构（原 v0.3 归档基线保留于只读标签 `v0.3-prod-frozen`）。路线图用于记录已验收里程碑与后续开源规划，不代表所有未来项均已上线。

---

## 已完成里程碑

- **M0–M4 · v2 双仓架构重构与灰度上线（已完成）**
  - 建立统一的 `/api/v1/{public,me,admin,chat,internal}` 契约、`Idempotency-Key` 幂等中间件（`0042_api_idempotency.sql`）与真实 PostgreSQL 集成测试（`tests/v1_api_pg.rs`）。
  - 下线 12 个废弃 Python 胶水脚本与前端混用重依赖（MUI/Emotion），统一收敛至 React 19 + Ant Design。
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

---

## 后续规划

- **`v1.0.0` 正式发版**：完成连续 7 天线上 Trace SLO 稳定验收（参见 Agent 仓 [v1-release-checklist.md](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/v2/v1-release-checklist.md)）后，由维护者批准在双仓打正式 `v1.0.0` Tag 并发布预构建包。
- **管理后台国际化完善**：逐步补全 `/dashboard/*` 英文界面翻译，实现前后台完整双语体验。
- **社区与开源体验持续打磨**：完善 Docker Compose 一键快速体验文档、主题定制示例与更多开箱即用的导出/迁移工具。
