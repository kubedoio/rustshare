<!--
This file follows the Keep a Changelog format.
See https://keepachangelog.com/en/1.1.0/ for details.
All notable changes to this project will be documented in this file.
-->

# Changelog

## Unreleased

- Separate user and public-share JWTs by claim type, audience, pinned HS256 keys derived per kind and key ID, with a database-persisted legacy user-token cutoff. The compatibility window starts during the first server initialization after migration. **Upgrade note:** rolling back to a server version before this change invalidates tokens issued by the new version; users must sign in or reopen public shares. Legacy acceptance ends at the fixed database cutoff (default first initialization plus the configured user-token lifetime). SQLx rejects databases containing migrations unknown to an older binary; for a rollback, keep the added schema and start the older binary with `RUSTSHARE_RUN_MIGRATIONS=false` after confirming the old binary is compatible with the preserved schema.
- Enforce append-only audit tables and route 30-day-minimum retention through a self-auditing PostgreSQL maintenance function; production startup checks the guard triggers. Run the migration with PostgreSQL-superuser access; restore preflight provisions its restricted owner role before database replacement.
- Add a Compose secrets overlay and document startup-time `_FILE` secret delivery, Kubernetes Secret mounts/`secretKeyRef`, and Vault Agent templates.
- Enforce browser content restrictions by default and send HSTS for HTTPS public origins. Review subdomain HTTPS support before upgrading.
- **Upgrade note:** Production now requires HTTPS for presigned object-store URLs and verified transport for external database, object-store and Memory worker hops. Custom CA bundles and worker mTLS are available. See the [transport deployment guide](docs/DEPLOYMENT.md#verified-internal-transport).
- Keep the Compose demo viewer disabled until a password is set and default new quickstart environments to `info` logging.
- Validate production machine secrets at startup and in pre-flight, with value-free errors, a shared Rust/Python policy, and fail-fast Compose requirements.
- Validate alpha Buzz key aliases and external-relay credentials in pre-flight, and generate the memory-worker token when external execution mode is enabled.
- Release builds pin builder images and use locked dependencies. Precompiled backend image builds require a SHA-256 checksum for each target platform.
- Enforce HTTPS for desktop and sync-engine server URLs, allowing loopback HTTP for development and requiring `--allow-insecure-http` with a warning for non-loopback HTTP.
- **Upgrade note:** IMAP and SMTP now verify certificate chains and hostnames by default. Deployments relying on invalid or hostname-mismatched certificates for internal mail servers must explicitly set `RUSTSHARE_MAIL_TLS_ACCEPT_INVALID_CERTS=true` in addition to `RUSTSHARE_ALLOW_INTERNAL_MAIL_SERVERS=true`; only internal/private resolved addresses can use relaxed verification. Prefer a trusted private CA.
- Track security documentation claims in a test-checked registry and clarify reporting and deployment guidance.
- Redact public-share, public-note, invite, and share-page bearer tokens from backend request span and rate-limit warning logs.
- Return a server error for public notes when object storage cannot read content, instead of serving an empty note.
- Stream folder ZIP downloads with bounded memory and fail the download when an object cannot be fetched or verified instead of silently omitting it.
- Bound multipart metadata text fields on file and public-folder uploads before buffering to prevent memory exhaustion.
- Fix web "Replace File" failing with HTTP 400 by sending the `If-Match` version header.
- Override transitive `es-toolkit` to `>=1.53.1` to clear GHSA-mc5p-3gj7-h877 (resolves to 1.54.0).
- Add opt-in `ELEMBRA_BACKUP_WITH_CHAT=false` core-only mode to encrypted off-host backups while keeping `--with-chat` fail-closed default behavior.
- Allow verified stable releases to update rolling image aliases (`X.Y`, `X`, `latest`) after exact version and SHA tags are published and verified immutably.
- Publish Pilot exact-image Trivy policy SARIF to code scanning even when the vulnerability policy gate fails.
- Show public-share expiry times in local date and time, and label relative dates as past or future correctly.
- Keep public share tokens out of Nginx access logs and browser referrers.
- Unlock password-protected public shares before loading resource details, keeping their metadata hidden until a valid share session exists.
- Preserve exact public-share passwords across creation and verification, including intentional leading or trailing spaces.
- Expose the IMAP import worker's enable and tuning settings through Docker Compose and document them in `.env.example` and the configuration reference.
- Bump `lettre` to 0.11.26 to address RUSTSEC-2026-0665..0669, and `serde` to 1.0.230 with `ecdsa` to 0.17.1 to clear the yanked-crate/RUSTSEC-2026-0675 cargo-deny failures.
- Harden frontend API base URL resolution: production builds no longer fall back to `http://localhost:8080` when `VITE_API_URL` is unset, and a malformed `VITE_API_URL` fails fast instead of yielding a broken API origin.
- **Upgrade note:** the bundled Buzz datastores in `docker-compose.alpha.yml` now fail closed on missing credentials — unset `BUZZ_POSTGRES_PASSWORD`, `BUZZ_RUSTFS_ACCESS_KEY`, or `BUZZ_RUSTFS_SECRET_KEY` abort startup instead of falling back to the well-known `buzz_dev` defaults; `scripts/pre-flight.sh` generates strong values, and CI/drill consumers set explicit throwaway ones. Existing deployments whose `buzz-postgres` volume was initialized with the old default password keep it inside the volume, so the freshly generated credentials will not match: reset the `buzz-*` volumes and run `elembra.sh init --with-chat` again (see [the alpha runbook](docs/runbooks/elembra-alpha.md)).
- Digest-pin the remaining floating container images: `pgvector/pgvector` and `nginx` in `docker-compose.restore-drill.yml` (matching the base compose pins) and the `debian:bookworm-slim` runtime stage of `docker/memory-worker.Dockerfile`.
- Tighten `scripts/pre-flight.sh` secret handling: `.env` is created and re-tightened to mode 0600 after every generated write, and `.env.backup.*` copies are chmod 600 as well, so deployment secrets are never left world-readable.
- Add a DB-backed integration test asserting that failed-login lockout engages through a trusted proxy, pinning the #643 rate-limit/lockout behavior against regressions.
- Fix public folder shares failing to load contents with the default relative API base URL.
- Bound readiness dependency probes with concurrent 1.5s timeouts so `/health/ready` completes within the native healthcheck client budget even when dependencies stall.
- Register and run previously orphaned conflict-detection, folder-cascade, version-restore, and WebSocket integration test suites in CI, and run ordinary non-ignored workspace tests plus isolated sole-admin recovery tests.
- Align CI `sqlx-cli` with the workspace `sqlx` 0.8.6 version, digest-pin the CI PostgreSQL service, run `Test` and `SQLx Prepare Check` on pull requests, and guard against CI jobs skipping pull requests.
- Pin all third-party GitHub Actions references to commit SHAs and enforce pinning and required `rust-toolchain` / `cargo-llvm-cov` inputs in the `Format` check.

- Bump `serde_json` to 1.0.157 to address RUSTSEC-2026-0649 (deserializing `RawValue` from a `Map` could produce content that is not a single valid JSON value) and RUSTSEC-2026-0650 (crafted `RawValue` input could bypass the nesting limit and overflow the stack).
- Enforce prerelease status for alpha publications across both the tag-driven release workflow and the one-shot alpha publication workflow, re-asserting non-latest publication and verifying `isPrerelease` afterwards.
- Record canonical public GHCR image references in deployment bundles while keeping qualification-runner staging references in a separate file, so a clean host can pull the published images.
- Resolve client IPs through configurable trusted proxies (`RUSTSHARE_TRUSTED_PROXY_CIDRS`), so password-login rate limiting, failed-login lockout, and security-event IPs use the real client behind nginx instead of one shared proxy bucket; forwarded headers are ignored from untrusted peers and Compose ships a default proxy CIDR that operators must narrow.
- **Upgrade note:** reverse-proxy deployments must set `RUSTSHARE_TRUSTED_PROXY_CIDRS` to the proxy network **before** upgrading. With it unset, forwarded client IPs are intentionally ignored: all users share one login rate-limit bucket and the per-IP failed-login lockout keys on the proxy address, so a few failures can lock out everyone.
- **Upgrade note:** the bundled nginx now appends the immediate peer to `X-Forwarded-For` instead of overwriting the header, so an upstream edge proxy's client address survives; `X-Forwarded-For` hops written with a port, bracketed IPv6, or an IPv6 zone are now parsed, while a trusted-proxy range that would trust every address (a `/0` prefix) now fails startup instead of silently trusting all clients. An explicitly empty `RUSTSHARE_TRUSTED_PROXY_CIDRS` now disables proxy trust under Compose rather than falling back to the default range.
- Remove cargo-deny advisory ignores that are no longer detected in the lockfile, so real advisories stay visible.
- Reject administrator hard deletion of accounts with retained data or access records with HTTP 409, including foreign-key conflicts detected at delete time, preserving shared resources and historical actors; use disablement for offboarding.
- Install an attested Pilot candidate through a private TLS staging registry with exact OCI digest preservation, and package a core-only Files, Notes and sharing deployment without Chat.
- Add supported offline recovery for the sole enabled administrator, invalidating JWTs, browser sessions, and device tokens, plus an on-demand deployment resource snapshot.
- Add an opt-in zsh Shell Memory collector with local redaction, exclusions, a private SQLite queue, and leased Files publication through Connectors.
- Add local-ID-only listing and last, selected, and per-shell-session forget requests for Shell Memory; offline forget retries retain no queued command content.
- Search authorized workspace Memory sources by keyword without an LLM from Ask.
- View current-authorized Chat and Files-backed Connector catalog records, indexing status, provenance, and source links from Ask; ordinary Files/Notes and live Mail remain explicitly outside the catalog view.
- Add an independent Local Text worker with bounded Markdown scanning, a private durable offline queue, and leased Files import.
- Publish Connector Markdown through a durable Memory Files catalog and rebuildable keyword index, with current Files authorization and versioned citations.
- Run Files-backed Memory event consumption and reconciliation in an opt-in, least-privilege worker process with a source-authorized Files API.
- Open Memory citations at the exact historical Note or Files version that was cited.
- Attribute Memory source reads to Search/Ask requests and record whether authorized sources entered an LLM context.
- Allow permission-aware Memory search and Ask requests to stay within an authorized workspace, folder, note, or Chat channel scope.
- Search Mail message headers in Memory and fetch bounded plain-text bodies only after current Mail ownership and enablement checks.
- Distinguish deleted and permission-denied meeting resource links without exposing their metadata.
- Search the paginated membership roster of an organization group by username or email.
- Archive organization groups to suspend their derived access while retaining memberships and shares for audited restoration.
- Import bounded iCalendar files into an explicitly selected Calendar source after previewing new, unchanged, changed, and unsupported events; preserve supported UTC timestamps, all-day dates, IANA event times, and UTC recurrence while rejecting lossy timezone and recurrence forms.
- Load Application settings contributions reactively so direct navigation works while the shell registry is still loading.
- Configure deployment-wide product name, local logo and one of three approved brand palettes at frontend build time.
- Forward the documented deployment-wide branding variables through the bundled Compose, Pilot, release and restore-drill image builds so configured names, logos and palettes actually reach the shipped frontend.
- Forward Google and Microsoft calendar OAuth client credentials through the bundled Compose deployment, treating blank values as provider-disabled.
- Adopt OKF v0.2 generation metadata for new and edited notes, preserve trust signals and legacy timestamps, and document the v0.2 frontmatter fields.
- Reply to Chat messages with canonical NIP-10 thread tags, browse thread history from the relay, react to messages with toggleable emoji counts and authors, and delete messages through the relay's authorized deletion operations, with every mutation confirmed against relay state and uncertain acknowledgments retried as the identical signed event.
- Preserve Chat drafts per account, channel, and thread across reloads, and hide thread and reply state whenever channel posting eligibility is lost.
- Harden the Chat channel-management acceptance suite: member-removal, role-downgrade, and guest-write denial are now asserted relay-direct with decrypted browser-held keys against a candidate relay image, alongside private-channel leak checks (search, deep links, history, attachments), relay-side duplicate/byte-identity verification for retried signed messages, and relay/backend/observer restart resilience; a disposable two-community relay harness covers guest-role write denial and two-tenant isolation.
- Manage Chat channels directly against the community relay: browse every visible channel including empty ones, create open or private channels with the browser-held identity, edit channel details, and review or change membership from relay-confirmed channel state, with uncertain outcomes retried as the identical signed request.
- Gate fork-backed Chat posting on verified relay metadata and membership, show channel details, and preserve exact signed messages across uncertain acknowledgments and browser reloads.

- Establish the first supported Elembra database baseline for clean installs; existing pre-release POC databases require a fresh database and application storage.
- Declare Chat admission, revocation, and staged-release events so durable replacement commands pass the integration outbox ownership check.
- Wait for NIP-42 authentication acknowledgment before sending conditional Buzz membership commands.
- Add authenticated durable Chat identity replacement initiation and scoped redacted status; initiation stays disabled until a separately qualified Buzz v1alpha2 runtime is pinned.
- Add a service-authenticated, signed Buzz v1alpha2 membership read client with durable single-use verification receipts; identity replacement remains disabled.

- Reject Buzz identity replacement, including fresh-key binding after local revocation with omitted rotation intent, before consuming its challenge or changing bindings and admissions until authoritative Buzz verification is available.
- Prevent Chat keys with binding history from being rebound or reassigned globally across tenants, and serialize competing identity activations and Principal revocation.
- Label browser sessions and device tokens separately in Settings, confirm revocation with lost-Chat-key guidance, and report unavailable inventory and expired sessions accurately.
- Add explicit Chat identity creation and pre-bind encrypted backup import, transactional account-bound recovery, and shared passphrase retry delays without server key custody.
- Reject Chat binding challenges for a different displayed account, cancel setup after navigation, and clear cached query data and mounted private views when session refresh changes the Principal or tenant.

- Add an opt-in, resumable Files-backed Memory reconciliation worker with tenant-scoped status and retry.

- Cancel active or queued file explorer uploads individually or as a queue; chunked uploads also abort their server-side upload session.
- Align Rust CI and Bookworm builders with the canonical 1.97.1 toolchain, reject compiler drift in CI, and restore standalone crypto builds' OS randomness feature.
- Refresh application editor mode on route changes and keep attachments and asynchronous save/upload results scoped to their originating document.
- Add a migration-only `--migrate` command and `RUSTSHARE_RUN_MIGRATIONS=false` for separately provisioned, least-privilege runtime database credentials; automatic setup uses a dedicated startup connection.
- Refresh direct Application routes when the registry loads, open linked Notes in custom folders through Notes, and conceal unavailable meeting resource lists consistently.
- Search historical meeting titles, canonical meeting-note content and current action text through unified search; results reopen only live-authorized meeting contexts and Calendar links.
- Preserve individual meeting attachments in search and identify meeting navigation from authorized meeting results instead of folder names.
- Hide Calendar event references from meeting and action responses unless the current caller can still open the source event.
- Record meeting action items with responsible people, date-only due dates, independently authorized Decision references, and completion/reopen history; recover them from past meetings without enabling Kanban or granting access through assignment.
- Create recoverable Decisions from meetings or link existing Decisions, edit status/date in Decisions, and return to authorized meeting/event context without granting access through links.
- Keep Decision file/metadata moves and deletes atomic, preserve legacy Decisions after moves, and prevent creation retries from resurrecting purged Decisions.
- Link existing accessible Files and Notes to canonical meeting notes by reference, with per-resource authorization, safe unavailable entries, and idempotent removal.
- Open or create one recoverable meeting note per calendar event, retain its event provenance, and return to the event from the note. Reopening is silent; copied notes retain source-meeting provenance without the event link.
- Add bounded, tenant-scoped organization administration for explicitly granted administrators: user listings/details, group and membership management, and filtered audit history. Installation operator privileges remain separate.
- Add dry-run and apply for batches of up to 100 tenant-scoped invitations, with row outcomes, pending-group assignment, retry-safe invitation reuse, and transactional audit.
- Add tenant-scoped organization invitation listing, idempotent resend, and cancellation with bounded pagination, secret-free responses, delivery-state tracking, and transactional audit.
- Add bounded tenant-scoped organization-user offboarding with dry-run/apply outcomes, transactional audit, session/device-token/share revocation, group-membership removal, and stale-JWT rejection after reactivation. Existing JWTs require reauthentication once after the migration.
- Add a separate organization-administration WebUI for users, groups, invitations, offboarding and tenant audit. The shell checks the live organization-admin capability; installation settings/grant management remain in `/admin`.

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- Allow browser-held Chat identities to post in open channels without explicit membership, while keeping guests and unknown roster roles read-only.

- Preserve a single event's stored IANA timezone when importing its UTC-timed `.ics` export, without changing the event instant.
- Share management now authorizes through the same live permission resolver as Files and Notes, preserving the highest active direct, group, and inherited grant while enforcing tenant boundaries.

### Added

- Add resumable, bounded Memory reconciliation for Files-backed Notes, rebuilding from current source content and ACLs and removing chunks for deleted or unavailable sources.
- Keep policy-permitted Notes body keyword search and indexing available with AI disabled, using the existing PostgreSQL index without creating embeddings. Honor restrictions in current source frontmatter even when sidecar metadata is stale.
- Create Calendar events from saved Mail messages and link them by reference with live authorization in both Applications.
- Accessible Calendar movement for internal, non-recurring timed events across Month, work-week, Day and Agenda views. Movement preserves event-zone wall time and duration; recurring, occurrence, all-day and read-only events remain unsupported.
- Download an authorized single-event iCalendar export from Calendar event details, preserving event identity and UTC instants across DST transitions.
- Add effective-access source and permission explanations to shared folder
  contents and folder-tree responses, using the live resolver decision and
  restricting share identifiers to inspectable direct Admin grants.
- Organization-attributable administrative audit records for user lifecycle,
  groups, group membership, and share creation/revocation. Audit writes share
  mutation transactions, tenant-filtered reads preserve installation-operator
  access, and responses expose safe attribution with allowlisted detail.
- Tenant-scoped organization-administrator grants managed by installation
  operators, with append-only grant/revoke history, transactional audit events,
  last-admin protection, and grant revocation on disable or deletion. The new
  role grants do not authorize organization-admin access yet.
- Admin-only, read-only orphan-blob discovery: `POST /api/admin/object-gc/orphan-scan`
  (requires `dry_run: true`) lists content-addressed blobs in budgeted pages and
  reports aggregate classifications (`referenced`, `queued_<state>`,
  `potential_orphan`, `recent`, `excluded_invalid_key`, `uncertain_db_error`).
  It never deletes, never enqueues, and never mutates; `potential_orphan` is a
  point-in-time observation, not deletion-safe. A listing failure aborts the
  invocation with a bounded 503 error and no partial report. See ADR-0039.
- Disabled-by-default orphan-blob reconciliation producer (Phase 3.4B): the
  read-only dry-run scanner gains an operator-gated enqueue path
  (`POST /api/admin/object-gc/orphan-reconcile`) with insert-only queue
  semantics, a bucket-versioning gate, and per-key advisory-lock rechecks.
  Deletion authority unchanged (GC worker only). Disabled unless
  `RUSTSHARE_ORPHAN_RECONCILIATION_ENABLED=true`. See ADR-0039.

### Documentation

- Add a threat-model template and worked example for safety-boundary changes, and require them in PR and agent review guidance.
- Rewrite the top-level README around the Elembra name, brand mark, product
  screenshots, and a Docker Compose quickstart; replace duplicated roadmap,
  Phase 1, and desktop detail with links to the Customer Alpha runbook,
  architecture doc, status page, and agent guides.
- Accept the revised Phase 4.0 architecture (ADR-0040–0043) and aligned
  milestone/contract amendments following explicit approval on 2026-10-15;
  implementation evidence and separate operational activation gates remain.
- Correct the Proposed Phase 4.0 architecture: defer first-class workspaces
  explicitly, retain Application-owned authorization, distinguish absent database
  context from the valid nil tenant, and gate global blob maintenance independently
  from pilot delivery. Reconcile merged authorization fixes with dated evidence;
  no production behavior or ADR approval changes in this documentation update.
- Phase 4.0 institutional authorization decision gate (design and evidence only —
  no schema migration, no authorization change, object GC and orphan
  reconciliation remain disabled). Four decision-ready ADRs: ADR-0040
  (organization, tenant and workspace identity), ADR-0041 (groups and
  authorization), ADR-0042 (PostgreSQL tenant isolation and RLS staging),
  ADR-0043 (legacy nil-tenant compatibility). Supporting evidence under
  `docs/audits/2026-10-13-phase4-0-*`: a verified tenant-isolation evidence
  matrix, five baseline audits, and an executed negative-test run against a
  disposable PostgreSQL 16. Planning artifacts: the nil-tenant inventory plan
  (`docs/migrations/2026-10-13-phase4-0-nil-tenant-inventory-plan.md`), the
  dependency-ordered implementation roadmap
  (`docs/plans/2026-10-13-phase4-0-institutional-implementation-roadmap.md`),
  and the Gate A/B/C institutional acceptance checklist
  (`docs/pilot/2026-10-13-institutional-acceptance-gates.md`).

### Security

- Remove vulnerable legacy TLS dependencies and update certificate verification/root
  packages for RUSTSEC-2026-0381/0382. PostgreSQL and WebSocket clients now use
  the host's maintained OS certificate store; certificate and hostname verification remain enabled.
- Share management now tenant-scopes owner and grant checks, ignores revoked
  and expired grants, rejects cross-tenant group grants, and filters
  mismatched rows from share listings.
- Permission-resolver group expansion now requires the user and each group to
  belong to the requested organization. Legacy mismatched membership rows no
  longer add foreign groups to a user's authorization context.
- Group rosters scoped to the requester's organization (AR-03; ADR-0041
  D3): `GET /api/v1/groups/my` and `GET /api/v1/groups/my/{id}` now filter
  groups, members, and `member_count` by the requester's organization, so a
  roster can no longer contain a principal from another organization. A
  group outside the requester's organization returns the same 404 as a
  missing one; 403 is returned only for a same-organization group the
  requester is not a member of.
