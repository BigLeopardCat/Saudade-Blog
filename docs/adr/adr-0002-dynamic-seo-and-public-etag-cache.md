# ADR-0002：数据库单源动态 HTML/SEO 注入与 `/api/public/*` 弱 ETag 缓存

- **状态**：已采纳并全量落地
- **关联文档**：[architecture.md](../architecture.md)、[configuration.md](../configuration.md)

## 背景

纯静态 SPA 的 `index.html` 难以在运行时随后台「站点设置」更新站点标题、简介、署名与 canonical 元数据；同时公开读接口（文章列表、详情、分类标签、概览）高频访问会重复消耗带宽与序列化开销。

## 决策

1. **PostgreSQL `web_info` 作为站点元数据单真源**：
   - 站点标题、简介与署名统一存于 `web_info`，由 Rust 后端 `GET /_site/index.html` 在请求期动态注入 `index.html` 的 `<title>`、Open Graph / JSON-LD 与引导脚本；
   - `/rss.xml`、`/llms.txt`、`/article/{id}.md` 与 `Link: rel="canonical"` 响应头同源生成，后台保存即时生效，无需重编前端；
   - 仓库源码中禁止硬编码个人站点名称或域名，开源部署通过环境配置与后台设置完全自定义。
2. **公开读接口弱 ETag 中间件**：
   - 对 `/api/public/*` 与 `/api/v1/public/*` 无认证 GET 响应自动计算弱 ETag，并在命中 `If-None-Match` 时返回 `304 Not Modified`；
   - 携带认证头或统计上报类路径自动绕过缓存中间件，防止私有数据串读。
3. **前端按需分包与阅读缓存**：
   - 将统计图表与 Mermaid 渲染器拆分为懒加载 chunk，显著压低首屏包体；文章阅读侧结合短 TTL 并发去重缓存，避免重复拉取元数据。

## 影响

- 兼顾 SPA 交互体验、SEO/GEO 抓取友好度与低带宽开销；
- 弱 ETag 仅节省重复传输带宽，防匿名读放大仍依赖边缘限速（见 ADR-0003）。
