# 备份恢复、边缘限流与快速回滚手册（Runbook）

本手册覆盖 PostgreSQL 备份/恢复演练、Nginx 边缘限流应急处置，以及博客前后端原子回滚流程。

---

## 1. PostgreSQL 备份与恢复演练

> 博客业务库（`DATABASE_URL`）与 Agent 状态库（`CHECKPOINT_DSN` / `RAG_VECTOR_DSN`）分库隔离，建议每日分别执行逻辑备份并保留校验和。

### 1.1 备份（Custom 格式，支持按表恢复）

```sh
STAMP="$(date +%Y%m%d-%H%M%S)"
pg_dump --format=custom --no-owner --no-privileges \
  --file="<backup-dir>/blog-${STAMP}.dump" "$DATABASE_URL"
sha256sum "<backup-dir>/blog-${STAMP}.dump" > "<backup-dir>/blog-${STAMP}.sha256"
```

### 1.2 独立临时库恢复演练（严禁直接覆盖生产库）

```sh
sha256sum --check "<backup-dir>/blog-${STAMP}.sha256"
createdb saudade_restore_drill
pg_restore --no-owner --no-privileges --dbname=saudade_restore_drill \
  "<backup-dir>/blog-${STAMP}.dump"
psql -d saudade_restore_drill -c "SELECT count(*) FROM notes; SELECT count(*) FROM users;"
dropdb saudade_restore_drill
```

---

## 2. Nginx 边缘限流调优与应急封禁

标准模板（`deploy/nginx/blog.conf.template` 与 `deploy/docker/nginx-main.conf`）默认配置：
- `saudade_auth`（`/api/login`、`/api/register`、恢复码重置）：`5r/m`，`burst=5 nodelay`；
- `saudade_api`（`/api/`、`/mcp`）：`30r/s`，`burst=60 nodelay`；
- `saudade_conn`：单 IP 并发连接限制；统一返回 `429`。

**应急排查与封禁步骤**：
1. 统计最近 429 / 401 高频来源 IP：
   ```sh
   awk '$9 == 429 || $9 == 401 {print $1}' /var/log/nginx/access.log | sort | uniq -c | sort -rn | head -n 20
   ```
2. 确认攻击源非可信代理本身后，在边缘层添加 `deny <ip>;` 并热重载：
   ```sh
   sudo nginx -t && sudo systemctl reload nginx
   ```
3. 若接入上游 CDN / 负载均衡，同步核对 Blog 与 Agent 的 `TRUSTED_PROXY_CIDRS`，避免所有用户共享同一代理 IP 触发误限流。

---

## 3. 博客后端与前端快速回滚

### 3.1 后端二进制原子回滚

发布前始终保留上一稳定二进制备份 `<deploy-dir>/saudade_blog_bin.prev`：

```sh
cp -p <deploy-dir>/saudade_blog_bin.prev <deploy-dir>/saudade_blog_bin.rollback
mv -Tf <deploy-dir>/saudade_blog_bin.rollback <deploy-dir>/saudade_blog_bin
sudo systemctl restart saudade-rust.service
curl --noproxy '*' -fsS http://127.0.0.1:3000/api/health/ready
```

### 3.2 前端静态目录回滚

切换上一版本构建产物目录并重载 Nginx（无需重启 Rust 后端），确认 `/_site/index.html` 与 `/site-tours.json` 返回 `200 OK`。
