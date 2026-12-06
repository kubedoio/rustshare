<p align="center">
  <img src="docs/assets/branding/elembra-mark.svg" alt="Elembra logo mark" width="88" />
</p>

<h1 align="center">Elembra</h1>

<p align="center">
  <strong>A self-hosted workspace for durable team memory — files, notes, chat, and permission-aware AI in one governed place.</strong>
</p>

<p align="center">
  <a href="https://github.com/kubedoio/rustshare/actions/workflows/ci.yml"><img src="https://github.com/kubedoio/rustshare/actions/workflows/ci.yml/badge.svg" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue.svg" alt="Apache 2.0 license" /></a>
  <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/rust-1.97.1-orange.svg" alt="Rust 1.97.1" /></a>
  <img src="https://img.shields.io/badge/status-Public%20Preview-yellow.svg" alt="Public Preview" />
</p>

<p align="center">
  <a href="#quickstart">Quickstart</a> ·
  <a href="docs/">Docs</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

> **A note on the name:** the GitHub repository is still named `rustshare` for historical reasons; the product is **Elembra**.

> [!NOTE]
> Elembra is in **Public Preview**: early, actively evolving, and not yet intended for production use. Feedback, testing, and first contributions are welcome.

<img src="docs/assets/screenshots/dashboard.png" alt="Elembra dashboard showing the application sidebar, workspace metrics, recent activity, and quick actions" width="100%" />

*One workspace for the files, notes, conversations, and context a team needs to keep.*

Most knowledge tools split storage, notes, chat, and AI into separate products with separate permissions. Elembra treats them as one governed workspace: content stays in storage you control, access decisions stay explicit, and AI is an additive layer rather than a second way in.

## What Elembra is

- **Durable files.** Folders, uploads, versions, and restore backed by content-addressed object storage.
- **Markdown notes.** An editor with autosave, public sharing, and direct opening from the file browser.
- **Signed chat.** Buzz-backed conversations with browser-held keys and their own authorization boundary.
- **Permission-aware memory.** Search and cited Ask over the files, notes, and chat you are already allowed to read.

## Why teams choose it

- **Sovereignty by default.** Run it on one Linux host with Docker Compose; metadata stays in your PostgreSQL and content in your S3-compatible storage.
- **Permissions you can explain.** Internal grants, groups, and public links are explicit, revocable, and enforced by the Application that owns the data.
- **AI without a second door.** Retrieval reauthorizes at the source before content is used, so Ask cannot become an unauthorized access path.
- **One workspace, clear ownership.** Files, Notes, Chat, and Memory share identity and context while each keeps its own data, permissions, and release path.

## Feature tour

| Files and notes | Sharing and memory |
|:---:|:---:|
| <img src="docs/assets/screenshots/files.png" alt="Elembra file browser with folder tree, list view, and upload controls" width="100%" /> | <img src="docs/assets/screenshots/sharing.png" alt="Elembra share dialog listing people and groups with access and their permission levels" width="100%" /> |
| **Built for daily work.** Drag-and-drop upload, folder navigation, version history, and restore in a fast web UI. | **Sharing you can explain.** Grant individuals or groups, adjust permission levels, and revoke access at any time. |
| <img src="docs/assets/screenshots/note-editor.png" alt="Elembra markdown note editor with formatting toolbar and autosave indicator" width="100%" /> | <img src="docs/assets/screenshots/ask.png" alt="Elembra Ask view returning a cited answer with links to authorized source documents" width="100%" /> |
| **Knowledge where it lives.** Write Markdown notes that autosave, open from the file browser, and publish read-only when needed. | **Answers with citations.** Ask across authorized sources and open the note or file that supported the answer. |

## Quickstart

Prerequisites: Docker Engine with the Compose plugin, Git, and at least ~20 GB of free disk (the supported Alpha baseline is 50 GiB).

```bash
git clone https://github.com/kubedoio/rustshare.git
cd rustshare
cp .env.example .env
./scripts/pre-flight.sh
docker compose up -d
```

The first build compiles the frontend and backend, so give it several minutes or more depending on hardware; wait for the stack to report healthy with `docker compose ps`, then open **http://localhost**.

