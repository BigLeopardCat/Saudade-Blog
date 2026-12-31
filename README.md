<div align="center">

# Saudade Blog

**English** · [简体中文](README.zh-CN.md)

[![Build and checks](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml/badge.svg?branch=main)](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml)
[![Rust 1.100+ / React 18](https://img.shields.io/badge/Rust_1.100%2B-React_18-CE422B?style=flat&logo=rust&logoColor=white)](Cargo.toml)
[![License: GPL-2.0+](https://img.shields.io/badge/license-GPL--2.0%2B-64748B?style=flat)](LICENSE)

[Live Demo](https://saudade.site/) · [Documentation](docs/en/README.md) · [Engineering Cases](docs/en/engineering-cases.md) · [Wiki](https://github.com/BigLeopardCat/Saudade-Blog/wiki)

</div>

A self-hosted personal blog and content platform built for single-host production reliability — combining version-aware publishing, media & album management, database-backed dynamic SEO/GEO, public read caching, reader interactions, and optional **LangGraph v2.1** agent & MCP workflows.

The backend uses **Rust / Axum / SeaORM / PostgreSQL**; the frontend uses **React / TypeScript / Vite / Ant Design**. The blog owns all business data, authentication, RBAC, and database transactions; the companion [Saudade Blog Agent](https://github.com/BigLeopardCat/saudade-blog-agent) supplies the async Run runtime, Hybrid RAG, OAuth 2.1 MCP server, DBOS background scheduling, and Live2D chat widget.

> **Runtime single source of truth**: Site title, description, and author live in PostgreSQL (`web_info`) and are injected dynamically into `index.html`, `/rss.xml`, and `/llms.txt` at request time (with `SITE_*` / `VITE_SITE_*` fallbacks), keeping source code free of hardcoded branding.

---

## Interface preview

### Blog homepage

![Saudade Blog homepage with navigation, article browsing and the Lingyue mascot](docs/assets/readme/blog-home-en.jpg)

Browse articles, categories, and nested tags, search content, switch English/Chinese UI with cross-tab sync, and open Lingyue from the mascot toolbar in the lower left.

### Lingyue chat

![Lingyue chat with conversation controls, suggested prompts and the message composer](docs/assets/readme/lingyue-chat-en.jpg)

Use suggested prompts to explore the site or read articles together. Signed-in readers can inspect their inbox and favorites; administrators can draft/polish articles, organize the gallery, manage moderation/todos/announcements, and schedule DBOS background checks with native confirmation cards.

> Screenshots show the live public interface at [saudade.site](https://saudade.site/). Articles and user content retain their original language; see the [Wiki tutorials (中文)](docs/wiki/Home.md) for task-by-task guides.

---

## Core capabilities

| Area | Highlights |
| --- | --- |
| **Publishing & Reading** | Markdown editor, version-aware drafts/publish flows, cover focal cropping & text overlay, taxonomy color picker, immersive reading mode, interactive zoom/pan fullscreen Mermaid canvas |
| **Dynamic SEO & GEO** | Runtime DB-backed `index.html` metadata & JSON bootstrap (`GET /_site/index.html`, editable in Dashboard without rebuilds), canonical `Link` headers, `/rss.xml`, `/llms.txt`, `/article/{id}.md`, and Schema.org JSON-LD |
| **Media & Gallery** | Local persistent storage or optional Cloudflare R2, nested folders, reference-fenced safe deletion, and two-stage approved AI image generation |
| **Search & Community** | PostgreSQL 16 `pg_trgm` GIN + composite indexes for public, UserCenter, and unified 12-domain Admin search, comments (with admin reply), redesigned River Board guestbook, talks, Markdown announcements, and inbox |
| **Optional Agent v2.2** | Unified `/api/v1/*` BFF, async `/api/v1/chat/runs*` resumable SSE gateway, Outbox `/api/v1/internal/events` for incremental `pgvector` RAG, scoped delegation & MCP minting, and DBOS schedule controls |
| **Performance & Ops** | **Rust Edition 2024**, weak-ETag `304` public read cache, `React.lazy` + Vite 8 Rolldown vendor splitting (`index.js 71.6 kB`), atomic symlink/binary rollback deploys, pinned SSH `known_hosts`, and `Idempotency-Key` deduplication |

The core blog runs standalone with zero AI dependencies. Agent, R2, moderation, image generation, DBOS scheduling, and IoT are strictly opt-in.

```mermaid
flowchart LR
    Browser["React + Ant Design"] --> Proxy["nginx / TLS"]
    Proxy --> Host["Rust BFF (/api/v1/* + SEO/GEO)"]
    Host <--> DB[("PostgreSQL")]
    Host --> Media["Local Uploads / Optional R2"]
    Host <-->|"X-Agent-Assertion + Scoped Delegation"| Agent["Optional Python Agent v2"]
    Agent <-->|"DBOS Schedules"| Scheduler["Optional DBOS Worker"]
```

---

## Unified `/api/v1/*` contract & cross-repo verification

The Rust backend exposes a consistent REST & SSE surface shared by the web app and [Saudade Blog Agent v2](https://github.com/BigLeopardCat/saudade-blog-agent) (see [v2-api-contract.md](docs/v2-api-contract.md)):

- **Aggregated single-hop reads**: `/api/v1/public/{articles,site-overview}`, `/api/v1/me/{inbox,activity}`, and `/api/v1/admin/{overview,diagnostics,reports,articles,gallery,moderation,accounts,todos,announcements}`.
- **Idempotent writes & transactional safety**: All `/api/v1/*` writes enforce `Idempotency-Key` deduplication ([0042_api_idempotency.sql](scripts/migration/pg/0042_api_idempotency.sql)), RBAC, scoped delegation checks (`src/auth_jwt/delegation/permissions.rs`), and reference-fenced gallery deletion.
- **Async Run SSE & Outbox events**: `/api/v1/chat/runs*` proxy the ADR-0041 decoupled Run lifecycle (`202 Accepted`, `Last-Event-ID` replay, `/cancel`, `/resume`) and settle completed turns via `/api/v1/internal/runs/{id}/settle`; public article changes emit Outbox events (`/api/v1/internal/events`) for incremental `pgvector` indexing.
- **8-contract cross-repo E2E gate**: Every CI run builds both services against disposable PostgreSQL 16 and verifies chat streaming, HITL approve/reject, RBAC, idempotency replay/409, concurrency backpressure, RAG HMAC webhooks, article draft/edit, and gallery reference protection.

---

## Quick start (local development)

Requires **Rust 1.100+**, Node (**see [.node-version](.node-version)**), and **PostgreSQL 16**:

```sh
git clone https://github.com/BigLeopardCat/Saudade-Blog.git
cd Saudade-Blog
cp .env.example .env
```

1. Create a development PostgreSQL database and apply schema migrations per the [English setup guide](docs/en/getting-started.md).
2. Configure `DATABASE_URL`, a random `JWT_SECRET`, and `SITE_URL` in `.env`, then run the backend:

```sh
cargo run
```

3. In another terminal, fetch the pinned chat widget and start Vite:

```sh
cd frontend
npm ci
npm run fetch:widget
npm run vendor:live2d
npm run dev
```

For production installation (Docker Compose 2.30+ or prebuilt Linux amd64 packages), start at [deploy/README.md](deploy/README.md) or the [English setup guide](docs/en/getting-started.md).

---

## Documentation & community

- **Start here**: [English Guide](docs/en/README.md) · [中文文档导航](docs/README.md) · [Wiki Tutorials (中文)](https://github.com/BigLeopardCat/Saudade-Blog/wiki)
- **Architecture & Contracts**: [Architecture](docs/en/architecture.md) · [Unified `/api/v1/*` Contract](docs/v2-api-contract.md) · [Engineering Cases](docs/en/engineering-cases.md)
- **Companion Agent**: [Saudade Blog Agent v2](https://github.com/BigLeopardCat/saudade-blog-agent) · [Agent ADR-0040](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/docs/adr/adr-0040-v2-architecture.md) · [Agent Wiki](https://github.com/BigLeopardCat/saudade-blog-agent/wiki)
- **Contribute**: [CONTRIBUTING.md](CONTRIBUTING.md) · [ROADMAP.md](ROADMAP.md) · [CHANGELOG.md](CHANGELOG.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)

Both repositories use `main` as their primary branch. Issues, discussions, and pull requests in English or Chinese are welcome.

---

## License

Blog code is licensed under [GPL-2.0-or-later](LICENSE); see [THIRD-PARTY.md](THIRD-PARTY.md) for bundled notices. The Live2D chat widget code is MIT licensed, while character artwork is governed separately by the [Agent asset license](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/frontend/ASSETS-LICENSE.md).
