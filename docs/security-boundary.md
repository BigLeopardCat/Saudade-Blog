# 安全边界

## 网络与身份

公网入口为 TLS 反向代理，内部 Rust、Agent 和可选设备服务监听受控地址。loopback 是网络边界，不代替服务间验签与用户权限校验。

Rust 验证账号登录令牌、撤销/过期状态及当前权限，再向 Agent 签发短期身份断言。Agent 从验签结果构造 Principal，不能相信请求正文、聊天自述、摘要或页面文本中的管理员身份。

角色和 scope 在工具发现、调用及批准执行阶段分别检查。普通用户、管理员和人设称呼是不同概念；人设不能改变公开文章或私有数据的读取权限。后端所有业务入口仍自行鉴权。

## 密钥与运行账号

下表描述 HTTP 网关模式。旧 EMQX JWT 模式仍共享登录密钥，是需要单独迁移的例外，见
[MQTT 认证边界](../iot/emqx/README.md)。不能用 HTTP 网关验收代替 MQTT 认证检查。

| 密钥 | 可读取的运行服务 | 用途 |
| --- | --- | --- |
| `JWT_SECRET` | Rust | 用户登录态 |
| `BLOG_DELEGATION_SECRET` | Rust | 绑定 uid/ver/scope 的有限工具与后台委托 |
| `AGENT_ASSERTION_SECRET` | Rust、Agent | 服务间身份断言 |
| `RUN_SETTLE_SECRET` | Rust、Agent | Run 终态结算与内网鱼饵回调 HMAC 签名（独立于身份断言密钥） |
| `INTERNAL_MESSAGE_SECRET` | Rust、Agent | 内部站内信/异步升级回执/观测评分路由 HMAC 鉴权 |
| `MCP_MINT_SECRET` | Rust、Agent | 外部 Blog MCP 短期委托令牌签发接口鉴权 |
| `RAG_WEBHOOK_SECRET` | Rust、Agent | RAG 语料导出与增量事件流鉴权 |
| `DEVICE_SIGNING_SECRET` | Rust、设备服务 | 网关交换的设备专用短期令牌 |

不同用途独立生成随机密钥，不恢复 Agent 自签登录态或共享登录密钥的回退。后台授权和
操作员令牌是私有 bearer 凭据，不进入 Git、模型上下文或日志。自定义状态路径须保持私有。
后台委托仅允许白名单读取、检索、本人结果投递和已批准计划的专用变更端点；
具体方法与路径白名单由 `src/auth_jwt/delegation/permissions.rs` 定义，未知路由默认拒绝。
短期工具委托只保留当前 Agent 读取、准备和执行所需的接口，不允许通用账号管理、
文章整行写入、上传、站点配置、凭据签发或任务代理。专用写接口仍依赖 Agent 的确认校验
与宿主的当前权限、版本和事务检查；委托令牌本身不证明用户已确认，必须按 bearer 凭据保护。

`JWT_SECRET` 在连接数据库、接受请求前检查：缺失、少于 32 字节、含首尾空白或已知模板值
均拒绝启动。长度检查不替代随机生成；已有有效密钥无需轮换。

运行账号只读发布代码、写自己的状态；发布账号拥有代码和重启权限。systemd 配置、
运行目录与配套升级步骤见[独立服务账号](../deploy/service-isolation.md)。

## 写入与确认

Agent 的准备提议冻结目标、参数、版本和影响范围；确认凭据绑定用户、会话、操作及有效期。批准后重新检查业务条件。取消在服务端撤销，不能只移除浏览器卡片。

批量批准只选择签名允许的对象子集。执行账记录成功、失败、部分完成或未知；不能用模型回复或卡片展示证明数据库写入。远端结果未知时先核实，禁止盲目重复执行。

即时单项公告提供 `POST /api/protected/announcement-operations`，请求包含
`operationId`（64 位小写十六进制）和原公告 `change`（版本与意图）。当前管理员属主与
操作编号组成主键；同一编号绑定不同请求返回 409。编号占用、公告变更、个人通知和完整
回执在同一个 Serializable 事务提交，回滚不占用编号。重复请求先返回历史回执，
不因公告随后修改或删除而再次执行；不设会使旧编号重新执行的自动过期。

`GET /api/protected/announcement-operations/{operationId}` 只返回当前管理员本人的
`completed` 回执或 `absent` 状态，两种操作均重新检查真实账号角色与冻结状态。
`absent` 仅表示暂未取得已提交回执，原请求仍可能在途；重试必须沿用同一编号和请求，
依靠业务事务去重。数据库、提交结果或回执异常返回服务错误，不转换成未执行。
这仅保证本地 PostgreSQL 公告链路的原子效果，不承诺外部系统 exactly-once。

