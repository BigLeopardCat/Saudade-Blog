<div align="center">

# Saudade Blog

**A self-hosted personal blog & content platform engineered for long-term single-host reliability**

Rust Edition 2024 + React 18 + PostgreSQL 16 · Optional LangGraph Agent & OAuth 2.1 MCP integration

**English** · [简体中文](README.zh-CN.md)

[![Build and Deploy](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml/badge.svg?branch=main)](https://github.com/BigLeopardCat/Saudade-Blog/actions/workflows/deploy.yml)
[![Rust 2024](https://img.shields.io/badge/Rust-Edition_2024-CE422B?style=flat&logo=rust&logoColor=white)](Cargo.toml)
[![React 18 · Vite 8](https://img.shields.io/badge/React_18-Vite_8-61DAFB?style=flat&logo=react&logoColor=0f172a)](frontend/package.json)
[![PostgreSQL 16](https://img.shields.io/badge/PostgreSQL-16-4169E1?style=flat&logo=postgresql&logoColor=white)](docs/en/architecture.md)
[![License: GPL-2.0+](https://img.shields.io/badge/License-GPL--2.0%2B-64748B?style=flat)](LICENSE)

[Live Demo](https://saudade.site/) · [Quick Start](#quick-start) · [Architecture](#architecture) · [Docs](docs/en/README.md) · [Engineering Cases](docs/en/engineering-cases.md) · [Companion Agent](https://github.com/BigLeopardCat/saudade-blog-agent)

</div>

---

## Preview

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/readme/blog-home-en.jpg" alt="Saudade Blog Homepage" />
      <br />
      <sub><b>Homepage</b> · Large-cover article cards, two-level color tags, search & Live2D mascot</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/readme/lingyue-chat-en.jpg" alt="Optional AI Assistant with RAG Citations" />
      <br />
      <sub><b>Optional AI Assistant</b> · Live tool steps, grounded HNSW RAG & clickable source citation chips</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/readme/article-mermaid.jpg" alt="Article Detail and Immersive Reading Mode" />
      <br />
      <sub><b>Long-Form & Immersive Reading</b> · Full titles, structured overview, sticky TOC, one-click immersive mode & zoom/pan Mermaid</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/readme/community-board.jpg" alt="Moonlit River Lantern Guestbook" />
      <br />
      <sub><b>River Lantern Guestbook</b> · Interactive night-lake lantern board alongside talks, comments & Dredge-inspired fishing</sub>
    </td>
  </tr>
</table>

> Live screenshots from [saudade.site](https://saudade.site/). The core blog runs standalone with **zero AI dependencies**; Agent, Cloudflare R2, moderation, image generation, DBOS scheduling, and IoT are strictly opt-in.

---

## Highlights

- **Immersive Reading & Modern Authoring**: Version-aware Markdown drafts/publishing, cover focal cropping with text overlay, taxonomy color picker, one-click immersive reading mode, and interactive zoom/pan fullscreen Mermaid diagrams.
- **Database-Backed Dynamic SEO/GEO & Lean First Paint**: Site title, description, and author live in PostgreSQL (`web_info`) and are injected dynamically into `index.html`, `/rss.xml`, `/llms.txt`, and `/article/{id}.md` at request time with zero rebuilds. Public reads use weak-ETag `304` caching; `React.lazy` + Vite 8 Rolldown vendor splitting keeps the entry bundle at **71.6 kB**.
- **Fast Full-Site Search & Safe Media Gallery**: PostgreSQL 16 `pg_trgm` GIN + composite indexes power public aggregate search, UserCenter inbox search, and unified 12-domain Admin search. Supports local storage or optional Cloudflare R2, nested folders, and reference-fenced deletion.
- **Community & Interactive Polish**: Article comments (with admin direct replies and anchor offset protection), redesigned River Board guestbook, talks, Markdown announcement modals, reader inbox/favorites, and a Dredge-inspired fishing minigame.
- **Defense-in-Depth Security & Atomic Deploys**: Unified `/api/v1/*` contract with `Idempotency-Key` deduplication, domain-isolated HMAC secrets, trusted-proxy IP checks, Nginx edge rate limits, low-interaction scanner honeypots with `fail2ban` auto-ban, form shadow-drop honeypots, and public `404` isolation on `/api/v1/internal/*`. CI runs Rust 2024 strict Clippy, real PG16 integration tests, 3-shard Playwright E2E, 8 cross-repo contract drills, and atomic symlink/binary rollback deployment.

---

## Architecture

The blog host exclusively owns all business data, RBAC, and transactions. The companion [Saudade Blog Agent](https://github.com/BigLeopardCat/saudade-blog-agent) integrates strictly through `/api/v1/*` and short-lived scoped delegation tokens.

```mermaid
flowchart LR
    UI["React 18 + Ant Design"] --> Nginx["Nginx · TLS · Rate Limit"]
    Nginx --> Rust["Rust 2024 / Axum Host Gateway"]
    Rust <--> PG[("PostgreSQL 16")]
    Rust --> Media["Local Gallery / Optional R2"]
    Rust <-->|"HMAC Assertion + Scoped Delegation"| Agent["Optional LangGraph Agent"]
    Agent <-->|"Outbox Incremental Events"| PG
```

| Repository | Ownership | Stack |
| :--- | :--- | :--- |
| **`Saudade-Blog`** (this repo) | Business data, auth & RBAC, `/api/v1/*` BFF, dynamic SEO/GEO, web UI, atomic deploy | Rust 2024 · Axum · SeaORM · React 18 · Vite 8 |
| **[`saudade-blog-agent`](https://github.com/BigLeopardCat/saudade-blog-agent)** (optional) | LangGraph async Run runtime, single-track Hybrid RAG, OAuth 2.1 MCP Server, DBOS scheduler, Live2D widget | Python 3.12 · FastAPI · LangGraph · `pgvector` · MCP |

---

## Project Structure

```text
Saudade-Blog/
├── src/
│   ├── routes/v1/          # Unified /api/v1/* domain endpoints, search, Run proxy & Outbox
│   ├── auth_jwt/           # JWT/HttpOnly auth and per-scope delegation allowlists
│   └── entity/             # SeaORM database entities
├── frontend/
│   ├── src/                # React 18 + TypeScript app (route & heavy-modal lazy loading)
│   ├── tests/              # 60 contract suites + 50 Vitest files + Playwright E2E
│   └── widget.lock.json    # Pinned chat widget revision & subtree tree-hash lock
├── scripts/
│   ├── migration/pg/       # Numbered PostgreSQL 16 migrations (incl. 0054 search indexes, 0055 chat prefs)
│   ├── deploy/             # R2 packaging & atomic symlink/binary rollback scripts
│   └── dev/verify.sh       # Unified local verification entrypoint
├── deploy/                 # Docker Compose installer, Nginx templates & systemd sandboxing
└── docs/                   # Architecture, ADRs, Runbooks, OpenAPI 3.1 spec & Wiki
```

---

## Quick Start

### Option 1: Docker One-Command Install (Recommended)

Requires Linux, Git, Docker Engine, and Docker Compose 2.30+:

```sh
git clone --branch main https://github.com/BigLeopardCat/Saudade-Blog.git
cd Saudade-Blog
bash deploy/install.sh --site-url http://localhost:8080
```

> Binds `127.0.0.1:8080` by default. See [deploy/README.md](deploy/README.md) and [docs/en/getting-started.md](docs/en/getting-started.md) for optional Agent, scheduler, and TLS options.

### Option 2: Local Development

Requires **Rust 1.100+ (Edition 2024)**, Node (see [.node-version](.node-version)), and **PostgreSQL 16**:

```sh
# 1. Clone and configure environment
git clone https://github.com/BigLeopardCat/Saudade-Blog.git
cd Saudade-Blog
cp .env.example .env
# Fill DATABASE_URL, random JWT_SECRET, SITE_URL and apply migrations per docs/en/getting-started.md

# 2. Start Rust backend
cargo run

# 3. Fetch pinned chat widget and start Vite dev server
cd frontend
npm ci
npm run fetch:widget
npm run vendor:live2d
npm run dev
```

<details>
<summary><b>Local verification & cross-repo contract checks</b></summary>

```sh
./scripts/dev/verify.sh --frontend
```

- **API Contract SSOT**: [docs/v2-api-contract.md](docs/v2-api-contract.md), [docs/openapi.yaml](docs/openapi.yaml), and [docs/route-inventory.txt](docs/route-inventory.txt).
- **8-Contract Cross-Repo E2E**: Every CI run boots both repositories against disposable PostgreSQL 16 to verify streaming, HITL approve/reject, RBAC, idempotency replay/409, backpressure, RAG HMAC webhooks, draft authoring, and gallery reference protection.

</details>

---

## Documentation

| Looking for | Start here |
| :--- | :--- |
| English guides & setup | [English Docs](docs/en/README.md) · [Getting Started](docs/en/getting-started.md) · [Architecture](docs/en/architecture.md) · [Engineering Cases](docs/en/engineering-cases.md) |
| Operations & deployment | [Deploy Hub](deploy/README.md) · [Configuration](docs/configuration.md) · [Runbooks](docs/runbooks/README.md) · [Troubleshooting](docs/troubleshooting.md) |
| API & security specs | [Unified `/api/v1/*` Contract](docs/v2-api-contract.md) · [Security Boundary](docs/security-boundary.md) · [ADRs](docs/adr/README.md) |
| Contributing & releases | [CONTRIBUTING.md](CONTRIBUTING.md) · [ROADMAP.md](ROADMAP.md) · [CHANGELOG.md](CHANGELOG.md) · [SECURITY.md](SECURITY.md) |

---

## License

Blog code is licensed under [GPL-2.0-or-later](LICENSE); see [THIRD-PARTY.md](THIRD-PARTY.md) for bundled notices. The optional Live2D chat widget code is MIT licensed, while character artwork is governed by the [Agent asset license](https://github.com/BigLeopardCat/saudade-blog-agent/blob/main/frontend/ASSETS-LICENSE.md).