**Record the admin password immediately.** It is generated once at first boot and does not survive container recreation — retrieve it with `scripts/read-bootstrap-password.sh "$(docker compose ps -q backend)"`, or set `RUSTSHARE_ADMIN_PASSWORD` in `.env` before first start for a durable credential. The default admin account is `admin@localhost`.

The Compose quickstart is validated on Ubuntu 22.04 LTS, Ubuntu 24.04 LTS, and Debian 12. It is a source-build path for local evaluation; for the supported first-use deployment with published images, follow the [Customer Alpha Operations Runbook](docs/runbooks/customer-alpha.md), and see [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for production details.

Tried it and hit a wall? [Open an issue](https://github.com/kubedoio/rustshare/issues) with what you ran and what happened — early feedback is shaping the beta. Please remove passwords, tokens, and customer data first.

## Architecture

<img src="docs/assets/branding/architecture.svg" alt="Elembra architecture diagram showing the web client, Platform Core, first-party Applications, PostgreSQL, and S3-compatible object storage" width="100%" />

- **Platform Core plus Applications.** Shared identity, tenant, and group context, while Files, Notes, Chat, and Memory each own their data, APIs, and authorization.
- **Content-addressed storage.** Durable blobs and immutable versions live in S3-compatible object storage with backend-mediated integrity checks.
- **Bounded cross-Application access.** References travel as `ResourceRef` values and are reauthorized at the owning Application before content is materialized.

Read the full design in [docs/architecture/elembra-platform.md](docs/architecture/elembra-platform.md).

## Status and roadmap

The controlled Alpha currently supports a single Linux host with Docker Compose, PostgreSQL, and RustFS-compatible object storage.

| State | What you can rely on |
|---|---|
| **Available** | Files and folders with versions and restore; Markdown notes with public sharing; internal, group, and public links; audit visibility; self-hosted single-host deployment. |
| **Preview** | Chat powered by Buzz; Memory search and cited Ask when an LLM provider is configured; the desktop sync CLI and daemon. |
| **In progress** | Hosted beta readiness, production OIDC validation evidence, restore-drill evidence, and monitoring/alerting. |
| **Planned** | Mobile apps, Kubernetes/Helm deployment, and broader connectors. |

The desktop client is currently a CLI plus background daemon, not a finished GUI app — start with [apps/desktop/docs/CLI_USAGE.md](apps/desktop/docs/CLI_USAGE.md). For the detailed state and remaining release gates, see [docs/STATUS.md](docs/STATUS.md), [docs/FRONTEND_STATUS.md](docs/FRONTEND_STATUS.md), and the [roadmap](ROADMAP.md).

## Who it's for

- Platform, internal IT, and infrastructure teams that must keep company knowledge on systems they control.
- MSPs and technical SMBs with real permission, offboarding, and audit requirements.
- Security-conscious teams evaluating a self-hosted alternative to scattered file, note, and chat tools.
- Teams that want AI assistance grounded in their own authorized content — not a separate data silo.

## Who it's not for

- Consumers looking for free cloud storage or a Dropbox/Nextcloud replacement.
- Teams that need a finished, hosted, zero-operations product today.
- Live office-suite editing, autonomous AI that changes permissions or deletes content, or a plugin marketplace.

## Documentation and contributing

Everything lives in [`docs/`](docs/): [architecture](docs/architecture/elembra-platform.md), [deployment](docs/DEPLOYMENT.md), [status](docs/STATUS.md), and [agent guides](docs/agent-guides/) for LLM-assisted work. Development setup, tests, and the DCO sign-off workflow are in [CONTRIBUTING.md](CONTRIBUTING.md).

## Community

- [Contributing](CONTRIBUTING.md) — Set up your environment, run tests, and submit PRs
- [Support](SUPPORT.md) — Ask questions and report bugs
- [Security Policy](SECURITY.md) — Report vulnerabilities privately
- [Code of Conduct](CODE_OF_CONDUCT.md) — Expected behavior in the community
- [Governance](GOVERNANCE.md) — How the project is run
- [Roadmap](ROADMAP.md) — What's planned and when
- [Changelog](CHANGELOG.md) — Release history and what's new
- [Release Process](docs/release-process.md) — How releases are cut and published
- [Upgrading](docs/upgrading.md) — How to upgrade a running deployment
- [License](LICENSE) — Apache 2.0
