# ADR-0003：边缘限速、可信代理 IP 收敛与分级资源边界

- **状态**：已采纳并全量落地
- **关联文档**：[security-boundary.md](../security-boundary.md)、[backup-restore-and-rollback.md](../runbooks/backup-restore-and-rollback.md)

## 背景

应用层虽已实现 GCRA 登录限流、Argon2id 并发槽位与逐路由请求体限制，但若边缘代理缺少 `limit_req` / `limit_conn` 与慢连接超时，或部分后端路由无条件信任 `X-Real-IP`，在公网洪峰或旁路直连场景下仍会拖垮后端数据库连接池。

## 决策

1. **Nginx 边缘限速与慢连接防护**：
   - 在 Nginx 配置与容器/安装模板中启用独立限速区：鉴权入口 `5r/m (burst=5)`、API 全局 `30r/s (burst=60)`、单 IP 并发连接上限 `limit_conn`、统一 `429` 状态码、`server_tokens off`，以及 `client_body_timeout 10s`、`client_header_timeout 10s`、`reset_timedout_connection on`。
2. **全量收敛客户端 IP 提取至可信代理校验**：
   - 删除无条件读取 `X-Real-IP` 的旧辅助函数，所有路由统一使用 `client_ip_from_connect(peer, &headers)`；
   - 仅当底层 TCP `SocketAddr` 命中 `TRUSTED_PROXY_CIDRS`（默认 `127.0.0.1/32,::1/128`）时才采信代理转发头，消除伪造 `X-Forwarded-For` / `X-Real-IP` 绕过限流的旁路。
3. **连接池与内存状态有界化**：
   - PostgreSQL `sqlx` 连接池显式设置 `DB_MAX_CONNECTIONS`（默认 25，范围 5..=100）、获取超时（默认 5s）与连接级 `SET statement_timeout = '15000ms'`；
   - 登录锁定表 `LoginRateLimiter.lockouts` 与限流器键表加入容量上限与冷却周期清理，避免异常扫描导致内存持续增长或 $O(N^2)$ 清理退化。
4. **公网内网路由隔离与轻量蜜罐陷阱**：
   - 公网 Nginx 入口对 `/api/v1/internal/*` 强制返回 `404`；通过 `deploy/nginx/snippets/blog-honeypot.conf` 对常见漏洞扫描路径及假调试端点直接 `return 444` 并写入受 `logrotate` 限容的 `honeypot.log`，联动 `deploy/fail2ban/`（`ufw` 封禁 24h）；
   - 应用层在评论、河灯留言与工单表单内置隐形字段蜜罐（`src/honeypot.rs`），命中时静默丢弃（Shadow Drop），零落库、零 AI 审核开销。

## 影响

- 单源匿名读洪峰与慢连接攻击在边缘层即被拦截，保护后端有限的数据库与推理资源；
- 若部署于前置 CDN 或多层反代之后，运维必须在环境配置中准确维护 `TRUSTED_PROXY_CIDRS`。