- Cross-organization group membership refused (AR-03; ADR-0040 D4 strict
  organization equality): `POST /api/v1/admin/groups/{id}/members` now
  compares the target user's `users.tenant_id` with the group's
  `user_groups.tenant_id` and rejects the request with HTTP 400 when they
  differ, writing no `group_members` row. Unknown target users still return
  HTTP 404 and nothing is written.
- Cross-organization group membership removals refused (AR-03; ADR-0040
  D4 strict organization equality): `DELETE
  /api/v1/admin/groups/{id}/members/{user_id}` now compares the target
  user's `users.tenant_id` with the group's `user_groups.tenant_id` and
  rejects the request with HTTP 400 when they differ, deleting no
  `group_members` row.
- Group membership endpoints report a missing group as HTTP 404 (AR-03):
  `POST /api/v1/admin/groups/{id}/members` previously raised a `RowNotFound`
  database error for an unknown group id (HTTP 500) and `DELETE
  /api/v1/admin/groups/{id}/members/{user_id}` now distinguishes a missing
  group (404) from an unknown user (404) instead of conflating them. The
  `POST …/members` OpenAPI response is corrected from `200` to `204`, which
  is the status the handler has always returned. Group and share OpenAPI
  responses also document organization-boundary refusals and the existing
  `201` success status for public and group share creation.
