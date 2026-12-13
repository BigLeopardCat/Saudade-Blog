<div align="center">

# Saudade Blog

**English** · [简体中文](README.zh-CN.md)

[![Build and checks](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml/badge.svg?branch=main)](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml)
[![Latest release](https://img.shields.io/github/v/release/BigLeopardCat/Saudade-Blog?label=release&color=2563EB)](https://github.com/BigLeopardCat/Saudade-Blog/releases/latest)
[![Rust 1.92+](https://img.shields.io/badge/Rust-1.92%2B-CE422B?style=flat&logo=rust&logoColor=white)](Cargo.toml)
[![React 19 + Vite](https://img.shields.io/badge/React_19-Vite-61DAFB?style=flat&logo=react&logoColor=111827)](frontend/package.json)
[![Code license: GPL-2.0-or-later](https://img.shields.io/badge/code-GPL--2.0%2B-64748B?style=flat)](LICENSE)

[![Live demo](https://img.shields.io/badge/-Live_demo-7C3AED?style=for-the-badge)](https://saudade.site/)
[![Documentation](https://img.shields.io/badge/-Documentation-4F46E5?style=for-the-badge)](docs/en/README.md)
[![Wiki tutorials](https://img.shields.io/badge/-Wiki_Tutorials-0D9488?style=for-the-badge)](https://github.com/BigLeopardCat/Saudade-Blog/wiki)
[![Engineering cases](https://img.shields.io/badge/-Engineering_cases-475569?style=for-the-badge)](docs/en/engineering-cases.md)

</div>

A self-hosted personal blog and content platform built for single-host production reliability — combining version-aware publishing, media & album management, dynamic SEO/GEO feeds, reader interactions, and optional **LangGraph v2** agent workflows.

The backend uses **Rust / Axum / SeaORM / PostgreSQL**; the frontend uses **React / TypeScript / Vite / Ant Design**. The blog owns all business data, authentication, RBAC, and database transactions; the separate [Saudade Blog Agent](https://github.com/BigLeopardCat/saudade-blog-agent) supplies model execution, Hybrid RAG, DBOS background scheduling, and the Live2D chat widget.

> **Open-source isolation**: All site-specific branding (`VITE_SITE_*`, `SITE_*`), domains, and credentials are injected strictly at build/runtime via environment variables — never hardcoded in source, so forks and contributor PRs build cleanly with neutral defaults.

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
| **Publishing & Taxonomy** | Markdown editor, version-aware drafts/publish flows, cover focal cropping, categories, and two-level tags |
| **Dynamic SEO & GEO** | PostgreSQL-backed `/rss.xml`, `/llms.txt` index, `/article/{id}.md` raw Markdown endpoints, Schema.org JSON-LD (`WebSite` / `Blog` / `BlogPosting`), Open Graph, and dynamic `robots.txt` |
| **Media & Gallery** | Local persistent storage or optional Cloudflare R2, nested folders, reference-fenced safe deletion, and two-stage approved AI image generation |
| **Reading & Community** | Full-text search, comments, guestbook (River Board), announcements, reader accounts, notifications, and private messages |
| **Optional Agent v2** | Unified `/api/v1/*` BFF, scoped delegation tokens (`Scope::Tools` / `Scope::Background`), 3-tier HITL SSE proxy, HMAC RAG webhooks, and live DBOS schedule controls |
| **Operations & Security** | Reproducible CI releases, prebuilt Docker/native bundles, isolated service accounts, `Idempotency-Key` deduplication, and automated backup/recovery drills |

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
- **Native SSE & RAG webhooks**: `/api/v1/chat/{stream,approval}` proxy LangGraph v2 SSE streams and HITL resume flows; public article mutations emit HMAC-SHA256 webhooks for sub-second RAG refresh.
- **8-contract cross-repo E2E gate**: Every CI run builds both services against disposable PostgreSQL 16 and verifies chat streaming, HITL approve/reject, RBAC, idempotency replay/409, concurrency backpressure, RAG HMAC webhooks, article draft/edit, and gallery reference protection.

---

## Quick start (local development)

Requires **Rust 1.92+**, Node (**see [.node-version](.node-version)**), and **PostgreSQL 16**:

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
