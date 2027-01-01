# Changelog

只记录用户可感知的版本变化；实现细节见提交与 PR。未发布条目不代表已发布新版本。

## [1.1.0](https://github.com/BigLeopardCat/Saudade-Blog/releases/tag/v1.1.0)（2027-01-01）

配套 [Saudade Blog Agent v1.1.0](https://github.com/BigLeopardCat/saudade-blog-agent/releases/tag/v1.1.0)：

- **Rust Edition 2024、前端首屏瘦身与依赖安全**：后端迁移至 Rust Edition 2024（`clippy -D warnings` 零告警）；前端对个人中心、聚合搜索、聊天 Markdown 解析器、钓鱼舞台与引导引擎全面实施 `React.lazy` 懒加载与 Vite 8 Rolldown 稳定分包（`index.js 71.6 kB`），修复 `minimatch ^11.0.25` 安全漏洞并同步锁定 Agent 看板娘挂件（新增可点击来源引用胶囊）。
- **PostgreSQL 16 索引加速与全域检索**：新增迁移 `0054_perf_search_indexes.sql`（14 个 `pg_trgm` GIN + 12 个复合/局部 B-tree 索引），上线个人中心消息检索与后台 12 域统一搜索（并修复后台检索弹窗焦点循环）。
- **阅读、编辑与社区体验重设计**：文章详情页新增沉浸阅读模式、原生可拖拽/缩放/全屏 Mermaid 画布与封面文字叠加，消除直达文章页时的 SSR 语义壳首屏闪屏并移除封面加载前的紫色占位底板；分类/标签接入选色盘与 PATCH 更新；河灯留言板深度重设计；公告弹窗支持 Markdown 渲染；CI/CD 落地原子软链与上一版二进制自动回滚及固定 SSH 主机密钥校验。
- **安全纵深与边缘防护加固**：拆分独立 `RUN_SETTLE_SECRET` 隔离内部结算与身份断言密钥；按 `Scope::Background` / `Scope::Steward` 收窄后台委托白名单并缩短有效期至 14 天；内部升级/预审端点升级为带时间戳防重放的端点级 HMAC-SHA256；全量收敛 IP 提取至可信代理校验 `client_ip_from_connect`；Nginx 模板补齐 `limit_req` / `limit_conn` 边缘限速与慢连接超时。
- **异步运营协作与 0-Token 预审底座（ADR-0043）**：新增 `/api/v1/internal/escalations/*` 内部预审与超时归档接口，支撑低风险额度申请的确定性白名单自动化流转与完整审计回执。
- **交互式微聚光灯引导与渔帆暗涌式钓鱼玩法**：重构全站导览为 `useSpotlightTracker` + 声明式显形协议（`site-tours.json` 单真源）；钓鱼小游戏升级为 3–5 环同心圆盘（防剧透随机环数、加速指针、缩短窗口与高对比度鱼篓/猫顺走面板）。
- **前端 `/api/v1/*` 收敛与入口文档重构**：全量清理前端对旧 `/api/protect*` 接口的业务依赖（含个人中心、看板娘历史与回滚），补齐评论锚点防偏移、文档契约单一事实源治理与中英文入口 README 重构。

## [1.0.0](https://github.com/BigLeopardCat/Saudade-Blog/releases/tag/v1.0.0)（2026-12-20）

首个生产稳定正式版本（配套 [Saudade Blog Agent v1.0.0](https://github.com/BigLeopardCat/saudade-blog-agent/releases/tag/v1.0.0)）：

- **统一 `/api/v1/*` 宿主网关与异步 Run 代理**：新增 `/api/v1/chat/runs*` 可续传 SSE 网关（`202 Accepted`、`Last-Event-ID` 续传、取消与审批恢复）与终态回写 `/api/v1/internal/runs/{id}/settle`；开放 Outbox 领域事件 `/api/v1/internal/events`、MCP 委托签发 `/api/v1/internal/mcp/mint-delegation` 与管理员评论直复 `/api/v1/admin/comments/{id}/reply`。
- **数据库单源动态 SEO 与规范链接**：站点全称、简介与署名统一存于 PostgreSQL `web_info`，由 Rust `GET /_site/index.html` 请求期动态注入 `index.html` 元信息与 JSON 引导，后台「站点设置」保存即实时同步至网页、`/rss.xml` 与 `/llms.txt`（无需重编前端）；补齐规范 `Link: rel="canonical"` 响应头与 `www`/尾斜杠 301 归一化。
- **全栈性能与缓存优化**：Rust 新增 `/api/public/*` 弱 ETag + `304 Not Modified` 缓存中间件；前端实现统计图表与 Mermaid 插件按需分包（统计页主包 `1,403 KB → 13 KB`）、文章阅读 LRU/SWR 缓存与全局站点元数据并发去重 TTL 缓存。
- **后台与前端体验修复**：修复 `/dashboard/comments` 渲染崩溃、后台文章列表与说说布局重叠、侧边栏客服工作台图标重复、置顶公告弹窗裁切；公开页面与看板娘支持中英文切换与跨标签页同步。
- **质量与交付门禁**：60 组前端契约测试 + 40 组 Vitest 单测（278/278）+ Playwright 浏览器测试 + Rust 路由快照与 PostgreSQL 集成测试 + `npm audit` 0 漏洞全绿。

## [0.3.0](https://github.com/BigLeopardCat/Saudade-Blog/releases/tag/v0.3.0)（2026-11-19）

- 统计接口返回滚动窗口及分月子集的最高日阅读和全部并列日期，避免由 Agent 猜测高峰。
- 为可选 scheduler 启用初始化完成后的进程健康检查，修复 Compose 等待启动失败。
- 聊天按轮次区分用户消息已接收状态，后台任务报告在历史加载失败后可重新获取及确认已读。
- 文章目录与 Agent 检索使用一致的 Markdown 标题名称，带制表符和结束井号的标题也能按名称定位正文。
- 公开 RAG 语料在文章变更事务中维护版本与大小。分页只读取所选正文，版本过期时返回冲突。已有数据库须在切换宿主前执行 [0039 迁移](docs/deployment-and-ops.md#postgresql)。

- 新增四款樱花场景、独立主题切换、精选相册与文章分段预览，改善卡片、搜索、公告置顶和阅读侧栏。
- 一键安装支持自定义首个站长账号、非 root nginx 与私有 TLS。Compose 使用 [Agent 运行时锁](deploy/docker/agent.lock.json) 中的完整提交。
- 提供经安装和恢复验证的 Linux amd64 容器包、原生二进制与可移植前端包，附完整源码、构建环境及 SHA-256。
- 完善中文部署、配置、功能教程与界面配图；RAG 语料接口说明统一为中文。

## 0.2.0

- 公告写入支持按管理员和稳定操作编号原子去重、保存与查询历史回执；同一批准重试不会重复发布或投递个人通知。

- 聊天生图卡支持人工编辑后重新预览与签名；聊天上传图片可作为参考图，旧版本不会被重复批准。

- 定时任务结果在原会话主动汇报并保存为会话记忆；标题和会话列表显示持久化未读提示，关闭后重新打开可补报。

- 修复 R2 文章封面在预览正常时裁剪窗口无法加载的问题。
- Rust、Agent 和后台任务支持独立服务账号、外部状态目录和 systemd 沙箱。
- 写入准备区分目标缺失、名称不唯一和读取失败，避免将数据库故障叙述为未找到内容。
- 宿主磁盘诊断附带操作系统观测的文件系统设备编号，支持识别共享文件系统的挂载点；无法观测时保留未知。
- 健康诊断沿用聊天的默认 Agent 地址，避免服务正常运行却显示未配置；显式空地址仍不发起探测。
- 生图完成后在对话框独立补报，关闭网页后重新打开也能领取结果；生成图片保存位置可选，默认本地，重复事件与保存审批不会重复落库。
- AI 成图先保留到本地图库，避免远端存储不可用阻塞保留；仍可通过图库移动到 R2。
- 归档按轻量元数据分页并展示真实文章总数；说说按游标加载，旧链接直接定位单条，加载和失败不再显示为空。
- 页脚区分部署者版权与项目来源署名；修复 SPA 元数据重复、私有页面索引策略与分类站点地图链接。
- 图库文件夹、图片详情、元数据与封面展示；管理员 AI 生图提供参数审阅与结果入库两阶段批准。
- Agent 参与文章标题、正文和摘要编辑，可在当前编辑页继续保存与发布。
- 聊天支持任务进度、暂停接续、执行中补充要求、批量确认和完整图片预览。
- 聚合搜索、通知与信箱交互、登录过期处理及后台滚动和侧边栏体验优化。
- Rust 优雅停机等待已批准生图结果保存；公共 CI 覆盖数据库、TypeScript 与浏览器行为。
- 修复刷新时残留忙碌标记中断聊天初始化，以及入口重复构造流控制器影响任务接续。
