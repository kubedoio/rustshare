# Elembra Roadmap

This document outlines the public roadmap for Elembra (the GitHub repository is
still named `rustshare` for historical reasons). It is a living document that
reflects our current priorities and planned direction, not committed timelines.

## Current Status (Controlled Customer Alpha)

Elembra is in **controlled Customer Alpha qualification** and is **not
production-ready**. The current product is an Application-based sovereign
business-memory workspace with Files, Notes, Buzz-backed Chat, Memory/Search and
permission-aware cited Ask.

The controlled Alpha supports a single Linux host with Docker Engine + Docker
Compose, PostgreSQL, and RustFS-compatible object storage, with externally
terminated HTTPS/WSS. It does not claim Kubernetes, HA, multi-region,
zero-downtime upgrades, production mobile/desktop clients, or enterprise
security certification.

Canonical status and release-gate references:

- [README.md](README.md)
- [docs/STATUS.md](docs/STATUS.md)
- [docs/PRODUCTION_READINESS.md](docs/PRODUCTION_READINESS.md)
- [docs/releases/customer-alpha-gate.yaml](docs/releases/customer-alpha-gate.yaml) —
  authoritative Customer Alpha evidence and decision record

## In Progress

The remaining launch work is the mandatory evidence recorded in
`docs/releases/customer-alpha-gate.yaml`: immutable artifacts and
supply-chain gates, clean install from exact published artifacts,
backup/restore rehearsal, TLS/WSS, OIDC, product/admin smoke including
offboarding, upgrade/recovery, monitoring/alerting, support-bundle review,
cross-tenant adversarial campaign, and bounded release security review. A
mandatory gate that has not been executed is not a PASS.

## Planned Direction

Planned directions, without committed dates:

- Kubernetes / Helm deployment options
- SCIM v2 provisioning support
- Desktop sync client productionization
- Advanced retrieval quality, additional Connector sources, and broader
  rebuild/audit coverage
- Mobile applications
- Federation between Elembra instances

## Deferred / Out of Scope for the Controlled Alpha

- Obsidian/vault sync is outside the controlled Customer Alpha claim.
- Per-device Buzz key administration and safe membership migration remain
  deferred under #424; the unsafe legacy `rotation_of` activation path is
  fail-closed pending Buzz-authoritative membership read-back.
- Reply/thread composer UI remains deferred under #243.
- Connector/Agent expansion, Object Spaces, HA/Kubernetes and broad architecture
  refactors (#286/#287) do not block the controlled Alpha.
- Mobile/desktop are not part of the production claim.

## How to Influence the Roadmap

We welcome community input. You can influence the roadmap by:

- Opening a feature request issue
- Joining discussions on existing issues and pull requests
- Contributing code, documentation, or design work

For detailed implementation specifications, see the plans in
[docs/plans/](docs/plans/) and [docs/superpowers/plans/](docs/superpowers/plans/).