- Cross-organization group shares refused (AR-03; ADR-0041 D2 grant
  equality): `create_group_share` now loads the recipient group's
  `user_groups.tenant_id` before any share row is written and requires it
  to equal both the resource's and the requester's organization. A missing
  group returns HTTP 404 (`GroupNotFound`) and a foreign-organization group
  returns HTTP 403 (`CrossTenantSharingNotAllowed`), with no `shares` row
  written in either case. The check also applies to resource owners, who
  bypass the membership requirement but not organization equality.
- Cross-organization public-link creation refused (AR-03; ADR-0041 D2):
  `create_share` (file links) and `create_folder_share` (folder links) now
  compare the resource's `tenant_id` with the requester's organization
  before any share row is written and reject with HTTP 403
  (`CrossTenantSharingNotAllowed`), writing no `shares` row. The check
  applies to every caller, including resource owners and holders of Admin
  permission.
- Organization-explicit principal creation and credential consistency
  (AR-01; ADR-0040 D3/D4/A3/A7, ADR-0043 D-D2 I1): `POST /api/v1/admin/users`
  and `POST /api/v1/admin/groups` resolve the organization explicitly from
  `RUSTSHARE_DEFAULT_TENANT_ID` and bind `tenant_id` on the INSERT — the nil
  column default is never the effective source of a new row; where no
  organization can be resolved, creation fails closed and writes nothing.
  The resolved configuration state (`set to <uuid>` / `unset` / `unparsable`)
  is logged at startup with no new failure mode or readiness change, and is
  documented in `docs/configuration.md`. A web session whose `tenant_id`
  disagrees with the user's row is now invalidated at resolution, and the
  WebSocket path validates the JWT `tenant_id` claim against `users.tenant_id`,
  rejecting foreign-claim credentials immediately instead of trusting the
  claim or falling through to another presented credential. Admin user
  disable/enable and the SCIM v1 `set_user_disabled` / SCIM v2 `active` patch
  now share one disable/enable write; session deletion and device-token
  revocation remain guaranteed for every writer by the
  `users_disable_revokes_credentials` trigger (parity and handler
  consistency, not a new revocation mechanism).
- Fixed SCIM endpoint authorization to enforce a single configured
  organization scope: the SCIM v1/v2 bearer token is now bound to one
  organization via `RUSTSHARE_SCIM_TENANT_ID` (falling back to an explicitly
  configured `RUSTSHARE_DEFAULT_TENANT_ID`). Every SCIM list, count, lookup,
  create, update, disable, delete and group-membership operation is scoped to
  that organization, request-supplied tenant input can no longer widen scope,
  and a missing or invalid organization scope fails closed instead of
  operating across the whole installation. Operators using SCIM must set
  `RUSTSHARE_SCIM_TENANT_ID`; unsetting `RUSTSHARE_SCIM_BEARER_TOKEN`
  disables the integration as before.
- Fixed note publication authorization: changing a note's public visibility
  now requires ownership or an Admin-level share permission. Read-only and
  Edit share recipients can no longer publish (or unpublish) a note they do
  not own, and denied requests leave the note's visibility, public share
  index, and search index unchanged. Publishing also allocates a fresh
  public share id every time, so unpublishing and republishing rotates the
  public URL instead of reusing the previous one. Reported via
  GHSA-rvj5-hgxh-w7m7.
- Replaced the unmaintained `serde_yaml` 0.9 / `unsafe-libyaml` dependency
  (RUSTSEC-2024-0449) with `yaml_serde` 0.10, the continuation maintained by
  the YAML Organization, via Cargo's package-rename mechanism. All
  `serde_yaml::` call sites compile unchanged and serialization output for
  the production shapes (OKF note frontmatter, kanban card frontmatter,
  application manifests) is byte-identical; new contract tests pin that
  behavior. No `unsafe-libyaml` remains in the dependency graph.

### Added

- Admin audit responses now allowlist typed action details, omit free-form
  security-event descriptions and share-access network metadata, and retain a
  bounded group name for group lifecycle events.
- Calendar `.ics` export now preserves a non-empty imported/provider UID, with
  RFC 5545 TEXT escaping for UID values; internal events continue to use their
  RustShare event UUID.
- Calendar `.ics` imports now fail unsupported individual events visibly
  instead of silently dropping organizer, attendee, recurrence-exception, and
  related semantics, including duplicate/ranged `RECURRENCE-ID` values; job
  diagnostics report property names without values.
- Calendar `.ics` imports reject files with more than 10,000 VEVENT components
  before writing any events, avoiding partial imports when the resource limit
  is exceeded.
