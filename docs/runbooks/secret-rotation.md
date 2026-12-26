# 密钥轮换应急手册（Secret Rotation Runbook）

本手册规范双仓所有签名密钥的独立生成与轮换步骤。所有密钥必须使用密码学安全随机源（至少 32 字节）：

```sh
openssl rand -hex 32
```

---

## 1. 密钥归属与影响矩阵

| 密钥 | 所在环境文件 | 影响范围 |
| :--- | :--- | :--- |
| `JWT_SECRET` | 仅 Blog 后端 | 轮换后所有现有浏览器登录会话立即失效，用户需重新登录 |
| `BLOG_DELEGATION_SECRET` | 仅 Blog 后端 | 轮换后已有 14 天后台委托令牌失效，管理员重新对话自动续签 |
| `AGENT_ASSERTION_SECRET` | Blog 后端 + Agent | 服务间 60 秒身份断言 JWT，需双端同步更新并重启 |
| `RUN_SETTLE_SECRET` | Blog 后端 + Agent（含 Scheduler） | Run 终态结算、鱼饵发放与 `/api/v1/internal/escalations/*` 签名，需三端同步更新 |
| `RAG_WEBHOOK_SECRET` | Blog 后端 + Agent | 文章变更增量 RAG Webhook 签名，需双端同步更新 |
| `MCP_BLOG_API_TOKEN` | 仅 Agent | 外部 MCP 静态 Bearer 与 OAuth 授权口令 |
| `MCP_OAUTH_SIGNING_SECRET` | 仅 Agent | 外部 MCP OAuth 访问/刷新令牌签名，轮换后所有外部客户端需重新授权 |

---

## 2. 跨仓共享密钥轮换步骤（以 `RUN_SETTLE_SECRET` / `AGENT_ASSERTION_SECRET` 为例）

1. **生成新密钥**（切勿把密钥写入 Shell 历史或 Git 仓库）：
   ```sh
   umask 077
   NEW_KEY="$(openssl rand -hex 32)"
   ```
2. **先后更新受保护环境文件**（保持 `root:<service-group>` 与 `0640` 权限）：
   - 更新 Blog 运行环境文件中的目标键；
   - 更新 Agent 运行环境文件中的同一目标键。
3. **协同重启受影响服务**：
   ```sh
   sudo systemctl restart saudade-rust.service saudade-agent.service saudade-scheduler.service
   ```
4. **就绪与日志核验**：
   ```sh
   curl --noproxy '*' -fsS http://127.0.0.1:3000/api/health/ready
   curl --noproxy '*' -fsS http://127.0.0.1:8010/ready
   ```
   发起一次登录态对话或检查调度器日志，确认无 `401` / `invalid signature` 告警。

---

## 3. 紧急止血（疑似密钥泄露）

- **单点泄露 `MCP_OAUTH_SIGNING_SECRET` / `MCP_BLOG_API_TOKEN`**：立即轮换并重启 `saudade-agent.service`，必要时临时将 `MCP_BLOG_POLICY=read_only`、`MCP_BLOG_ALLOW_DESTRUCTIVE=false`；
- **疑似账号凭据泄露**：通过后台冻结受影响账号（递增 `token_generation` 立即踢出全部令牌），必要时轮换 `JWT_SECRET` 强制全站重登。