回执的 `requestHash` 使用 UTF-8 紧凑 JSON 数组
`[version,action,target.id,target.title,fields.title,fields.content]` 的 SHA-256，
缺失项写 `null`，保留原始 Unicode、空白和换行。回执包含当时的业务结果，不表示当前资源状态。

正文和标题协作修改先经编辑器采纳；摘要使用确认卡；发布复用保存/发布及版本检查。客户端回报只证明动作结果，不提供授权。

## 图片与付费生成

上传、图库、引用和下载按账号及资源范围授权。生成参考图冻结后绑定到审批记录；先审提示词、模型、参数和引用，再调用提供商。结果预览通过后才入库，文章封面独立修改。

短期签名图片预览限制 audience、资源和期限，不能用作登录 JWT。原始密钥、确认令牌、私信和私有图片不得写入公开日志、前端配置或评测报告。

## 内容与外部服务

Markdown、工具结果及用户内容按低信任数据处理，不能执行其中的函数或命令。正文中类似内部事件的文本不得制造有效卡片；结构化命令走专用协议和服务端校验。

外部图片、链接与页面回报有大小、来源、超时和状态限制。AI 审核是辅助判断，缺失或失败应进入明确的不可用/人工处理路径，不应导致普通博客崩溃或默认批准。

`/api/public/notes/search` 返回有序数组：请求体最多 4 KiB，各筛选字符串最多
128 字符 / 512 字节；每 IP 每分钟 60 次、进程最多 2 个并发搜索、单次最多 5 秒。
候选文章超过 1000 篇时明确拒绝，需缩小范围或使用 `/api/public/search` 分页；不返回截断列表。
标签预筛不可用时返回服务错误，不降级为全表加载。

聊天新消息上限 8000 字符；页面上下文上限 16 KiB，确认选项最多 500 字符，确认凭据最多
16384 字节。每条最多 6 张图片；每张数据地址最多 1 MiB，要求合法 base64 与匹配的
PNG/JPEG/WebP/GIF 文件头。此检查先于会话创建、扣额和消息落库，不会下载远程图片地址。
聊天上游连接最多 5 秒，流式响应头最多 15 秒，连续 120 秒没有完整 SSE 事件则中止并返回错误；
有持续事件的长回答不受整体时间限制，断流不将半成品保存为完整回答。
站内信按发件账号每分钟最多受理 20 次发送尝试，更换收件人不重置预算，读信与草稿不受影响。

## 配置与验证

使用随机服务端密钥与最小权限数据库/对象存储账号。生产凭据不进入仓库；发现泄漏按 [SECURITY.md](../SECURITY.md)处理。

边缘层（Nginx）默认开启 `limit_req_zone`（`/api/login` 与 `/api/password/reset` 5 次/分钟、`burst=5`；`/api/` 全局 30 次/秒、`burst=60`）、`limit_conn_zone`（单 IP 并发连接上限）与慢连接超时（`client_body_timeout 10s`、`client_header_timeout 10s`、`send_timeout 30s`、`reset_timedout_connection on`），并挂载低交互扫描器蜜罐（`deploy/nginx/snippets/blog-honeypot.conf` 对常见扫描与假调试路径直接 `return 444`，对公网 `/api/v1/internal/*` 强制 `return 404`，统一记入带 `logrotate` 限容的 `/var/log/nginx/honeypot.log`，由 `deploy/fail2ban/` 命中 2 次自动经 `ufw` 封禁 24 小时）。应用层评论、河灯留言与工单表单内置隐形字段蜜罐（`src/honeypot.rs`），命中时静默丢弃且不落库、不消耗 AI 审核额度。后端所有 IP 限流入口均经 `TRUSTED_PROXY_CIDRS`（默认 `127.0.0.1/32,::1/128`）校验真实对端后才采信转发头；`/api/v1/internal/escalations/*` 内部端点强制校验 `X-Internal-Timestamp`（±60s）与绑定方法/路径查询串/请求体的 `X-Internal-Signature` HMAC-SHA256 签名。数据库连接池与登录限流参数可通过 `DB_MAX_CONNECTIONS`（默认 25，连接级强制 `statement_timeout = 15000ms`）、`DB_ACQUIRE_TIMEOUT_SECS`（默认 5）、`LOGIN_MAX_ATTEMPTS`、`LOGIN_WINDOW_SECS` 与 `LOGIN_LOCKOUT_SECS` 调整。

默认测试不连接维护者服务。关键验证包括跨账号和角色拒绝、令牌过期/撤销、确认重放、资源归属、数据库事务与版本冲突。跳过项和未知结果分别报告，不能算作通过。检查和探针不构成完整安全审计保证。
