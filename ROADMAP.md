# Saudade-Blog 路线图（v2 双仓联动）

当前 `v0.3-prod-frozen` 保持线上稳定运行（仅修致命缺陷）；`v2` 分支与 `saudade-blog-agent` 同步推进架构精简与重构：

- **M0（基线止血）**：清理分支与 worktree，冻结 `v0.3-prod-frozen`，切出干净 `v2` 分支并落地新版工程规范。
- **M1（Rust 后端统一与数据层重构）**：落地 `/api/v1/` 统一聚合读/写接口、`Idempotency-Key` 通用幂等中间件、文章变更 RAG 增量 Webhook、精简聊天代理与冗余状态表；在 `v2` 中下线旧平行读接口与 `*-actions/prepare` 专供路由。
- **M2（联调极简 LangGraph 内核）**：对接 v2 Agent 的精简 SSE 流式协议与新版文章检索/阅读工具。
- **M3（分级写入、HITL 确认卡与 MCP 扩展）**：联调 Tier 1 直接写入与 Tier 2 原生 HITL 确认卡流转，以及 IoT MCP / 定时通知投递。
- **M4（量化对比验收与灰度上线）**：完成 40 用例同模型对比验收、数据库备份与发布演练，灰度切换 `saudade.site` 至 v2 并更新开源文档。
