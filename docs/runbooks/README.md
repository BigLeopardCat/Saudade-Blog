# 运维应急手册索引（Runbooks）

本目录沉淀面向日常维护与故障应急的标准化操作流程（SOP），与 [部署与运维](../deployment-and-ops.md)、[故障排查](../troubleshooting.md) 配套使用：

| 手册 | 适用场景 |
| :--- | :--- |
| [密钥轮换手册](secret-rotation.md) | 独立轮换登录 JWT、委托密钥、身份断言密钥、Run 结算 HMAC、RAG Webhook 与 MCP OAuth 密钥 |
| [备份恢复、边缘限流与回滚手册](backup-restore-and-rollback.md) | PostgreSQL 逻辑备份与恢复演练、Nginx 限速调优/应急封禁、Rust 二进制与前端原子回滚 |

Agent 侧独立发布与 30 秒回滚 SOP 见 `saudade-blog-agent` 的 [release-and-rollback.md](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/runbooks/release-and-rollback.md)。