- Calendar application (issue #315): internal events with recurrence
  expansion, `.ics` import (including embedded-VTIMEZONE resolution for
  non-IANA TZIDs), and read-only Google/Outlook OAuth sync with cursor-based
  incremental updates and full-resync fallback. Internal create/update/delete
  publish `io.elembra.calendar.event.*.v1` transactionally with the mutation,
  while per-run import/sync `imported.v1` events are best-effort after the run
  commits (counts and identifiers only, per minimum-safe-data; at-most-once at
  publish time, at-least-once once outbox-persisted, dedupe by envelope id).
  Authenticated users can also export one of their own events as an `.ics`
  file; timed values retain their UTC instants and a valid IANA timezone is
  included as calendar metadata. Until timezone-aware recurrence serialization
  is supported, exports reject non-UTC recurring events and recurrence
  overrides rather than emitting altered event semantics.
  Disconnecting an OAuth source wipes the local tokens
  and parks the source at `auth_required` without a Microsoft session
  revoke (Google's best-effort token revocation is unchanged); the settings
  panel gains provider connect/disconnect/resync with import-job status.
- Calendar views (issue #315 QA follow-up): a **Day** view (single-day hour
  grid with an all-day lane) and a **Monday–Friday work week** view, alongside
  the existing Sunday-anchored Month grid and the 30-day Agenda. All four
  request their window through the same window-agnostic range endpoint (≤ 366
  days) with local-midnight boundaries.
- Calendar provider-status endpoint: read-only
  `GET /api/v1/calendar/providers` reports the effective public URL and, per
  provider, whether it is configured and the exact redirect URI to register.
  It never returns client ids or secrets (issue #315 QA follow-up).
- Calendar public-URL validation: `RUSTSHARE_PUBLIC_URL` is now a hard
  prerequisite for provider connections. Startup refuses a dev/non-public
  value (the `localhost:5173` default is rejected outside local development)
  and logs the effective OAuth redirect URIs so operators can register them
  verbatim (issue #315 QA follow-up).

### Fixed

- Group membership changes now refresh the AI index ACL for every resource
  shared with the group (AR-04, issue #367). Admin member add/remove, admin
  group deletion, and SCIM v1/v2 group provisioning, PUT replacement, PATCH,
  and deletion all dispatch one shared best-effort refresh per affected group.
  Refresh targets are the active shares (`recipient_group_id`,
  `revoked_at IS NULL`) and each share's own tenant scopes the refresh, so
  legacy nil-tenant groups with real-tenant shares are indexed again; the
  previous group-tenant filter silently skipped them. Share/resource tenant
  equality is validated before any content is read or indexed (file and
  folder targets), the refresh context is the resource owner rather than the
  historical share creator, and group deletion captures its targets while
  holding the group row lock, dispatching only after a successful commit so a
  rolled-back deletion never refreshes. Revoked or expired grants remain
  excluded from rebuilt projections (the permission resolver's pre-existing
  invariant, now covered by tests), and SCIM failures after committed
  membership writes still trigger the refresh. Existing ACL hash/version
  semantics are unchanged.
- Isolated library test database setup from repository dotenv settings
  (issue #366): `handlers::auth` login tests no longer dotenv-load, read
  `DATABASE_URL` only from the explicitly supplied environment, refuse
  non-disposable destinations (anything but `rustshare_test`/`rustshare_test_*`
  on loopback, and only plain `postgres`/`postgresql` URLs without connection
  parameters such as `?host=`/`?dbname=` that could redirect the connection)
  before connecting, and are `#[ignore]`-gated so the documented
  database-free library baseline passes without a live PostgreSQL. The same
  disposable-destination guard is shared with the integration-test harness,
  and child-process regression tests pin the isolation (they fail if dotenv
  loading is restored). This also removes the process-wide `.env` pollution
  that made the chat_identity relay-rejection test fail environmentally.
  Refusal messages redact all connection-query contents, including malformed
  credential-shaped keys; the parity probe checks for imports in the same
  child process that exercises auth database setup.

### Changed

- The release deployment profile now keeps the production loopback-only nginx
  bind and digest-pinned images after the Alpha overlays, without requiring
  local application builds.
- Self-service security-event responses no longer expose free-form session
  revocation descriptions or user-agent strings; share-access logs retain the
  actor label and IP address used by the UI but omit user-agent and
  share-session identity/subject metadata.
- OIDC runtime-config, provider-discovery, callback, token-exchange, and
  internal failures return stable generic responses; server diagnostics record
  only failure stages, not provider details, ciphertext, tokens, or error text.
- Admin-user create, update, disable, enable, and delete operations now commit
  their applicable audit events atomically with database changes. Password changes include
  session deletion and device-token revocation; changes to the existing global
  admin flag record the old and new values without implying organization-role
  semantics. Disable, enable, and delete now return not found without writing a
  success audit event when the target user does not exist. Group create, update,
  delete, member-add, and member-remove
  operations now commit their mutations and audit events together. Webhook
  create, update, and delete now do the same; audit metadata omits webhook
  URLs and signing secrets. Template create/update audit metadata records only
  template and application identifiers, not default-file content or config.
  Workflow update, enable, and disable mutations now commit with their audit
  events as well.
- OIDC configuration updates now lock and update the existing row in one
  transaction with the `config.oidc_updated` audit event; an audit failure
  rolls the configuration back, and runtime cache invalidation occurs only
  after commit. Audit details remain empty so provider credentials are not
  recorded.
- SMTP configuration updates now commit with their empty-detail
  `config.smtp_updated` audit event, so audit insertion failure rolls the
  configuration back instead of leaving an unaudited change.
- Security configuration updates now commit with the existing
  `config.security_updated` audit event; failed audit insertion rolls back the
  singleton settings change.
- Application configuration updates now commit with the existing
  `application.updated` audit event; audit failure rolls back the update.
- Application enable/disable state changes now commit with their existing
  audit events. Enablement rejects a concurrent root-path change after folder
  preparation rather than enabling an application with an unprovisioned path;
  new root-path updates are limited to one folder directly under `/Workspace`
  and provision that folder before committing the configuration change.
  Existing nested-path configurations retain their legacy basename mapping.
- Template create, update, delete, and duplicate operations now commit with
  their existing audit events; failures leave both content and audit state
  unchanged.
- Bundled Buzz Chat now targets the stable upstream `relay-v0.2.1` baseline
  through the Elembra forward-port, pinned by immutable image digest in
  `config/buzz-compatibility.env`; the dedicated Buzz RustFS lifecycle and
  `v1alpha1` contract are unchanged.
- Bundled Buzz Chat now has one supported `scripts/elembra.sh` lifecycle,
  containerized observer, automatic deployment-key bootstrap, signed community
  and channel discovery, and bounded state recovery. Buzz keeps its dedicated
  RustFS, PostgreSQL, and Redis runtime.
- Buzz Live Conformance now uses a pinned Buzz compatibility manifest and a
  self-contained, fresh RustFS-backed Compose stack; it no longer follows Buzz
  `main` or Docker Hub MinIO images.
- Elembra Chat usable-experience pass: Slack-like lean timeline with
  human-readable channel names and author display, browser-held identity
  import/export with an explicit lock/unlock session (the passphrase never
  leaves memory), and NIP-42 publish aligned with the Buzz relay's proven
  auth flow.
- Release pipeline hardening: released Docker tags (`X.Y.Z`, `X.Y`, `X`,
  `latest`, `sha-<short>`) are now promoted only after the candidate image
  passes the boot smoke test, and a version that already has a GitHub release
  can only be re-run via `workflow_dispatch` at its own commit (repair mode);
  tag pushes and force-moves of already-released versions are rejected in
  `validate-tag` before any build.

### Fixed

- File uploads, re-uploads, updates, version restores and edits now record
  their replication intent (the `replication_jobs` row and the file version's
  `queued` state) inside the file-mutation transaction, instead of queueing
  replication after the transaction committed. A replication-queueing failure
  can no longer report an already-committed mutation as failed, and the intent
  can no longer be half-recorded; the post-commit `ReplicationStateChanged`
  event publication is now explicitly best-effort and never fails the request.
- Disabling a user through SCIM now revokes persisted browser sessions and
  device tokens in the same database transaction as the account-state change;
  cookie authentication also rejects stale sessions for disabled or missing
  accounts, so re-enabling an account cannot revive an old credential.
- Calendar event creation from the UI: a stale frontend bundle sent
  `timezone: null` to the non-null create DTO, which surfaced as a generic
  `400 Invalid JSON payload`. The client now always sends a concrete timezone
  (falling back to `UTC` when the browser reports none), the backend logs the
  discarded serde reason behind the unchanged public error body, and contract
  tests lock the UI payload shape and the null-timezone rejection (issue #315
  QA follow-up).
- Fixed: the mail application page (/apps/mail) renders the actual mailbox UI
  again — the first-party io.elembra.mail manifest registers its page renderer
  as "mail", which fell through to the generic application shell ("No mail
  yet"); the frontend now maps "mail" to the mail mailbox view
- Fixed: the mail module no longer reopens on the empty "Saved to RustShare"
  mailbox after IMAP account setup — the forced zero-account view switch is no
  longer persisted and reverts once an account exists; the account list cache
  refreshes after setup, and a successful connection test now offers an
  "Open mail" next step (#316)
- Elembra Chat "Load earlier messages" no longer silently drops fetched older
  pages (the oldest messages were unreachable), and a failed page fetch can be
  retried from the same control instead of freezing until the next poll.
- Cargo Deny security advisories: bumped `h2` to 0.4.19 (RUSTSEC-2026-0258),
  `rustls` to 0.23.45 (RUSTSEC-2026-0285), and replaced the yanked `chacha20`
  0.10.0 with 0.10.2; documented risk acceptance for the unmaintained h2
  0.3.27 line, reachable only via the AWS SDK hyper-0.14 client path.
- Elembra Chat first-use deadlock: `GET /applications/chat/status` now returns
  an active workspace/community mapping even when the caller has no identity
  binding, so the Chat UI can render the `BindingPanel` instead of the
  "Chat is being configured" dead end.
- Buzz bootstrap `401 Unauthorized` is now surfaced as an operator-actionable
  diagnostic (`Buzz rejected Elembra's service identity`) without leaking
  secrets or raw auth headers.
- Configuration switches silently ignored: `envy` lowercases environment
  variable names before matching, so ~18 uppercase
  `serde(rename = "RUSTSHARE_...")` fields in `AppConfig` never matched and
  kept their serde defaults. They now take effect when set — notably
  `RUSTSHARE_LOG_FORMAT` (deployments that already set `json` actually get
  structured logs now) and each worker's enabled toggle (a deployment that
  already set `RUSTSHARE_MAIL_IMPORT_WORKER_ENABLED=false` or
  `RUSTSHARE_CALENDAR_IMPORT_WORKER_ENABLED=false` now actually stops that
  worker). Review these switches before upgrading (issue #315 follow-up).
- Calendar provider configuration plumbing: the compose backend service now
  forwards `RUSTSHARE_PUBLIC_URL` / `RUSTSHARE_ALLOW_DEV_PUBLIC_URL` from the
  root `.env` and refuses to start when the public URL is unset, startup logs
  the effective OAuth redirect URIs, and
  `GET /api/v1/calendar/providers` surfaces each provider's configured state
  and exact redirect URI (issue #315 follow-up).

### Added

- Beta readiness program: `docs/plans/2026-09-30-beta-readiness-plan.md`
  defines the phased path (feature freeze with the Calendar application as
  the sole sanctioned feature, evidence campaign, hosted environment,
  tester cohort, soak) from the current Customer Alpha NO-GO to a
  controlled Public Beta, and `docs/releases/beta-gate.yaml` is the new
  machine-readable launch decision record for it. Revision 2 adds the
  Calendar application (issue #315) as a hard customer requirement, makes
  security posture hardening (S-1..S-9) mandatory, and defers WebUI
  enhancements to the post-beta backlog. The Calendar implementation itself
  is defined by PR #321 (ADR-0037, spec `docs/specs/calendar-application-v1alpha1.md`,
  API contract, and executor plan `docs/plans/2026-10-01-issue-315-calendar-application.md`),
  and the beta scope follows that definition.
- CodeQL static analysis workflow (`.github/workflows/codeql.yml`) for the
  Rust workspace and frontend TypeScript with security-extended queries
  (beta readiness security item S-1).
- Monitoring/alerting stack for hosted deployments:
  `docker-compose.monitoring.yml` with digest-pinned Prometheus, AlertManager
  and optional Grafana, Prometheus scrape config and alert rules over the
  backend's real exported metrics, and an AlertManager routing template with
  the operator checklist for making notification delivery real.
- `scripts/run-beta-smoke.sh`: full beta product-path smoke (login, folders,
  upload/download, notes CRUD, permission-aware search with projection-lag
  retry, chat status, internal-share revocation, admin audit, logout) with a
  saved report, intended to run after every beta-host deploy.
- Beta tester pack: operator onboarding/offboarding runbook
  (`docs/runbooks/beta-tester-onboarding.md`) plus tester-facing
  `docs/beta/tester-guide.md`, `feedback-template.md`, and
  `known-limitations.md`.
- `scripts/release-tag.sh` selftest now covers the `v0.8.0-beta.1` prerelease
  grammar explicitly.

- Customer Alpha operations now include a secret-safe `./scripts/elembra.sh
  support-bundle` command, an immutable release-profile lifecycle for the
  backend and managed observer, complete bundled-Chat backup/restore, and a
  checked-in machine-readable Alpha gate evidence record.
- Alpha Buzz key validation: `frontend/scripts/alpha-validate-buzz-config.mjs`
  checks that `BUZZ_SERVICE_SK`, `BUZZ_RELAY_OWNER_PUBKEY`,
  `RUSTSHARE_CHAT_BRIDGE_SECRET_KEY`, and `BUZZ_RELAY_PRIVATE_KEY` are
  consistent, and is wired into `scripts/pre-flight.sh` and
  `scripts/run-alpha-dogfood.sh`.

### Changed

- `docker-compose.alpha.yml` now uses `BUZZ_SERVICE_SK` as the single canonical
  source for `RUSTSHARE_CHAT_BRIDGE_SECRET_KEY`, preventing stale explicit
  bridge secrets from silently overriding regenerated service keys.
- Admin Chat page no longer offers "Set up automatically" when an active mapping
  already exists; it shows "Connected ✓" and a honest "Verify relay connection"
  action instead.

- Release pipeline: the precompiled-binary image path now restores the exec
  bit on `rustshare-server` and builds release binaries inside
  `rust:1.97-bookworm` (glibc 2.36) so they load in the
  `debian:bookworm-slim` runtime image; the built image is boot-smoke-tested
  on linux/amd64 and linux/arm64 before the push is accepted. The published
  v0.8.0-alpha.1 image could not boot (missing exec bit + GLIBC_2.38/2.39
  loader error).

## [0.8.0-alpha.1] - 2026-08-16

### Added

- Elembra Chat Application v1: read surface for Buzz communities/channels/messages
  (authorized per message through the Chat owner → Buzz authority), browser-held
  signing keys with client-direct NIP-42 publish, live updates via the event
  broadcaster, sender-side Files attachments via `elembra-ref` tags, and
  recipient-side attachment surfacing: the observation index retains each
  event's identifier-only refs and the timeline shows an openable affordance
  that reauthorizes through Files at read time (issue #242), plus
  Ask-this-channel with exact-message citation focus.

- A shared frontend Ask experience at `/ask`, with Workspace, Folder, Note, and
  Chat Channel scopes, grounded citations, and permission-aware citation opening.

- Scoped Ask experiences reuse the single cited-RAG pipeline for workspace,
  folder subtree, exact current note, and Buzz channel questions. Scope filters
  narrow candidates only; Files and Buzz reauthorize every source again before
  materialization.

- Durable Integration Events (ADR-0031, v1alpha1) in the new
  `rustshare-integration-events` crate with a transactional PostgreSQL outbox
  (`rustshare-storage::OutboxStore`), a CloudEvents-compatible `IntegrationEvent`
  envelope, and a durable consumer contract. File uploads publish
  `io.elembra.files.file.created.v1`, and every content mutation — re-upload,
  `update_file`/`update_file_from_path`, `restore_version`, and `edit_file` —
  publishes `io.elembra.files.file.updated.v1`, all atomically with their
  metadata transaction; events carry the acting principal
  (`elembraActor = principal:<id>`) — authenticated mutations are attributed to
  the acting user, public-share uploads carry no actor, and the file owner is
  never used as a fallback actor. Consumers register durably
  (`integration_consumers` / `integration_consumer_subscriptions`); every
  publish eagerly fans out a pending delivery obligation to each registered
  consumer whose subscription patterns match, so an offline or
  operator-disabled consumer never loses events (retention compacts only
  events whose obligations are all processed). An asynchronous outbox
  dispatcher delivers at-least-once with lease fencing, retry backoff,
  dead-lettering, and a self-healing registration sync each tick; consumer
  code runs in a spawned task bounded by `RUSTSHARE_OUTBOX_PROCESS_TIMEOUT_SECS`
  (default 60s) so a panicking or wedged consumer is contained (dead-letter /
  retryable) and can never kill or stall the dispatch loop. Operators
  get `RUSTSHARE_OUTBOX_*` configuration, an `outbox` readiness component,
  and `outbox_*` metrics (#212). The reference "memory projection" consumer
  used by the integration tests ships in test support only
  (`backend/tests/contracts/reference_consumer.rs`); production runs a
  zero-consumer dispatcher until real consumers land.

- Cross-Application identity/resource contracts (ADR-0032, v1alpha1) in the
  new `rustshare-resource-auth` crate: `PrincipalContext` (user/service/agent
  principals with explicit bounded delegation), opaque `ResourceRef` with
  canonical `elembra://` URIs, the `ResourceOwner` source-authorization
  contract, bounded batch authorization, and a Search/RAG reauthorization
  proof contract. Elembra Files is the first owner adapter, delegating to the
  existing Files permission semantics; the `SourceAuthorizer` is wired into
  `AppState` (#211). Owner registration is validated against the canonical
  `ApplicationRegistry` (unknown Applications or undeclared resource/action
  surfaces fail startup), and contexts whose workspace does not correspond to
  their tenant fail closed before any owner is consulted (1:1
  tenant/workspace invariant).

- Elembra Chat Files attachments now use the canonical `ResourceRef` in a
  credential-free `elembra-ref` Buzz tag, with authenticated prepare/preview/
  open APIs that reauthorize through Files at access time.

- Elembra Memory: Buzz chat activity can now be projected into the Memory
  catalog as durable references (reference-first; per-workspace
  `memory_projection` / `content_indexing` policy, default OFF with only
  `workspace` channels eligible; current Chat authorization always required for
  content exposure; admin reconciliation endpoint at
  `POST /api/v1/admin/applications/memory/chat/reconcile`).

- Buzz source authorization gateway (v1alpha1): Chat content exposure can now
  be gated on a current, NIP-98-authenticated decision from the community's
  authoritative Buzz relay instead of the coarse local workspace-only gate.
  Configured with `RUSTSHARE_CHAT_AUTHORITY=buzz` (requires
  `RUSTSHARE_CHAT_BRIDGE_SECRET_KEY`, the workload's Nostr service key — no
  human user key is ever stored or used server-side); every request is signed
  with the service key and every relay response must be a kind-19030 event
  signed by the community mapping's pinned `relay_pubkey` (new optional column
  on community mappings), echoing the request verbatim and fresh within 60
  seconds — any other outcome (transport error, auth rejection, signature/pin/
  echo/staleness mismatch) fails closed to a denial. The admin reconcile
  endpoint gains a `source: "buzz"` repair that pages the relay's signed event
  state over the public HTTP contract (`access/check` + `state/events`, never
  Buzz's private database), re-verifies each event, repairs the observation
  index, and re-projects the Memory catalog idempotently without touching the
  durable outbox or consumer receipts. Community mappings gain an admin
  relay-pin rotation endpoint (`PATCH
  /api/v1/admin/applications/chat/workspaces/{workspace_id}/community`, both
  `relay_url` and `relay_pubkey` always written — omitting `relay_pubkey`
  unpins and fails closed), so a relay signing-key rotation no longer bricks
  buzz-mode reads, and the Memory-catalog fold is tombstone-immutable:
  `upsert_records` never re-writes a tombstoned conflict row, so a backdated
  relay delete excluded by a `since` window cannot un-tombstone a Memory
  record.

- Elembra Chat: zero-config bootstrap — enabling Chat auto-provisions the
  deployment Buzz community (auto mode), admin provisioning page, neutral
  user-facing state copy, and the supported relay image pinned by
  `config/buzz-compatibility.env`
  (`ghcr.io/kubedoio/buzz:sha-8ce4dac`, immutable digest).

### Changed

- Replaced the pre-release Module product boundary with Elembra Applications,
  including declarative manifests, tenant/workspace enablement persistence,
  `/apps/...` UI routes, and `/api/v1/applications/...` registry APIs (#210).

- **Buzz is now the production Chat authority (buzz mode):** when
  `RUSTSHARE_CHAT_AUTHORITY=buzz` (the Alpha/dogfood stack default; `local`
  remains the explicit dev fallback), every channel/message decision comes
  from the community's authoritative Buzz relay over the v1alpha1 upstream
  contract — NIP-98 authenticated, kind-19030 signed, pinned + freshness
  verified, fail-closed. Channel discovery switches to the relay's
  authoritative registry; a timeline page authorizes in ONE relay batch
  round-trip (`AUTHORIZATION_BATCH_CONCURRENCY`-bounded) with a documented
  500 ms latency budget. A live conformance suite
  (`backend/tests/buzz_live_conformance_test.rs`, `scripts/run-buzz-conformance.sh`)
  proves the 13 production-authority proofs (P1–P7 and P9–P14) against the
  real pinned relay (#245).

- **Canonical chat wire format:** stream-message kinds 9
  (`KIND_STREAM_MESSAGE`) and 40002 (`KIND_STREAM_MESSAGE_V2`) are accepted
  on chat ingestion alongside the legacy kind-1 text note, and published
  messages carry the canonical `["h", <channel-uuid>]` channel tag (NIP-29);
  the NIP-10 `e` root/reply thread-tag format is confirmed upstream for the
  upcoming reply composer — the wire-format dependency of issue #243 is
  resolved.

### Fixed

- **Ask grounding** — a natural-language question now grounds when ANY
  significant query term (stopwords and <3-char tokens dropped) appears in the
  indexed chat message content, instead of requiring the entire question as a
  literal substring; the whole phrase is still one of the terms, all
  tenant/tombstone/metadata scoping is unchanged, and the term match is fully
  parameterized (P13/P14 dogfood regression).
- **Fresh installs** — a new migration renames `templates.module_config` to
  `templates.application_config` (the cutover renamed the code but never the
  column), restoring first-boot default template seeding; the pilot release
  job now verifies real backend readiness via the proxied `/health/ready`
  endpoint instead of nginx's static `/health` (#220).
- **Authorization** — creating a group share now requires the caller to hold at
  least the permission being granted on the resource (previously any group
  member could grant a group, including themselves, arbitrary access to any
  resource); moving a folder now requires Edit on the target parent; shared
  recipients can create/rename/move folders and move files inside shared
  folders, and shared Admin recipients can delete mixed-ownership trees
  (#218, #221, #222).
- **Invites** — the emailed invite link is now built from the server's
  configured public URL instead of client-supplied input; invitees are placed
  in the inviter's tenant (not a hardcoded nil tenant); concurrent accepts no
  longer surface as 500s; passwords are length-bounded (#218).
- **Realtime** — WebSocket connections now reject disabled/deleted accounts,
  matching the HTTP layer; the OIDC post-login redirect rejects backslash and
  control-character bypasses; client IP extraction trusts the proxy-appended
  `X-Forwarded-For` entry (nginx now overwrites the header with the real
  remote address), so per-IP rate limits can no longer be evaded by spoofing
  (#218).
- **Uploads** — the resumable-upload completion now verifies the assembled
  blob size against the declared size, and replication jobs reference the
  persisted file-version row (previously a dangling id could fail replication
  on overwrite edits) (#223).
- **Sync** — a failed remote fetch or an unreadable local subtree now aborts
  the sync cycle instead of deleting local/server content; delete planning
  preserves edited files (re-upload/download) instead of destroying them;
  unparseable server timestamps no longer cause infinite resync loops; an
  unknown event cursor returns an explicit error instead of a silent
  "caught up" page (#219, #224).
- **Object GC** — re-enqueuing a released blob resets its attempt history so a
  previously-retried candidate is not re-held after a single transient failure
  (#225).
- **Frontend security** — markdown file previews are sanitized (stored-XSS via
  malicious file contents); external links open with `noopener,noreferrer`;
  OIDC, file download/preview, folder download, and avatar URLs honor the
  configured API base URL; the root page waits for the session bootstrap
  before redirecting (#226).
- **Ops** — the sqlx offline query cache is regenerated to match the current
  schema, removing orphaned Module-era metadata entries.
- **Permission-aware unified search v1** (ADR-0036) — a single
  `POST /api/v1/search` endpoint returns ranked Files/Notes and Buzz Chat
  results for one query. Candidates come from Files metadata, the
  permission-aware note index (keyword + existing vector similarity), and the
  Memory catalog; **every result is reauthorized by its CURRENT owning
  source** (`SourceAuthorizer` → Files `PermissionResolver` / Chat →
  `BuzzAuthority`), snippets are built only from authorized source content,
  and a stale or malicious index hint can never appear in a response. Ranking
  is deterministic (exact/prefix/substring + occurrence scores, dedupe by
  canonical `ResourceRef`); results carry `elembra://` citation refs that
  reauthorize when opened. Keyword search works without embeddings/AI
  providers. Cross-tenant candidates cannot appear; a Buzz outage denies Chat
  candidates while Files results still return. Search remains independently
  usable when no LLM provider is configured.
- **Ask Workspace / cited RAG v1** — answers are generated only from source
  content freshly authorized and materialized through the owning Files or Buzz
  contract. Stable `ResourceRef` citations are validated against the supplied
  context; insufficient evidence and unavailable providers degrade cleanly.

## [0.7.0] - 2026-08-08

### Added

- Deterministic ascending/descending date sorting for mail lists (#182): both the imported ("Saved to RustShare") list and the remote IMAP folder list accept `sort=date_desc` (default, newest first) or `sort=date_asc` (oldest first), reject unknown values with a 400, and order deterministically by message date with an id/UID tiebreak. The Mail UI gains a sort toggle whose preference is persisted globally in `localStorage`.
- Added safe WebUI editing for eligible vault files. Vaults now have a `write_policy` (`read_only`, `web_editing_enabled`, or `sync_client_only`) defaulting to `read_only`. The WebUI can load and save Markdown/text files through `GET/PUT /api/vault-sync/v1/vaults/{id}/content/{*path}` when `web_editing_enabled` is set, using optimistic revision locking to prevent silent overwrites. Added `PATCH /api/vault-sync/v1/vaults/{id}/write-policy` for policy updates, a vault detail page policy selector, and a `VaultFileEditor` component with dirty state, conflict handling, and save shortcuts.
- Added RustShare Mail Phase 3: IMAP selected import. Users can connect IMAP accounts with encrypted credentials, browse folders and messages, and create import jobs that copy selected messages into RustShare as durable mail artifacts. Includes account management, an import-job worker, audit events, and REST endpoints for accounts, folders, messages, and jobs.
- Added RustShare Mail Phase 4: archive jobs. Users can create folder/date-range IMAP archive jobs that incrementally copy messages into RustShare, resume from the last imported UID, apply optional retention soft-deletion, and retry failed runs with exponential backoff. Includes audit events and REST endpoints under `/api/v1/mail/accounts/{id}/archive-jobs` and `/api/v1/mail/archive-jobs/{id}`. Refs #147.
- Added RustShare Mail Phase 5 WebUI client. Users can manage IMAP accounts, browse folders and message summaries, queue selected imports, view archive/import status, read imported mail with sanitized HTML, inspect attachments, and manage links to RustShare objects.
- Added reliable RustShare Mail move and archive actions. Single and bulk archive buttons file messages into the account's `\Archive`-role folder (with a clear error when none exists), IMAP servers without UID MOVE now fall back to a UIDPLUS-gated COPY + delete sequence instead of failing outright, bulk actions report per-item failures and keep failed messages selected for retry, and toolbar/bulk buttons are disabled while a request is in flight to prevent duplicate submissions. Refs #184.

### Changed

- `rustshare-desktop status` now derives its output from the sync manager state instead of a hardcoded value; the standalone CLI still reports Idle until daemon-state reporting is wired up.
- Releases are now triggered by tag push or manual dispatch only; the release workflow no longer waits for CI to pass on the tagged commit (both the workflow_run auto-trigger and the CI-completion gate were removed). Run the full validation suite before tagging, as documented in `docs/release-process.md`.
- Consolidated the root and backend Cargo workspaces into one unified workspace with a single `Cargo.lock`, removing the nested `backend/Cargo.toml` workspace and eliminating ambiguous dependency resolution.
- Reduced development and test build overhead by setting `debug = 1` in the `dev` and `test` Cargo profiles; this preserves line-level debugging while shrinking the target directory and improving test-linking times.
- Updated CI so documentation-only and frontend-only changes no longer trigger the full Rust workflow; the DCO check now runs in its own always-on workflow.
- Hardened RustShare Mail daily-use workflows with idempotent outbound sends, account-bound sender identities, SMTP timeouts, durable import status, bounded classic search, IMAP special-use folders, modified UTF-7 labels, inline-image rendering, explicit partial-send warnings, safer draft replacement/cleanup, and reference-aware object cleanup queueing.
- Fixed RustShare Mail mailbox action gating so read/unread, archive, and trash buttons each key on their own folder availability, blocked scheme-relative and uppercase-scheme remote images in sanitized HTML, and kept deferred content-addressed blob keys from starving the object cleanup queue.
- Polished RustShare Mail release readiness: the local copy of sent mail now retains its Bcc recipients, reply headers emit RFC 5322 angle-bracketed message ids, mail view events no longer fail reads, import-job listings are bounded, the message-page composer tracks drafts end-to-end (update on re-save, discard after send, SMTP guard, forward attachment race), saving a draft reflects the real save result, the dead folder-mapping settings section and unreachable IMAP TLS options were removed, and the published OpenAPI contract was refreshed with a CI freshness check.
- Hardened RustShare Mail outbound safety: plaintext SMTP modes persisted before the ban are now rejected at send and test time, and send idempotency claims left pending by a crashed send are reclaimed after ten minutes so retries with the same key are never blocked forever. Fixed the integration-test environment-variable toggle so concurrent plaintext-SMTP tests no longer race and unset the override mid-send.
- Fixed a rustls 0.23 startup panic that blocked Gmail/real-provider IMAP and SMTP tests: the server now explicitly installs the `aws-lc-rs` CryptoProvider before any TLS handshake.
- Added an operator opt-in (`RUSTSHARE_ALLOW_INTERNAL_MAIL_SERVERS=true`) for self-hosted or air-gapped deployments to use internal/private IMAP and SMTP servers; `localhost` remains rejected for SSRF safety.
- Expanded the RustShare-style Mail workspace into a responsive three-pane webmail client with mailbox counts, remote message reading, bulk actions, search, move/star/delete controls, reply/reply-all/forward threading, drafts, attachments, RustShare imports, and synchronization activity. Settings → Mail was redesigned as account list plus selected-account details with collapsible sections, one unified save workflow, saved-vs-replace password states, and a Gmail provider preset.
- Fixed IMAP message listing against servers that return raw UTF-8 in ENVELOPE responses (e.g. Stalwart with UTF8=ACCEPT): message summaries are now fetched via `BODY.PEEK[HEADER]` and parsed with mailparse, which handles both RFC 2047 encoded-words and raw UTF-8.
- The compose dialog now uses compact labeled To/Cc/Bcc/Subject rows, an inline attachment strip, and a compact action footer. Forwards no longer emit `In-Reply-To`/`References` headers, and forward drafts no longer persist the original message as a reply target, so forwarded mail starts a fresh thread in recipients' clients.
- Compose now has a rich-text body editor (the same TipTap stack as the note editor) with a compact formatting toolbar; Cc/Bcc fields reveal on demand. Outbound mail and drafts carry a real `text/html` alternative part rendered from sanitized Markdown, so sent mail renders as formatted HTML in recipients' clients instead of wrapped plain text.
- Fixed imported mail and draft listings returning 500: the `mail_messages.reference_ids` column aliasing broke the runtime row mapping in the paginated message and draft queries after a struct rename, which also made imported mail invisible in the workspace.

### Removed

- Desktop real-time WebSocket sync notifications were removed; they were never wired up (the daemon always ran without a WebSocket URL). Periodic 30s full sync is unchanged.
- Removed the unused collaboration (Yjs) editor dependencies from the frontend.

### Fixed

- Reworked Vault Markdown editing into a visible two-pane workspace with the standard RustShare rich-text toolbar, a full-height scrollable editor, and automatic editor focus after selecting a manifest file; plain `.txt` files retain a simple notepad-style editor.
- Quoted the space-containing `RUSTSHARE_DEMO_VIEWER_DISPLAY_NAME` value in `.env.example` and made `scripts/final-launch-smoke.sh` extract only the variables it needs from `.env` via grep/sed instead of sourcing the file, so `.env` values can no longer break or execute inside the smoke script. Refs #132.
- Fixed `scripts/final-launch-smoke.sh` CSRF handling to match the backend's double-submit protection: the smoke script now reads the `rustshare_csrf_token` cookie from its login cookie jar and sends it as the `X-Rustshare-Csrf` header on every mutating authenticated request instead of a static `1`, which previously 403'd all mutations. Refs #132.
- Documented that the auto-generated admin bootstrap password is written to container-local storage once, does not survive container recreation, and must be recorded immediately; `RUSTSHARE_ADMIN_PASSWORD` in `.env` before first start is now documented as the durable alternative across README.md, docs/DEPLOYMENT.md, `.env.example`, and `scripts/pre-flight.sh` output. Refs #132.
- Distinguished a confirmed missing object-storage bucket from unreachable endpoints or rejected credentials at startup: only a real NotFound/NoSuchBucket (HTTP 404) falls into the bucket-creation path, while connection and 403 errors now fail fast with an actionable endpoint/credentials message. Refs #154, #132.
- Documented secret generation (`scripts/pre-flight.sh` or manual values) as a required quickstart step in README.md and docs/DEPLOYMENT.md, added expected startup duration and a first-start troubleshooting subsection (secret validation errors, unreachable RustFS, bootstrap admin password retrieval). Refs #154, #132.
- Extended `scripts/final-launch-smoke.sh` with nginx health and proxied backend readiness assertions and with share revocation coverage (public link returns 404/410 after revocation; internal share disappears from the recipient's list). Refs #154, #132.
- Added a backend liveness healthcheck (`/health` via wget) and `restart: unless-stopped` policies for postgres, rustfs, backend, and nginx to the base `docker-compose.yml`; nginx now proxies `/health/ready` to the backend. Refs #154, #132.
- Made WebUI vault Markdown editing reliable and conflict-safe (#185): structured 409 conflict bodies (`current_rev`, `server_sha256`) now propagate through the frontend API client; a dirty editor warns on refresh/tab close (`beforeunload`), in-app navigation (`beforeNavigate`), and file switching; conflicts show a recovery panel (copy changes to clipboard, download local version, reload server version after confirmation) instead of reload-and-lose; conflicts whose server content is identical to the editor content (SHA-256 match) silently adopt the server revision instead of alarming the user; added HTTP integration coverage for the `/content/*` vault-sync endpoints.
- Fixed mail attachment filenames, metadata, and downloads (#183): imported mail attachments can now be downloaded via `GET /api/v1/mail/messages/{id}/attachments/{attachment_id}` serving the exact stored bytes (object-store blob with linked-file fallback; missing blobs and cross-tenant access return 404), and remote IMAP messages now expose a raw `.eml` download via `GET /api/v1/mail/accounts/{id}/messages/{uid}/source`. The message detail page offers a per-attachment Download action, the remote viewer gains a Download .eml toolbar action, and duplicate attachment filenames are distinguished by an index badge.
- WebUI bug-bash fixes for issue #186 (WB-001 through WB-012): the login page shows "Invalid email or password" instead of a raw "Unauthorized"; dashboard recent activity uses grammatical "You created …" copy and neutral "A file"/"A folder" labels instead of "Unknown"; the files toolbar's icon-only New folder/Upload buttons have accessible names; the note editor header no longer overlaps or clips its actions at 390px; imported mail stays reachable in "Saved to RustShare" without an IMAP account; the mail module restores its list context (mailbox/account/folder/search) after a detail round-trip; the mail bulk-action bar and remote attachment chips wrap/truncate at narrow widths; the shares page fits 390px viewports; the admin sidebar collapses behind a hamburger below md; and date/time display is unified through the shared `format.ts` policy (relative for lists/feeds, one absolute format for details).
- Fixed `scripts/backup-stack.sh` failing during the configuration snapshot: the archive referenced `PRODUCTION_READINESS.md` at the repo root, but the file lives at `docs/PRODUCTION_READINESS.md`, so `tar` errored and the backup aborted before writing `manifest.env`/`SHA256SUMS`. The snapshot now includes `docs/PRODUCTION_READINESS.md` and the backup completes (exit 0, manifest + checksums written).
- Fixed `docker-compose.restore-drill.yml` using `postgres:16-alpine`, which lacks the `vector` extension the v0.7.0 schema requires — the restore drill now uses `pgvector/pgvector:pg16` (matching the base compose image) so the documented restore procedure works against a v0.7.0 backup.

### Security

- Sanitized response filenames on every mail download path (remote/imported attachment, imported/remote `.eml` source) with one shared Content-Disposition builder: an ASCII-only, injection-proof `filename=` fallback (control characters stripped, quotes/backslashes/slashes neutralized, `..` traversal collapsed, length capped, Windows reserved device names prefixed) plus an RFC 5987 `filename*` carrying the safe Unicode original. Storage blob keys are never exposed in responses (#183).
- Added safe asynchronous garbage collection for orphaned global `blobs/<sha256>` objects, with durable coalesced candidates, a 24-hour default grace period, cross-process writer/collector locking, global reference checks, leased workers, conservative retry, metrics, and disabled-by-default operator controls.
- Separated the Notes filename from the first Markdown H1: the note name is now independently editable, changing the H1 does not rename the note, and renaming the note does not rewrite the H1.
- Corrected Kanban comment actor attribution so the comment author matches the authenticated actor.
- Made the internal-mail-server validation tests deterministic by serializing environment-variable mutations with an async mutex and restoring values after each test.
- Restored skipped `FileThumbnail` lifecycle tests and added coverage for prop-change replacement and object-URL cleanup.
- Hardened the production Compose contract by requiring same-host external TLS termination on a dedicated loopback port, preserving the validated upstream HTTPS scheme, probing dependency readiness, and pinning RustFS to an immutable image digest.
- Audited and hardened permission-aware AI indexing. All indexed note chunks now carry a canonical `IndexAclProjection` resolved from the authoritative permission model; retrieval pre-filters by tenant, caller principals, visibility, and embedding policy; missing, malformed, stale, and cross-tenant ACL data fail closed; share revocation and note lifecycle events propagate to the index without requiring a full rebuild. Added backend-agnostic contract tests against both `InMemoryVectorStore` and `PgVectorStore`.
- Mail module: remote images in message previews and imported message bodies are now blocked by default so opening a message never triggers external image requests, with a privacy notice and an explicit per-message "Load remote images" action in both the IMAP preview and the imported message page. `cid:` embedded images now resolve in the IMAP preview via the attachment download endpoint, and remote `srcset` candidates are stripped alongside `src`. The imported-parts endpoint gained an opt-in `load_remote_images=true` query parameter and reports blocked images via the `X-Mail-Blocked-Remote-Images` response header. Refs #181.
- Fixed high-severity `nanoid` advisories (GHSA-28wg-ghj8-5hjv / GHSA-2v37-7h3g-55p8) in the frontend dependency tree: the npm `overrides` now pin `nanoid` to patched releases (`^3.3.17` / `^5.1.16`), clearing the high-severity findings from `npm audit` (two moderate advisories remain, tracked upstream).

### Documentation

- Aligned metadata-backend support and launch-readiness claims around PostgreSQL production deployments and target-environment release gates.

## [0.6.0] - 2026-06-29

### Added

- Added streaming download support for object storage via `ObjectStore::get_stream`, preserving Content-Type and preserving Content-Length when integrity verification does not require EOF validation. Authenticated file downloads, file previews, and public-share downloads now return a streaming body instead of buffering the entire object in memory.
- Added multipart upload streaming to temporary files, with automatic cleanup on success and error, and configurable size limits.
- Added unit and integration tests for large-object streaming upload/download, resumable-upload abort/cleanup, and low-memory `ObjectStore::get_stream` consumption.
- Added request-scoped correlation IDs. Every HTTP request receives an `X-Request-ID` (preserved from the client when valid, otherwise generated), propagated into tracing spans as `request_id`, and returned in response headers.
- Added `X-Tenant-ID` header support for unauthenticated public-share and public-chat-unfurl requests.
- Added tenant-scoped public share link resolution. `get_share_by_token`, `validate_and_create_session`, and `get_public_share_info` now require a `tenant_id` and reject cross-tenant share tokens with `ShareNotFoundByToken`.
- Added `tenant_id` to share-session JWT claims so share-session routes can scope share lookups to the issuing tenant.
- Added HMAC-SHA256 signature verification for incoming chat webhook events.
- Added operational runbooks for backup/restore and security incidents.
- Added production-readiness documentation (`docs/PRODUCTION_READINESS.md`) summarizing completed workstreams, residual risks, and operator checklists.
- Implemented a functional admin SMTP test action. `POST /api/v1/admin/config/smtp/test` now sends a real test email to the acting admin's address using the stored SMTP configuration, replacing the previous `501 Not Implemented` stub.
- Added ACL-aware indexing contract for OKF notes. Indexed note chunks now carry `NoteAclPayload` (tenant, workspace, note id, source file/folder ids, owner, read ACL, visibility, ACL hash/version, embedding policy). `ContentIndexer` supports `index_note`, `search_with_acl`, `update_note_acl`, and `remove_note_chunks`. `NoteService` emits indexing callbacks through an optional `NoteIndexSink`, wired to the shared `ContentIndexer` when AI is enabled.
- Wired real permission-resolver principals into the AI index. `NoteIndexSink` now resolves owner, direct-share, group-share, and public principals so indexed chunks carry accurate `read_acl` values instead of the owner placeholder.
- Persisted the AI vector index in PostgreSQL using pgvector. Added `note_index_chunks` table and `PgVectorStore` implementation; production builds use the database backend while in-memory storage remains available for tests.
- Added frontend conflict-resolution actions for OKF notes, allowing users to choose YAML, folder-name, or a custom title when the note frontmatter and bundle metadata disagree.
- Added purpose color tags for files and notes. Users can assign a color to a file from the file browser and to a note from the note editor; colors are persisted on the file record (for files) and in note sidecar metadata (for notes) and returned in folder/share listings.
- Added full item action menus to Decisions, Meetings, and Standups module lists, matching the Notes module: Show attachments, Rename, Move to folder, Duplicate, and Delete. Added backend `move` and `duplicate` endpoints for all three module types.

### Changed

- Aligned maximum upload size configuration with the existing `MAX_UPLOAD_SIZE_MB` environment variable (default 5000 MB) for authenticated file uploads and file updates.
- Restored distinct trust-boundary limits for public-share uploads (`MAX_PUBLIC_UPLOAD_SIZE`, 100 MB) and resumable chunk uploads (`MAX_CHUNK_SIZE`, 100 MB).
- Enforced HTTPS-only webhook registration; HTTP URLs are allowed only in debug builds or when `RUSTSHARE_ALLOW_HTTP_WEBHOOKS` is set to `"true"` or `"1"`.
- Switched session and CSRF cookie defaults to `Secure=true`. Opting out requires explicitly setting `RUSTSHARE_SESSION_COOKIE_SECURE=false` (or the legacy `SESSION_COOKIE_SECURE=false`).
- CI/CD workflows now generate per-run secrets via `openssl rand` instead of using hardcoded values.
- Updated `docs/security-model.md` and `docs/architecture.md` to document tenant isolation, secret rotation, webhook security, and request correlation IDs.
- Bumped the OpenAPI specification version from `1.0.0` to `2.0.0` to signal breaking contract changes (tenant-scoped share sessions, optional `X-Tenant-ID` on public endpoints, new admin/security response fields).

### Deprecated

### Removed

- Removed the no-op PostgreSQL RLS context middleware. The middleware set `app.current_tenant_id` / `app.current_user_id` on a connection that was returned to the pool before handlers ran, so handler queries never saw the context. Repository-level tenant filtering remains the primary isolation mechanism.
- Removed the `rustshare migrate-notes-okf` CLI binary and the OKF notes migration helpers (`NoteMigrationReport`, `migrate_notes_to_okf`, migration integration tests). No production deployments have legacy notes to migrate, so the migration path is unnecessary.

### Fixed

- Fixed the back button in the Markdown editor to return to the previous `/files` location (including folder and filter state) instead of always going to `/notes`.
- Fixed the Markdown editor formatting toolbar so it remains visible (sticky) at the top of the editor while scrolling through long documents.
- Fixed the app layout height for non-files pages so the Markdown editor fills the available viewport and scrolls internally, keeping both the document header and formatting toolbar visible on long notes.
- Sanitized `Content-Disposition` filename parameters to strip control characters, backslashes, and quotes.
- Fixed resumable upload chunk integrity validation so `Content-MD5` is verified as MD5 instead of being compared to SHA-256 chunk hashes.
- Fixed resumable upload completion to assemble chunks through streaming temporary files instead of materializing full files in memory.
- Fixed concurrent resumable chunk uploads by using conditional chunk object writes and merging upload-session chunk state.
- Fixed ignored backend tests by re-enabling, replacing, or removing them with documented justifications.
- Resolved clippy warnings across all targets.
- Renamed the notes module primary action from "Create from Template" to "New note" and made the action label respect the module configuration instead of a hardcoded string.
- Addressed `cargo audit` advisories for `rustls-webpki` and RSA.
- Fixed permission resolver caching so source-aware lookups preserve owner, direct-share, group-share, inherited, and no-permission sources.
- Fixed inherited folder permission aggregation to select the highest active user share instead of an arbitrary share.
- Added object-store integrity checks for content-addressed `blobs/{sha256}` uploads and downloads.
- Fixed Markdown table preprocessing so backslashes no longer multiply on each save/load round-trip. Cell content is now rendered through markdown-it, preserving inline formatting and consuming escape sequences correctly.
- Fixed Markdown table serialization so cell content is treated as inline text. This prevents unnecessary escaping of block markers such as `1.`, `-`, and `#` at the start of a table cell.
- Fixed the Notes module list so clicking a note opens the note editor (`note.md`) instead of the folder bundle.

### Security

- Added pre-commit/CI secret-scan gate to block hardcoded secrets in CI/CD, config, and shell files.
- Hardened multi-tenant isolation for share links: cross-tenant share tokens are no longer resolved.
- Enforced admin authentication on all `/api/v1/admin/*` routes, including chat integration and replication admin endpoints.
- Removed hardcoded credentials from GitHub Actions workflows.
- Documented required production secrets and rotation guidance in `docs/DEPLOYMENT.md`, `docs/CI_SECRETS.md`, and `.env.example`.
- Hardened chat webhook URLs against SSRF: registration and dispatch now reject loopback, private IPv4, link-local, multicast, CGNAT, localhost, and IPv4-mapped IPv6 addresses, with a 5-second DNS timeout and re-validation at dispatch time to mitigate DNS rebinding.
- Added replay-age checks for incoming chat webhook events: timestamps outside `RUSTSHARE_WEBHOOK_MAX_AGE_SECONDS` (default 300) are rejected without revealing that the failure was a replay.
- Re-verify current folder write permission when completing resumable uploads, and use current public-share permissions instead of stale JWT permission claims for public folder uploads.
- Prevented password-protected public share info from exposing filename, size, MIME type, or folder name before password-backed session creation.
- Restricted private user-share chat unfurls to the share recipient in the requesting tenant.
- Added explicit wrong-tenant regression coverage for infrastructure file and folder repository lookups.
- Disabled implicit object-store bucket creation by default; local/dev deployments can opt in with `RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET=true`.

## [0.5.1] - 2026-06-12

### Fixed

- Aligned `Cargo.lock` and `backend/Cargo.lock` with the `0.5.0` workspace version. The `v0.5.0` tag shipped with internal crates still listed as `0.1.0` in the lockfiles; this hotfix regenerates both lockfiles and bumps `backend/Cargo.toml` `workspace.package.version` to `0.5.0` for consistency.

## [0.5.0] - 2026-06-12

### Added

- Added automatic OpenAPI specification generation (`/api-docs/openapi.json`) and Swagger UI integration via utoipa.
- Added optional bearer-token authentication for the Prometheus `/metrics` endpoint (`METRICS_API_TOKEN`).
- Added pagination support for file, folder, share, and module list endpoints.
- Added retention cleanup support and admin replication summary endpoints.
- Added OpenAPI annotation tooling (`backend/scripts/add_openapi_annotations.py`).

### Changed

- Redesigned the workspace overview dashboard to be backend-driven by enabled module metadata.
- Bumped Rust and npm dependencies via Dependabot rollup.
- Hardened CI pipelines: added PostgreSQL service to dependency checks, pinned `aws-smithy-types` and `time` for build compatibility, and enforced DCO sign-off.

### Removed

- Removed stale root files and directories: `CLAUDE.md`, `convert_files.py`, `quick-fix.sh`, `test-deployment.sh`, root `package-lock.json`, and the `rustshare_public_preview_handover/` directory.

### Fixed

- Fixed unbounded list views in the frontend by walking paginated endpoints for decisions, standups, meetings, shares, kanban boards, and brainstorming boards.
- Fixed CSRF lockout when a browser holds a stale session cookie but no CSRF cookie by exempting `POST /api/v1/auth/login` from CSRF checks.
- Fixed hardcoded database credentials in test code; tests now require `DATABASE_URL` or a local `.env` file.
- Fixed overlapping `/openapi.json` route.

### Security

- Removed hardcoded credentials from scripts and test helpers.
- Restricted access to the Prometheus `/metrics` endpoint with an optional bearer token.
- Improved dependency auditing with `cargo-deny` and `cargo-audit` configurations.

## [0.4.0] - 2026-06-05

### Added

- Added third-party vault synchronization with Obsidian vault support.
- Added `/api/vault-sync/v1` endpoints for vault creation, listing, manifest retrieval, file upload/download/delete/rename, and device registration.
- Added the `rustshare-vault-sync` Obsidian plugin for manual vault synchronization.
- Added vault file metadata, badges, and Obsidian deep links in the web UI.
- Added undo and redo controls to the markdown and note editor toolbars.

### Changed

- Hardened vault sync state convergence and consistency behavior.
- Reduced the vault sync PR surface while preserving the v1 API contract.

### Fixed

- Fixed file content API prefix handling.
- Fixed folder drag-and-drop uploads in the web UI so dropped folders preserve their hierarchy.
- Fixed PDF previews in the web UI by allowing same-origin framing for file preview responses.
- Fixed vault sync atomic revision increments for upload, delete, and rename operations.
- Fixed vault sync handling for non-UUID device IDs when creating vaults.
- Fixed vault sync RLS, deleted-file filtering, API contract edge cases, content length handling, and unique-name behavior.
- Fixed the Obsidian plugin to detect MIME types and avoid unnecessary CSRF headers.

### Security

- Added vault sync authorization and tenant isolation coverage.

## [0.3.0] - 2026-06-02

Stable release for the `0.3.0` release line.

## [0.3.0-rc.1] - 2026-05-31

### Added

- Added backend activity feed support with cursor pagination and frontend activity wiring.
- Added readiness checks for database, object storage, events, and auth dependencies, with AI treated as optional.
- Added module event types and WebSocket invalidation coverage for module edits.
- Added shared UI states for loading, empty, error, offline, disabled, and unauthorized module workflows.
- Added canonical module/template contracts and expanded cross-tenant, share-link, attachment, search, AI permission, and module permission tests.

### Changed

- Dashboard module rendering is now backend-driven through enabled module metadata instead of a static frontend registry.
- Module defaults now normalize toward canonical `/Workspace/<Module>` paths while preserving read compatibility for legacy roots.
- Documented permission-visible dashboard summary semantics, including directly shared Kanban boards whose module root is not shared.
- Documented attachment folder side-effect rules: upload may create the `attachments/` folder, while read/list/delete paths must not.

### Fixed

- Fixed tenant propagation across services, handlers, WebSocket auth, and collaboration paths.
- Fixed public share access checks so revoked and expired shares are revalidated per request.
- Fixed activity event filtering for stored JSON event types.
- Fixed search and AI permission filtering to avoid exposing unauthorized content.
- Fixed attachment path traversal, hidden-file, metadata filtering, and portability edge cases.
- Kanban attachment deletion now rejects non-attachment files without deleting them or creating a missing `attachments/` folder.
- Kanban dashboard summaries now include directly shared board folders even when `/Workspace/Kanban` itself is not shared.

### Security

- Hardened tenant isolation and authorization contracts across module, share, search, AI, public upload, and attachment flows.

## [0.2.0] - 2026-05-26

### Added

- Add opt-in, dry-run-first cleanup for tenant-scoped orphaned Files-backed Memory chunks, with durable cursors, fenced leases, retries, and admin status.

- Real-time WebSocket sync for module edits, with collaborative cursor support and conflict resolution.
- Note bundle architecture: notes now store as folders with `index.md`, `.rustshare.json`, and `events.jsonl`, enabling richer metadata and attachment handling.
- H1-based folder rename on save: editing the top-level heading in a note automatically renames its backing folder.
- Cross-user share isolation tests and public share validation.

### Changed

- **Dependency updates:**
  - Rust: `rand` 0.9 (with API migration), `keyring` 4.0, `uuid` 1.23, and other cargo dependency bumps.
  - Frontend: 37 npm dependency updates including SvelteKit, TanStack Query, and Excalidraw.
  - Docker: Node.js 22 base image update.

### Fixed

- **Meeting note creation:**
  - Fixed routing so folder-backed module artifacts (meetings, standups, kanban, notes, etc.) navigate to their dedicated editor instead of the generic file browser.
  - Added a title prompt in `MeetingsModuleView` instead of silently creating an "Untitled Meeting Note."
  - Fixed default meeting and standup `.rustshare.json` template schemas to match `MeetingMetadata` and `StandupMetadata` structs.
- **Frontend type safety:** Fixed pre-existing svelte-check and eslint errors across `MarkdownEditor`, `KanbanCardModal`, `Topbar.test`, admin forms, and dashboard widgets.
- **Backend tests:** Hardened integration tests for cross-user isolation, validated JSON doctests, and brainstorming handler formatting.
- **CI:** Added `RUSTFS_ALLOW_INSECURE_DEFAULT_CREDENTIALS` to integration test workflow; fixed DCO sign-off checks.

[Unreleased]: https://github.com/kubedoio/rustshare/compare/v0.8.0-alpha.1...HEAD
[0.8.0-alpha.1]: https://github.com/kubedoio/rustshare/compare/v0.7.0...v0.8.0-alpha.1
[0.7.0]: https://github.com/kubedoio/rustshare/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/kubedoio/rustshare/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/kubedoio/rustshare/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/kubedoio/rustshare/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/kubedoio/rustshare/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/kubedoio/rustshare/compare/v0.3.0-rc.1...v0.3.0
[0.3.0-rc.1]: https://github.com/kubedoio/rustshare/compare/v0.2.0...v0.3.0-rc.1
[0.2.0]: https://github.com/kubedoio/rustshare/compare/v0.1.1...v0.2.0
