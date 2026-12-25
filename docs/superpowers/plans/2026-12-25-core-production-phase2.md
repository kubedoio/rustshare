# Core Production Phase 2 Verification & Supply-Chain Hardening Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close verified CI test-selection and orphaned-test gaps, unify SQLx CLI and Postgres CI pins, run sole-admin recovery on an isolated database, make readiness probes fail fast within a bounded deadline, and pin all GitHub Actions by immutable commit SHA with CI guards preventing regression.

**Architecture:** Parallel implementation on disjoint file sets in isolated git worktrees from `origin/main` (`577ede09`): Backend track (`backend/**` only, in the integration worktree) and CI/Workflows track (`.github/workflows/ci.yml`, `.github/workflows/integration-tests.yml`, `.github/workflows/pilot-release.yml` plus two new `scripts/*.py` files, in a separate worktree). After review and cherry-pick integration, one sequential Supply-Chain track pins all GitHub Actions to commit SHAs and adds an action-pin guard. The controller runs full baselines and repeated spec/quality/security/ponytail review rounds until a complete round reports zero actionable findings.

**Tech Stack:** Rust 1.97.1 (Axum, tokio `time::timeout`, sqlx `0.8.6`), Python 3.12 (`tomllib`, `unittest`, optional PyYAML-free stdlib checks where stated), GitHub Actions YAML, disposable local Docker containers (PostgreSQL pgvector + RustFS on unused loopback ports with cleanup traps).

---

## Scope boundaries, safety rules, and verified non-goals

### Hard safety rules

- Never touch `/srv/data01/projects/rustshare` root checkout files, `.env`, `.elembra/`, `backend/.env`, or running containers (`rustshare-*`, `buildx_buildkit_*`), or host ports `5432`, `5439`, `9000`, `9009`, `9001`, `9010`, `6379`.
- Never read `.env` files. `backend/server/tests/common/mod.rs` calls `dotenvy::dotenv().ok()` — Phase 2 WebSocket tests will NOT use `common::setup_test_server()` and integration worktrees contain no `.env`. Always pass explicit `DATABASE_URL` in subprocess env and `env -u PGHOST -u PGPORT -u PGDATABASE` style clean env when running DB tests.
- Disposable local DB tests MUST use plain `DATABASE_URL` with **no query string** and DB name starting with `rustshare_test` (`test_guard.rs` validates this).
- Never push branches, open PRs, comment on GitHub, merge PRs, or change GitHub repository settings/branch protection in Phase 2 (local implementation + review loops only).
- All commits use DCO sign-off (`git commit -s`). Stage explicit files only (`git add <files>`, never `git add -A` or `git add .`).
- Do not modify `Cargo.lock` or add dependencies. Do not touch `.sqlx/` or SQL queries in production paths.
- Use `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4` for all cargo commands. Run `cargo fmt --all --check` and targeted clippy with `-D warnings` on changed packages before committing.

### Verified non-goals (with evidence — do not "fix" these)

- **`Collect pilot evidence and diagnostics` exit 1 after failed Trivy policy is intentional fail-closed gating**, not a bug: the step refuses unsafe evidence upload and a separate `if: failure()` step (`Prepare sanitized scan diagnostics on qualification failure`) uploads the safe-log attribution bundle (verified on run `51677382839`, which uploaded diagnostic artifact `17785614740`-style outputs and SARIF). Leave this logic unchanged.
- **`glibc` `CVE-2026-146838` is still unfixed upstream** (`distroless/base-nossl-debian13:nonroot` digest still `sha256:a6d287ece9070d33e24682f426e24c95f3ee30ca5a5ffc0826d6be87aba0441b`, `FixedVersion=None`). Do not weaken Trivy policy or bump base images to random digests in this phase.
- **Do not mutate GitHub branch-protection required-checks lists or enable Dependabot/secret-scanning toggles** (owner/admin settings, outside local repo code). Workflows will be made PR-ready and run on PR CI where applicable; adding them as required contexts is documented for the owner.
- **Do not enable `docker-compose.prod.yml` DB/S3 role defaults or destructive GC defaults** in this phase (upgrade-sensitive deployment changes requiring operator sign-off).
- **Do not wire the five unreferenced Playwright specs or full two-version upgrade harness in this batch** (they need dedicated environment/cohort setup; keep Phase 2 bounded and verifiable). Mention as remaining follow-up in final report.

### Phase 2 security and verification note (for review records)

- **Supply chain:** every external `uses:` action reference becomes a full 40-character commit SHA (`# <tag>` comment kept for readability/Dependabot), with explicit `toolchain` and `tool` inputs preserved where the mutable ref previously carried that meaning. Guard script prevents reintroduction.
- **Verification completeness:** six previously uncompiled test files (optimistic conflict, folder cascade, version restore, and WebSocket auth/sync/catch-up) are registered and executed against real disposable services; ordinary non-ignored test targets (integration/binary) run in CI alongside the existing ignored sweep; sole-admin password recovery test runs on a dedicated fresh database instead of being skipped everywhere.
- **Runtime resilience:** `/health/ready` dependency probes get a local 3-second timeout per dependency so a wedged database/S3 connection cannot hang readiness indefinitely. Probe failures map to the existing generic unhealthy messages without leaking internals.

---

## Task 1: Bound readiness probe durations per dependency

**Owner:** Backend track in `/srv/data01/projects/rustshare/.worktrees/prod-phase2-integration` on branch `fix/core-production-phase-2`.
**Files:**
- Modify: `backend/server/src/handlers/health.rs` only (tests in its existing `mod tests` at bottom).

Context verified:
- `readiness_check` (`health.rs:75-133`) awaits `sqlx::query("SELECT 1").fetch_one(state.metadata_store.pool())`, `state.object_store.health_check()`, `sqlx::query("SELECT 1").fetch_one(state.event_store.pool())`, and `check_auth_health(&state)` which runs `sqlx::query("SELECT COUNT(*) FROM user_sessions LIMIT 1")` (`health.rs:211-217`) with NO timeout. Existing `evaluate_readiness` requires `database`, `object_storage`, `event_delivery`, `auth_session` all `healthy`.

Design:
- Constant `const READINESS_DEPENDENCY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);`
- Generic tiny helper:
```rust
async fn within_deadline<F, T>(duration: std::time::Duration, future: F) -> Option<T>
where
    F: std::future::Future<Output = T>,
{
    tokio::time::timeout(duration, future).await.ok()
}
```
- Apply `within_deadline(READINESS_DEPENDENCY_TIMEOUT, fut).await` to all four probes:
  - `database`: match `within_deadline(..., sqlx::query("SELECT 1").fetch_one(...)).await`: `Some(Ok(_))` healthy; `Some(Err(e))` -> existing `tracing::error!(error = %e, ...)` + `ComponentHealth::unhealthy("database connectivity failed")`; `None` -> `tracing::warn!(component = "database", timeout_secs = READINESS_DEPENDENCY_TIMEOUT.as_secs(), "Readiness probe timed out")` + `ComponentHealth::unhealthy("database readiness check timed out")`.
  - `object_storage`: same pattern -> `ComponentHealth::unhealthy("object storage readiness check timed out")` on `None`.
  - `event_delivery`: `let event_db_ok = matches!(within_deadline(READINESS_DEPENDENCY_TIMEOUT, sqlx::query("SELECT 1").fetch_one(state.event_store.pool())).await, Some(Ok(_)));` — timeout or error both yield `ComponentHealth::unhealthy("event store database connectivity failed")` (existing message; optional add timeout-specific warning log with no secrets). Preserve `broadcaster_ok` check unchanged.
  - `check_auth_health`: pass deadline or use constant inside `check_auth_health` wrapping session `sqlx::query` -> on `None` log warn and return `ComponentHealth::unhealthy("session table readiness check timed out")` (JWT round-trip before DB check stays synchronous/fast as today).

- [ ] **Step 1: Write failing tests first** in `health.rs` `mod tests`:
Use a slow future (NOT `pending()` — guarantees no hang even on broken implementation) to get clean fast RED:

```rust
#[tokio::test]
async fn within_deadline_returns_value_when_future_finishes_in_time() {
    let got = within_deadline(std::time::Duration::from_millis(200), async { 42 }).await;
    assert_eq!(got, Some(42));
}

#[tokio::test]
async fn within_deadline_expires_slow_future() {
    let started = std::time::Instant::now();
    let got = within_deadline(std::time::Duration::from_millis(20), async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        42
    })
    .await;
    assert_eq!(got, None);
    assert!(started.elapsed() < std::time::Duration::from_millis(180));
}
```
To get runtime RED without hanging: initial stub `within_deadline` body `Some(future.await)` -> test 2 fails in 200ms with `left: Some(42), right: None` and elapsed assertion fails. Then implement `tokio::time::timeout(...).await.ok()` for GREEN. Also add a test `tokio::time::timeout` error-mapping helper if extracted (keep simple: `within_deadline` tests suffice plus existing readiness tests all pass).

- [ ] **Step 2: Run RED**
`SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib health::tests` -> expect `within_deadline_expires_slow_future` fails on assertion/elapsed, other tests pass. Record exact output.

- [ ] **Step 3: Implement and wire all four probes.** Ensure `cargo fmt` clean.

- [ ] **Step 4: Run GREEN**
`SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib health` -> PASS (new + all existing health/readiness tests).
`SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo clippy -p rustshare-server --lib -- -D warnings` -> PASS.

- [ ] **Step 5: Commit**
`git add backend/server/src/handlers/health.rs && git commit -s -m "fix(health): bound readiness dependency probes with timeout"`

---

## Task 2: Register and run the six orphaned integration test files

**Owner:** Backend track (same worktree, sequential after Task 1, separate commit(s)).
**Files allowed ONLY under `backend/`:**
- Modify: `backend/server/Cargo.toml` (append six `[[test]]` entries; `Cargo.lock` MUST remain unchanged)
- Modify test-only code as needed: `backend/tests/conflict_detection.rs`, `backend/tests/folder_cascade.rs`, `backend/tests/version_restore.rs`
- Preferred for WebSocket tests: **rewrite/rework the three WebSocket test files onto the modern `calendar_harness` pattern** — `backend/server/tests/websocket_catchup.rs` may move or remain at its path (keep paths registered exactly to avoid confusion: register `backend/server/tests/websocket_catchup.rs`, `backend/server/tests/websocket_multidevice.rs`, `backend/server/tests/websocket_sync.rs` via `[[test]]` with `path = "tests/websocket_*.rs"` — verify how existing `backend/server/tests/*.rs` entries declare `path` in `backend/server/Cargo.toml`, e.g. `path = "tests/share_acl_propagation.rs"` at line ~492!). Do NOT edit `backend/server/tests/common/mod.rs` unless needed for `#[allow(dead_code)]` compile fixes on shared helpers (prefer NOT touching `common/mod.rs` so existing 9 test targets stay untouched — self-contained helpers in a local `mod ws_support` inside ONE new file? Each test target compiles standalone so share via a new subdirectory module `backend/server/tests/ws_common/mod.rs` declared as `mod ws_common;` — subdirectory modules are NOT picked up by Cargo as test targets under `autotests = false` and our Task 5 guard scans only top-level `*.rs` files!).
- Do NOT touch `backend/crates/**` production code or `backend/server/src/**` production handlers/routes (Task 1 already owns `health.rs`). If a stale test only compiles by changing production APIs, STOP and report with evidence rather than changing production contracts.

### Exact verified facts about the six files
- `autotests = false` in `backend/server/Cargo.toml`; currently 100 `[[test]]` entries exist. Six top-level `.rs` files are absent from `[[test]]` paths and therefore NEVER compiled or run by Cargo.
- `backend/tests/conflict_detection.rs` (4 `#[ignore]` tests), `folder_cascade.rs` (4), `version_restore.rs` (5): self-contained helpers (`setup_test_env`, `create_test_user`, `create_file_service`, etc.) reading `DATABASE_URL`, `S3_ENDPOINT`/`RUSTFS_ENDPOINT`, `S3_REGION`/`RUSTFS_REGION`, `S3_BUCKET`/`RUSTFS_BUCKET`, calling `ObjectStore::new_with_options(..., auto_create_bucket: true).with_blob_lock_pool(pool.clone())` and `FileService` / `FolderService` methods directly. Expect possible `FileService` constructor/method signature drift — adapt test calls to current `backend/crates/core/src/services/file_service.rs` / `folder_service.rs` signatures (read them first) while preserving every test assertion's intent (version numbers, conflict errors, content hashes, cascade deletions). Remove/update stale doc comments only where wrong after fixing (e.g. keep correct run command).
- `backend/server/tests/websocket_catchup.rs`, `websocket_multidevice.rs`, `websocket_sync.rs`: all tests are `#[ignore]`, call `common::setup_test_server()` which returns dummy `"http://localhost:8080"` WITHOUT starting any server and `common::create_test_token(state)` for a random UUID NOT in DB, and two call `common::connect_websocket`/`common::upload_test_file` that do not exist. **Do not use that stale harness.** Replace their server/auth setup with the proven live-WebSocket pattern from `backend/tests/organization_admin_offboarding_test.rs:244-314` and `backend/tests/support/calendar_harness.rs`:
  - For tests under `backend/server/tests/`, `mod support;` path resolution: check where `support` lives — `backend/tests/support/calendar_harness.rs` is outside `backend/server/tests/`, so from a file in `backend/server/tests/` declare `#[path = "../../../tests/support/calendar_harness.rs"] mod calendar_harness;` OR `#[path = "../../../tests/support/mod.rs"] mod support;` — compute exact relative path from `backend/server/tests/websocket_sync.rs`: `../../../tests/support/mod.rs` -> resolve `backend/server/tests/../../../tests/support/mod.rs` = `<repo>/tests/support/mod.rs` (WRONG!). Correct relative path from `backend/server/tests/` directory to `backend/tests/support/`: `../../tests/support/mod.rs` (`backend/server/tests/../..` = `backend/`, then `tests/support/mod.rs` -> `backend/tests/support/mod.rs` = `../../tests/support/mod.rs`). Verify with `test -f` before using. Note `calendar_harness.rs` itself may have submodule `#[path]` or sibling imports — if `calendar_harness.rs` imports sibling modules expecting to be under `support`, importing via `#[path = "../../tests/support/mod.rs"] mod support;` preserves directory context so `support::calendar_harness` works cleanly; check `backend/tests/support/mod.rs` exists and what `mod calendar_harness` declaration looks like first. If cross-directory path is awkward, copying minimal self-contained setup or placing WebSocket tests at `backend/tests/` with proper `[[test]] path = "../tests/websocket_*.rs"` is allowed — keeping paths under `backend/tests/` matches `mod support;` natively like `organization_admin_offboarding_test.rs`! **Recommended:** move the three WebSocket test files to `backend/tests/websocket_catchup.rs`, `backend/tests/websocket_multidevice.rs`, `backend/tests/websocket_sync.rs` (via `git mv`) and register them with `path = "../tests/websocket_*.rs"`, so `mod support;` resolves natively to `backend/tests/support/mod.rs` just like `organization_admin_offboarding_test.rs`. Update Task 5 guard expectation accordingly: final registered paths are `backend/tests/` for all 6 (and `backend/server/tests/` has no new orphans — controller verifies all 6 original unregistered paths gone or registered via `git mv`).
  - In WebSocket tests (place in `backend/tests/` via `git mv` from `backend/server/tests/` and update `[[test]]` `path` to `"../tests/websocket_*.rs"` so `mod support;` resolves natively to `backend/tests/support/mod.rs` — verify `backend/tests/support/mod.rs` has `pub mod calendar_harness;`) use:
    - `let _serial = support::calendar_harness::SERIAL.lock().await;`
    - `support::calendar_harness::assert_local_database();`
    - `let state = support::calendar_harness::setup_test_env().await;` and `let pool = state.db_pool.clone();`
    - `let tenant = Uuid::new_v4();` + insert tenant row via exact SQL `INSERT INTO tenants (id,name,created_at,updated_at) VALUES ($1,$2,NOW(),NOW())` (`organization_admin_offboarding_test.rs:120-126`)
    - real user insert via `INSERT INTO users (id,tenant_id,username,email,password_hash,display_name,is_admin,storage_quota) VALUES ($1,$2,$3,$4,'test-hash',$3,false,10737418240)` (`organization_admin_offboarding_test.rs:54-58`, random username/email per user) and token via `support::calendar_harness::create_auth_token(&state, user_id, tenant_id)` (signature verified at `calendar_harness.rs:671: pub fn create_auth_token(state: &AppState, user_id: Uuid, tenant_id: Uuid) -> String`).
    - Bind real server:
    `let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let addr = listener.local_addr().unwrap();` serve `rustshare_server::routes::sync_routes()` (route `/api/ws` verified at `routes.rs:1769`; merge `file_routes()` or trigger uploads via `state` `FileService` if HTTP upload route is needed — merging `sync_routes().merge(rustshare_server::routes::file_routes())` before `.with_state(state.clone())` is fine if no overlapping route paths; verify at compile/runtime) with `.with_state(state.clone())` in `tokio::spawn` and `ws_server.abort()` at the end of each test (or RAII guard dropping/aborts so even on panic no lingering server — tests run in-process and abort on test process exit anyway, explicit `.abort()` at end is enough).
  - Connect with `IntoClientRequest` and `Authorization: Bearer <token>` (proven at `organization_admin_offboarding_test.rs:305-311`, `ws_auth.rs` imports `bearer_token_from_headers` and validates principal in DB). Unauthenticated connect test expects error (`connect_async(url).await` -> `Err` or HTTP 401 handshake failure).
  - Preserve real assertions: multi-device broadcast delivers to all 3 devices with same event id; catchup receives 5 events after reconnect (`event_id` field or check `sync.rs` handler message schema — read `backend/server/src/handlers/sync.rs` message format! If current sync message field is not `"event_id"`/`"event_type"` = `"FileUploaded"`, update assertions to match actual documented protocol in `sync.rs` with concrete evidence in summary — never weaken to vacuous `assert!(true)` or bare sleep without verification; `test_catchup_with_invalid_id` currently only sleeps 500ms and asserts nothing — improve to assert connection stays open and no panic/close frame error or returns bounded response within timeout). Remove obsolete assertions only with protocol-source evidence cited in summary.
  - Clean up created users/files at test end where practical (or run each test binary against fresh disposable DB so residue cannot leak between files).

- [ ] **Step 1: Baseline + manifest test first**
Add six `[[test]]` entries to `backend/server/Cargo.toml` matching file locations (`../tests/*.rs` for `backend/tests/` files, `tests/*.rs` for `backend/server/tests/` files — confirm exact relative format from existing entries).
Run RED compile check:
`SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --no-run --test conflict_detection --test folder_cascade --test version_restore --test websocket_catchup --test websocket_multidevice --test websocket_sync`
Expected RED: compile failures from stale `common` helpers / missing functions / service signature drift. Record exact compiler errors (bounded).

- [ ] **Step 2: Adapt test-only code to compile cleanly**
Fix test-only API calls, move WS files to `backend/tests/` with `git mv` (if chosen) and update `[[test]]` paths, replace stale dummy-URL harness with live ephemeral `TcpListener` + `sync_routes` + DB-backed user/JWT as specified. Do NOT delete test cases to make build pass and do NOT change production APIs.
Run compile GREEN: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --no-run` (compiles ALL registered test targets, lib, bins) and `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo clippy -p rustshare-server --tests --all-features -- -D warnings`.

- [ ] **Step 3: Start isolated disposable PostgreSQL + RustFS (strict safety script)**
Run a single Bash script with cleanup trap — never touch any `rustshare-*` container:
```bash
PG_CTR=rs-p2-b-pg
S3_CTR=rs-p2-b-rustfs
for name in "$PG_CTR" "$S3_CTR"; do
  if docker ps -aq --filter "name=^/${name}$" | grep -q .; then echo "Refusing: ${name} exists"; exit 1; fi
done
# Refuse if candidate ports already listen
if ss -ltn | grep -E ':(55481|55482|55483)\b'; then echo "Ports busy"; exit 1; fi
trap 'docker rm -f "$PG_CTR" "$S3_CTR" >/dev/null 2>&1 || true' EXIT
PGPW="$(openssl rand -hex 16)"
S3KEY="$(openssl rand -hex 12)"
S3SEC="$(openssl rand -hex 24)"
docker run -d --name "$PG_CTR" -e POSTGRES_USER=rustshare -e POSTGRES_PASSWORD="$PGPW" -e POSTGRES_DB=rustshare_test -p 127.0.0.1:55481:5432 pgvector/pgvector@sha256:ccc6e83d6e35e931dc7c5def2022729d5a6c370318d099181995567ff1fb4d6b >/dev/null
docker run -d --name "$S3_CTR" -e RUSTFS_ROOT_USER="$S3KEY" -e RUSTFS_ROOT_PASSWORD="$S3SEC" -e RUSTFS_DATA_DIR=/data -e RUSTFS_LOGS_DIR=/logs -p 127.0.0.1:55482:9000 -p 127.0.0.1:55483:9001 rustfs/rustfs@sha256:60f4f2f41ce95216f8cac676e69f9d90c0bfec458a3bc7fd7fb9b7c2452ac57a >/dev/null
for i in $(seq 1 45); do docker exec "$PG_CTR" pg_isready -U rustshare -d rustshare_test >/dev/null 2>&1 && break; sleep 1; done
for i in $(seq 1 45); do (echo > /dev/tcp/127.0.0.1/55482) >/dev/null 2>&1 && break; sleep 1; done
```
Then run migrations with local sqlx-cli **0.8.6** (`/root/.cargo/bin/sqlx --version` confirm `0.8.6`):
`PATH="/root/.cargo/bin:$PATH" DATABASE_URL="postgres://rustshare:${PGPW}@127.0.0.1:55481/rustshare_test" sqlx migrate run --source backend/migrations`
Export test env for subprocess (plain URLs, no query string!):
- `DATABASE_URL="postgres://rustshare:${PGPW}@127.0.0.1:55481/rustshare_test"`
- `S3_ENDPOINT=http://127.0.0.1:55482`, `RUSTFS_ENDPOINT=http://127.0.0.1:55482`, `S3_REGION=us-east-1`, `RUSTFS_REGION=us-east-1`, `S3_BUCKET=rustshare-test-orphan`, `RUSTFS_BUCKET=rustshare-test-orphan`
- `RUSTSHARE_TEST_DISPOSABLE_DB=1`, `RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE=1`, `RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET=true`
- Clean `PGHOST PGPORT PGDATABASE` from env (`env -u PGHOST -u PGPORT -u PGDATABASE ...`) so libpq vars cannot redirect connections. Run from integration worktree root (which has NO `.env`).

- [ ] **Step 4: Run all 20 recovered ignored tests sequentially against disposable services**

```bash
for t in conflict_detection folder_cascade version_restore websocket_sync websocket_multidevice websocket_catchup; do
  env -u PGHOST -u PGPORT -u PGDATABASE SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 \
    RUSTSHARE_TEST_DISPOSABLE_DB=1 RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE=1 \
    cargo test -p rustshare-server --test "$t" -- --ignored --test-threads=1
done
```
(Keep all `DATABASE_URL`, `S3_*`/`RUSTFS_*` env exported in the Bash script.)
Expected: all 20 tests pass (13 service-level + 7 WebSocket). If cross-test residue causes failures, reset by creating fresh per-group DBs named `rustshare_test_<group>` on the same disposable container + `sqlx migrate run` for each and passing that `DATABASE_URL` per target. Fix real test bugs if tests reveal legitimate product defects — report separately before touching production code outside Task 1 (if a genuine production bug is proven with failing test and file:line, STOP and report to controller for decision rather than hiding or silently expanding scope). Also record runtime duration of the 6 targets to confirm CI `--ignored` sweep addition stays within 45-minute Integration job budget.

- [ ] **Step 5: Clean up containers and verify**
Trap removes containers; verify `docker ps -a --format '{{.Names}}' | grep -E '^rs-p2-b-'` returns empty. Verify `git status --short` shows no `Cargo.lock` or `.sqlx` changes and no `.env` files.

- [ ] **Step 6: Commit**
Stage explicit files (`backend/server/Cargo.toml`, test files moved/modified — `git add -u` on those explicit paths or list them; do NOT stage anything outside `backend/`). One commit for Task 2 separate from Task 1:
`git commit -s -m "test(integration): register and run orphaned conflict and websocket tests"`
Run `cargo fmt --all --check` and `python3 scripts/check_handler_sql.py` before committing.

---

## Task 3: Align SQLx CLI and Postgres pins and run SQLx/Test on PRs (`ci.yml`)

**Owner:** CI track in `/srv/data01/projects/rustshare/.worktrees/prod-phase2-ci` on branch `fix/core-phase2-ci-tests` (create from integration plan commit `BASE_SHA` — controller creates worktree).
**Files:**
- Modify: `.github/workflows/ci.yml` only for this task (test added in Task 5).

Facts verified on `origin/main`:
- `Cargo.lock` has `sqlx` version `0.8.6` (`integration-tests.yml:113` already installs `sqlx-cli` `0.8.6`).
- `ci.yml` installs `sqlx-cli --version 0.9.1` at FOUR places: `test` (~line 276), `migration-baseline` (~309), `sqlx-check` (~374), `coverage` (~417).
- `pgvector/pgvector:pg16` floating tag appears in `services:` of `test` (~252), `migration-baseline` (~284), and `coverage` (~393). Canonical pinned image used in `docker-compose.yml` and `integration-tests.yml`: `pgvector/pgvector@sha256:ccc6e83d6e35e931dc7c5def2022729d5a6c370318d099181995567ff1fb4d6b`.
- `sqlx-check` currently has NO `services:` block and runs manual `docker run -d ... pgvector/pgvector:pg16` + `sleep 5` with fixed port `5432`.

Changes:
1. All four `cargo install sqlx-cli --version 0.9.1` -> `--version 0.8.6` (keep each line's other flags exactly as-is: `--features postgres --locked`).
2. Replace all `image: pgvector/pgvector:pg16` in `ci.yml` with `image: pgvector/pgvector@sha256:ccc6e83d6e35e931dc7c5def2022729d5a6c370318d099181995567ff1fb4d6b` (exact 3 occurrences).
3. In `sqlx-check` job add a `services:` block identical in structure to `test` job's `services.postgres` (use pinned digest above, `POSTGRES_PASSWORD: ${{ needs.generate-secrets.outputs.pg_password }}`, health-cmd `pg_isready`, same intervals, `ports: ["5432:5432"]` — match existing list syntax `- 5432:5432`), placed at same indentation level as `runs-on`/`needs`. Delete the `Start PostgreSQL` step containing `docker run -d` and `sleep 5` entirely. Keep `Run migrations` and `Check sqlx prepare` (`cargo sqlx prepare --workspace --check -- --all-targets --all-features`) unchanged. Keep `env` `DATABASE_URL` pointing to `localhost:5432/postgres` (service maps port 5432 on host).
4. Remove `if: github.event_name != 'pull_request'` from **`test`** and **`sqlx-check`** jobs ONLY (keep `migration-baseline` unchanged, keep `build-release` and `coverage` skipping PRs to bound PR runtime). Now `Test` and `SQLx Prepare Check` run on PR CI and verify the CLI 0.8.6 change on our PR before merge.

- [ ] **Step 1: Validate offline**
Run PyYAML `yaml.safe_load` on `.github/workflows/ci.yml` and assert in Python:
- `jobs['sqlx-check']['services']['postgres']['image']` contains `@sha256:` and steps have no `docker run -d` or `sleep 5`;
- `jobs['sqlx-check']` and `jobs['test']` have no `'pull_request'` exclusion in `if`;
- every `cargo install sqlx-cli` run string contains `--version 0.8.6` and no `0.9.1` remains in `ci.yml`.
(These assertions become part of `test_ci_verification_gates.py` in Task 5 — write tests first and watch RED before editing `ci.yml` per Task 5 TDD instructions, or implement test in Task 5 order: do Task 5 test-writing FIRST against unmodified workflows, then Tasks 3 & 4 workflow edits, then run GREEN — see combined TDD order note below.)

- [ ] **Step 2: Commit**
Commit `ci.yml` separately from `integration-tests.yml` + `pilot-release.yml`:
`git add .github/workflows/ci.yml && git commit -s -m "ci: align sqlx cli, pin postgres services, run sqlx and unit tests on PRs"`

---

## Task 4: Execute ordinary tests and isolated sole-admin recovery (`integration-tests.yml`)

**Owner:** CI track (same CI worktree, sequential after Task 3).
**Files:**
- Modify: `.github/workflows/integration-tests.yml`
- Modify: `.github/workflows/pilot-release.yml` (line ~1533 `sqlx-cli --version 0.9.1` -> `--version 0.8.6`, preserving `--locked --no-default-features --features postgres,rustls` flags)

Context verified on `origin/main`:
- `integration-tests.yml` `integration-tests` job (`timeout-minutes: 45`, `services.postgres` digest-pinned with `POSTGRES_HOST_AUTH_METHOD: trust`, `POSTGRES_DB: rustshare_test`, `POSTGRES_USER: rustshare`, `DATABASE_URL: postgres://rustshare@localhost:5432/rustshare_test`).
- Shared ignored sweep (`Run all integration tests` around `:316-332`) runs `cargo test --workspace --all-features -j 1 -- --ignored --skip ... --skip admin_recovery_increments_credential_version --test-threads=1` with `RUSTSHARE_TEST_DISPOSABLE_DB: "1"` and `RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE: "1"`.
- `admin_recovery_increments_credential_version` in `backend/crates/storage/src/metadata.rs:11207` is `#[ignore] // Requires a database with no other enabled administrator.` and reads `DATABASE_URL` (`setup_test_db` uses `std::env::var("DATABASE_URL")`, `sqlx` crate `0.8.6`). Package name is `rustshare-storage`.
- `sqlx-cli` installed in job (`0.8.6` matching workspace `sqlx 0.8.6`).

Changes:
1. `pilot-release.yml`: replace `sqlx-cli --version 0.9.1` with `sqlx-cli --version 0.8.6` (only occurrence in file; keep flags).
2. In `integration-tests.yml`, KEEP `--skip admin_recovery_increments_credential_version` on the shared sweep, and add TWO new steps immediately after `Run all integration tests`:
   - Step `Run ordinary non-ignored workspace tests`:
     - `env:` `SQLX_OFFLINE: "true"`, `RUSTSHARE_TEST_DISPOSABLE_DB: "1"`, `RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE: "1"`, `RUSTSHARE_SCIM_BEARER_TOKEN` generated inline in shell (`export RUSTSHARE_SCIM_BEARER_TOKEN="$(openssl rand -hex 32)"`) and Buzz test env exports copied from the ignored sweep (`RUSTSHARE_TEST_BUZZ_SOURCE_DIR`, `RUSTSHARE_TEST_BUZZ_TARGET_DIR`, `RUSTSHARE_TEST_BUZZ_BINARY`, `RUSTSHARE_TEST_BUZZ_BINARY_SHA256` — harmless and consistent if any test reads them).
     - `run:` `cargo test --workspace --all-features -j 1 --no-fail-fast --lib --bins --tests -- --test-threads=1` (runs non-ignored lib, binary, and integration test functions — skips `#[ignore]` tests which are already covered by the sweep). Controller verified `--lib --bins --tests` flags work together. Use `--no-fail-fast` so every failing target is reported in one CI run. (Do NOT pass `--test-threads` to doctests since `--doc` not selected.)
     - Budget note: current `integration-tests` job on PR #736 took ~22-24 min; ordinary non-ignored tests add a modest increment. Monitor PR CI runtime; job timeout stays 45 min (raise to 60 only if measured run exceeds ~38 min — controller handles after CI observation).
   - Step `Run sole-admin recovery on an isolated database`:
     - `env:` `SQLX_OFFLINE: "true"`, `RUSTSHARE_TEST_DISPOSABLE_DB: "1"`.
     - `run:` block (bash):
       ```bash
       set -euo pipefail
       isolated_db="rustshare_test_sole_admin_recovery"
       isolated_url="${DATABASE_URL%/*}/${isolated_db}"
       psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS ${isolated_db}" -c "CREATE DATABASE ${isolated_db}"
       DATABASE_URL="$isolated_url" sqlx migrate run --source backend/migrations
       DATABASE_URL="$isolated_url" cargo test -p rustshare-storage --lib admin_recovery_increments_credential_version -- --ignored --exact --test-threads=1
       ```
       Database name `rustshare_test_sole_admin_recovery` starts with `rustshare_test_` (passes disposable guards), plain `isolated_url` has no query parameters (matches `DATABASE_URL` shape), fresh DB contains zero other admins, and `sqlx` CLI `0.8.6` is already installed in job. `DROP DATABASE IF EXISTS` only drops that fixed literal disposable DB name on CI's disposable service Postgres.

- [ ] **Step 1: Validate locally on disposable Postgres for sole-admin flow (strict isolation)**
Run a self-contained Bash script with trap cleanup:
- Container name `rs-p2-c-soleadmin-pg` (refuse if name already exists; check port `55491` not listening via `ss -ltn`; map ONLY `127.0.0.1:55491:5432`), image `pgvector/pgvector@sha256:ccc6e83d6e35e931dc7c5def2022729d5a6c370318d099181995567ff1fb4d6b`, user `rustshare`, password random hex, DB `rustshare_test`, `trap 'docker rm -f rs-p2-c-soleadmin-pg' EXIT`. Ready loop via `docker exec ... pg_isready`.
- Run `sqlx migrate run --source backend/migrations` (local `/root/.cargo/bin/sqlx` `0.8.6`) into `postgres://rustshare:<pw>@127.0.0.1:55491/rustshare_test`.
- **Precondition RED proof (exact verified SQL — `users.tenant_id` defaults to nil UUID, no tenant FK required):** run
  `psql "$MAIN_TEST_URL" -v ON_ERROR_STOP=1 -c "INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota) VALUES (gen_random_uuid(), 'probe_other_admin', 'probe_other_admin@test.local', 'hash', 'Probe', true, 10737418240)"`
  on `rustshare_test` (main disposable URL on port `55491`), then run
  `env -u PGHOST -u PGPORT -u PGDATABASE DATABASE_URL="$MAIN_TEST_URL" SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-storage --lib admin_recovery_increments_credential_version -- --ignored --exact --test-threads=1`.
  Expected: FAIL (recovery refuses because two enabled admins exist — `recover_sole_enabled_admin_password_hash` rejects non-1 count). Delete the probe row afterwards (`DELETE FROM users WHERE username = 'probe_other_admin'`) before creating/using the fresh DB for GREEN. Record exact panic/error from `unwrap()` failure.
- Create fresh `rustshare_test_sole_admin_recovery` DB, run `sqlx migrate run` into it, run the exact test command with `DATABASE_URL` pointing to it -> PASS. Drop second DB or trap removes container; confirm `docker ps -a` has zero `rs-p2-c-*` containers.
- Run `bash -n` on extracted `run` scripts for both new steps and PyYAML parse of both workflows.

- [ ] **Step 2: Commit**
Stage the three workflow files (`integration-tests.yml` and `pilot-release.yml` here; `ci.yml` committed in Task 3) and commit `integration-tests.yml` + `pilot-release.yml` with:
`git add .github/workflows/integration-tests.yml .github/workflows/pilot-release.yml && git commit -s -m "ci(test): run ordinary non-ignored tests and isolated sole-admin recovery"`

---

## Task 5: Add orphan-test and CI verification guard scripts with TDD

**Owner:** CI track (same CI worktree, final CI task). **Do TDD for this task's tests FIRST before Tasks 3 and 4 edits** (recommended execution order inside CI worktree: write Task 5 test scripts -> run RED on unmodified workflows -> implement Tasks 3, 4, 5 script + `ci.yml` changes -> run GREEN -> make the three separate task commits specified above + guard commit below). If implementing Tasks 3/4 before writing tests, prove RED by running new tests against a temporary `git show origin/main:<file>` checkout in `/tmp` and record genuine failures on base content — never claim RED without evidence.

**Files:**
- Create: `scripts/check_registered_tests.py` (stdlib only — `tomllib`, `argparse`, `pathlib`, `tempfile`, `unittest` or plain self-check assertions, no PyYAML needed)
- Create: `scripts/test_ci_verification_gates.py` (`unittest.TestCase`, stdlib text parsing + optional PyYAML `try: import yaml except ImportError: yaml = None` pattern used by `scripts/test_pilot_policy_sarif.py`)
- Modify: `.github/workflows/ci.yml` (add new step in required `Format` job `fmt` — note its existing steps include `Check handler SQL baseline and negative fixture` at ~line 203)

### `scripts/check_registered_tests.py` requirements
- Default mode (no args): repo root = `Path(__file__).resolve().parents[1]`; parse `backend/server/Cargo.toml` via `tomllib.loads`; build set `declared = {(server_dir / item["path"]).resolve() for item in manifest.get("test", [])}`; assert every declared path `is_file()` (collect missing list); scan only top-level `sorted((root / "backend/tests").glob("*.rs"))` and `sorted((root / "backend/server/tests").glob("*.rs"))` (non-recursive so `common/mod.rs`, `support/*.rs` helper directories are ignored automatically — allow explicit constant `HELPER_TOP_LEVEL_FILES: frozenset[str] = frozenset()` default empty). Find `orphans = [path for path in scanned if path.resolve() not in declared]`. On any missing declared paths or orphans print clear error listing relative paths and exit 1; else print `All top-level integration test files are registered in Cargo.toml` and exit 0.
- `--self-test` mode: run inside `tempfile.TemporaryDirectory()` constructing a minimal layout `backend/server/Cargo.toml` + `backend/tests/a_test.rs` + `backend/tests/common/mod.rs` + `backend/server/tests/b_test.rs` (write minimal valid TOML `[[test]] name = ... path = ...` with `path` values relative to `backend/server/` using `../tests/a_test.rs` and `tests/b_test.rs`), run four checks via subprocess of `sys.executable` calling the script with an internal `--root <dir>` flag (hidden or documented `--root` argument defaulting to repo root — clean for testing!):
  1. complete manifest with nested helper dir -> exit 0;
  2. add unregistered `backend/tests/orphan_test.rs` -> exit non-zero and stderr/stdout mentions `orphan_test.rs`;
  3. remove that orphan and add missing declared `[[test]]` path `../tests/missing_test.rs` -> exit non-zero mentioning `missing_test.rs`;
  4. declare `backend/server/tests/c_test.rs` and write it -> exit 0.
  Print `registered-test self-test passed` and exit 0 on success.

### `scripts/test_ci_verification_gates.py` requirements (all run offline, no network/Docker)
Test methods (`unittest.TestCase`):
1. `test_all_sqlx_cli_installs_match_locked_sqlx_version`: parse `Cargo.lock` via regex `(?ms)^\[\[package\]\]\s*name = "sqlx"\s*version = "([^"]+)"` -> `0.8.6`; regex `sqlx-cli --version ([0-9.]+)` across `.github/workflows/*.yml` -> assert non-empty matches and every match equals locked version (this also guards `pilot-release.yml` and `ci.yml` and any future workflow!).
2. `test_ci_postgres_services_are_digest_pinned_and_sqlx_uses_services`: for `ci.yml`, every `image:.*pgvector` line contains `@sha256:`; `sqlx-check` section contains `services:` with `pgvector/pgvector@sha256:` and does NOT contain `docker run -d` or `sleep 5`.
3. `test_test_and_sqlx_prepare_jobs_run_on_pull_requests`: extract `test:` and `sqlx-check:` job blocks (or PyYAML jobs dict if `yaml` importable) and assert their `if:` (if present) does not exclude `pull_request` (assert `github.event_name != 'pull_request'` absent in both blocks).
4. `test_integration_runs_non_ignored_and_isolated_sole_admin_steps`:
   - `integration-tests.yml` has a step `Run ordinary non-ignored workspace tests` whose `run` contains `cargo test --workspace --all-features`, `--lib`, `--bins`, `--tests` and does NOT contain `-- --ignored`; assert `Format` or test presence via substring within that step slice (split on `- name:` so only this step's body is checked — guard marker count == 1!).
   - Step `Run sole-admin recovery on an isolated database` exists exactly once, contains `rustshare_test_sole_admin_recovery`, `sqlx migrate run --source backend/migrations`, `cargo test -p rustshare-storage --lib admin_recovery_increments_credential_version`, `--ignored`, and `DATABASE_URL="$isolated_url"` (or exact `DATABASE_URL="${isolated_url}"`).
   - Shared `Run all integration tests` step still contains `--skip admin_recovery_increments_credential_version` and `-- --ignored`.
5. `test_format_job_runs_new_guards`: `ci.yml` `Format` job block contains `python3 scripts/check_registered_tests.py` and `test_ci_verification_gates.py` (and `--self-test`).

Also write fixture negative tests inside `test_ci_verification_gates.py`? Not necessary if tests run against real files and we verify RED on base files before edit — record exact RED output on `origin/main` content (e.g. save modified workflow files aside, restore via `git show origin/main:.github/workflows/... > file`? **NEVER overwrite tracked files via shell redirection without care** — safer run test script against a temporary copy of repo scripts/workflows in `tempfile.TemporaryDirectory()` with env/arg `ROOT` override — add `--root` support or module-level `ROOT` env override `os.environ.get("CI_GATE_ROOT")` default repo root so RED runs read-only against temp directory populated with `git show` base files! Cleanest: `ROOT = Path(os.environ.get("CI_GATE_ROOT") or Path(__file__).resolve().parents[1])` and `Cargo.lock` read from `ROOT` — pass `CI_GATE_ROOT=<temp base snapshot>` for RED runs without touching any worktree file).

Wire into `.github/workflows/ci.yml` `fmt` (`Format`) job after the handler SQL check step:
```yaml
      - name: Check registered test targets and CI verification gates
        run: |
          python3 scripts/check_registered_tests.py
          python3 scripts/check_registered_tests.py --self-test
          python3 -m unittest discover -s scripts -p 'test_ci_verification_gates.py'
```
Important note for Track CI: on the standalone CI branch (without Track B's Cargo.toml edits), `python3 scripts/check_registered_tests.py` repo-mode **will fail on the 6 orphan files** — that is expected pre-integration. Verify `--self-test` passes and `test_ci_verification_gates.py` passes on Track CI branch, and controller runs repo-mode `check_registered_tests.py` after cherry-picking Track B.

- [ ] **Step 1: Run RED** with `CI_GATE_ROOT` pointing to temp snapshot of base `Cargo.lock` + `.github/` (extract via `git archive origin/main Cargo.lock .github | tar -x -C <tmp>`) -> run `test_ci_verification_gates.py` -> expect failures on sqlx version mismatch (`0.9.1` vs `0.8.6`), unpinned pgvector/manual docker run, PR-skip `if:`, missing new steps, missing Format wiring. Record exact failures count. Run `check_registered_tests.py --self-test` before creating script -> file missing failure; also test repo-mode on base root exits 1 listing exactly the 6 original unregistered files (`backend/tests/conflict_detection.rs`, `folder_cascade.rs`, `version_restore.rs`, `backend/server/tests/websocket_catchup.rs`, `websocket_multidevice.rs`, `websocket_sync.rs`) — this is a **real RED on repo state** recorded cleanly before Track B registers them (on CI worktree paths they are still unregistered, so `python3 scripts/check_registered_tests.py` on Track CI branch runs and exits 1 listing those 6 files — capture output as RED evidence!).

- [ ] **Step 2: Implement scripts, wire `Format`, and run GREEN on Track CI scope**
- `python3 scripts/check_registered_tests.py --self-test` -> PASS
- `python3 -m unittest discover -s scripts -p 'test_ci_verification_gates.py' -v` -> all pass
- `python3 scripts/check_registered_tests.py` on Track CI branch -> still exits 1 listing the 6 files (proves it detects real orphans; controller verifies exit 0 after integration with Track B).
- PyYAML `yaml.safe_load` all modified workflows in Track CI.

- [ ] **Step 3: Commit**
`git add scripts/check_registered_tests.py scripts/test_ci_verification_gates.py .github/workflows/ci.yml && git commit -s -m "ci(test): guard registered test targets and CI tool pins"`

---

## Task 6: Integration, controller local verification, and pre-supply-chain checks

**Owner:** Main controller (sequential after Track B and Track CI branches approved and cherry-picked).

1. Verify both track worktrees clean, only allowed files touched, DCO sign-offs on all commits, no `.env` or container leftovers (`docker ps -a --format '{{.Names}}' | grep -E '^rs-p2-'` -> empty).
2. Track B branch IS `fix/core-production-phase-2` in integration worktree (commits already on integration branch). Cherry-pick Track CI branch commits (CI commits in chronological order — include `ci.yml` task commit, integration/pilot commit, and guard commit; check `ci.yml` overlap: Track CI committed `ci.yml` twice (Task 3 and Task 5) — cherry-pick all CI branch commits in order so `ci.yml` changes apply cleanly).
3. Run on integrated branch:
   - `python3 scripts/check_registered_tests.py` -> MUST exit 0 now (Track B registered all 6 orphans); also run `--self-test` and `test_ci_verification_gates.py` -> PASS.
   - Confirm `Cargo.lock` unchanged vs `origin/main` (`git diff origin/main -- Cargo.lock` empty), `.sqlx` unchanged (`git diff --name-only origin/main -- .sqlx backend/.sqlx` empty — check actual `.sqlx` directory path `ls -d .sqlx backend/.sqlx 2>/dev/null`).
4. Add `CHANGELOG.md` entries in the **first** `## Unreleased` block (lines ~9+) for readiness probe timeouts, recovered test coverage, non-ignored/isolated test CI execution, and Action SHA pinning (after Task 7 lands — update once after Task 7 to avoid double changelog commits, or add now and amend later commit? Add single changelog commit after Task 7 so entries cover everything in one clean commit).

---

## Task 7: Pin all GitHub Actions to commit SHAs and add action-pin guard (sequential, after Task 6)

**Owner:** Supply-chain coder subagent on integration branch `/srv/data01/projects/rustshare/.worktrees/prod-phase2-integration` (after Task 6 verification and no other agents running).

Facts verified on `origin/main` (re-check on current integration HEAD after Task 6 — Task 3–5 changed some `ci.yml` lines but added NO new external `uses:` actions):
- 22 distinct external `action@ref` pairs, 165 non-SHA `uses:` occurrences:
  - `Swatinem/rust-cache@v2`, `actions/attest-build-provenance@v4`, `actions/checkout@v7`, `actions/download-artifact@v8`, `actions/github-script@v9`, `actions/setup-node@v7`, `actions/upload-artifact@v7`, `anchore/sbom-action@v0.24.4`, `aquasecurity/trivy-action@v0.36.0`, `codecov/codecov-action@v7`, `docker/build-push-action@v7`, `docker/login-action@v3` and `@v4`, `docker/metadata-action@v6`, `docker/setup-buildx-action@v4`, `docker/setup-qemu-action@v4`, `dtolnay/rust-toolchain@1.97.1`, `github/codeql-action/analyze@v4.39.5`, `github/codeql-action/init@v4.39.5`, `github/codeql-action/upload-sarif@v4.39.5`, `softprops/action-gh-release@v3`, `taiki-e/install-action@cargo-llvm-cov`.
- Special inputs required when replacing mutable refs with SHAs:
  - `dtolnay/rust-toolchain@1.97.1`: tag carries toolchain version; all 18 uses currently have NO `toolchain:` in `with:`. Pinned form must be `uses: dtolnay/rust-toolchain@<40hex> # 1.97.1` AND `with: toolchain: 1.97.1` (merge into existing `with:` block preserving `components:`/`targets:` if present, or create `with:` at step-child indentation if absent). YAML must parse `toolchain` value as string `'1.97.1'`.
  - `taiki-e/install-action@cargo-llvm-cov` (in `ci.yml` coverage step `Install cargo-llvm-cov`): branch/tag name carries tool name. Pinned form must be `uses: taiki-e/install-action@<40hex> # cargo-llvm-cov` plus `with:\n          tool: cargo-llvm-cov`.
  - Sub-path actions (`github/codeql-action/analyze` etc): repository to query for commit SHA is `github/codeql-action`, ref is `v4.39.5`; keep full subpath in `uses:` (`github/codeql-action/analyze@<sha> # v4.39.5`).

Implementation steps (strict):
1. Resolve each of the distinct `(repo_owner/repo_name, ref)` pairs via read-only API:
   `gh api "repos/${repo}/commits/${ref}" --jq .sha`
   Verify response is exactly 40 lowercase hex chars (`^[0-9a-f]{40}$`) and record mapping table `<action@ref> -> <sha>` in summary (never invent SHAs).
2. Edit workflow YAML files using a deterministic Python text transform that preserves all unrelated lines/comments:
   - For every `uses: <external>@<oldref>` line (not starting with `./` or `docker://`), replace with `uses: <same action path>@<sha> # <oldref>` (if an inline comment already exists, replace or preserve clean `# <oldref>`).
   - Handle `dtolnay/rust-toolchain` and `taiki-e/install-action` `with:` input insertion by line indentation without re-dumping whole YAML (never use `yaml.dump` over entire workflow files — it destroys formatting/comments). Run PyYAML `yaml.safe_load` on EVERY workflow file and explicitly assert `with['toolchain'] == '1.97.1'` and `with['tool'] == 'cargo-llvm-cov'` for those steps after transform.
3. Write `scripts/check_action_pins.py` (stdlib only; supports `--root <dir>` and `--self-test`) checking all `.github/workflows/*.yml` and `*.yaml` files via line/indent parser:
   - every non-local (`!startswith('./')` and `!startswith('docker://')`) `uses:` has `@` followed by exactly 40 lowercase hex SHA;
   - for `uses:` lines containing `dtolnay/rust-toolchain@`, the enclosing step's `with:` block contains key `toolchain:` with non-empty value; for `taiki-e/install-action@`, `with:` contains key `tool:` with non-empty value;
   - `--self-test` runs temp-dir fixtures via `--root` covering: valid SHA pins with required inputs -> pass; tag ref -> fail; `dtolnay/rust-toolchain` SHA without `toolchain` input -> fail; `taiki-e/install-action` SHA without `tool` input -> fail; local `./script` action without SHA -> pass.
   Also write `scripts/test_check_action_pins.py` (`unittest.TestCase`) testing the guard against temp fixtures AND asserting real repo `.github/workflows/` passes (so it works via `unittest discover`).
4. Wire into `.github/workflows/ci.yml` `Format` (`fmt`) job — append to the Task 5 guard step (or add its own step `Check GitHub Actions SHA pinning and self-test`):
   `python3 scripts/check_action_pins.py` and `python3 scripts/check_action_pins.py --self-test` and `python3 -m unittest discover -s scripts -p 'test_check_action_pins.py'`.
5. Run `actionlint` verification without installing on host:
   - Download via `gh release download --repo rhysd/actionlint` (pick a specific release tag, e.g. `v1.7.10` or latest tag queried read-only — pin exact tag) for `linux_amd64` tarball + checksums file into `/tmp/rs-p2-actionlint/`; verify tarball `sha256sum` matches checksums file before extracting/running. Run `actionlint` on ALL `.github/workflows/*.yml`.
   - Also run `actionlint` against pristine `origin/main` snapshot in `/tmp` to distinguish pre-existing findings from introduced ones (if baseline clean or same findings, require zero NEW findings; fix any new actionlint findings introduced by our edits). Delete `/tmp/rs-p2-actionlint` after recording results. If GitHub release download fails due network limits, report explicitly and fall back to `docker run --rm -v ... rhysd/actionlint@sha256:...` pinned image or document unable-to-run (do not claim actionlint passed if not run).
6. Verify guard on repo: `python3 scripts/check_action_pins.py` exits 0, `grep -rn 'uses:.*@' .github/workflows | grep -vE '@[0-9a-f]{40}([[:space:]]|#|$)' | grep -v 'uses: \./'` returns empty (adjust for inline comments carefully and report command output).

- [ ] **Step 1: TDD for guard scripts** — write `check_action_pins.py` `--self-test` and `test_check_action_pins.py` first; run `test_check_action_pins.py` real-repo test -> RED fails (165 tag refs before edit). Record failure count. Then apply action pinning -> real-repo guard tests PASS.

- [ ] **Step 2: Commit with DCO sign-off**
Stage explicit files (all modified `.github/workflows/*.yml`, `scripts/check_action_pins.py`, `scripts/test_check_action_pins.py`, and `.github/workflows/ci.yml` Format wiring) -> `git commit -s -m "ci(security): pin GitHub Actions to commit SHAs and guard pins"`.

---

## Task 8: Full baselines, repeated review loops until zero findings, and cleanup

**Owner:** Main controller coordinating subagents.

1. Add `CHANGELOG.md` entries in first `## Unreleased` block (timeout-bounded readiness probes, six recovered integration/WebSocket test suites, non-ignored and isolated sole-admin CI test runs, SQLx CLI aligned to workspace `0.8.6` with digest-pinned Postgres CI services, all GitHub Actions pinned by commit SHA with CI guard). Commit with `git commit -s -m "docs(changelog): record phase 2 verification and supply-chain hardening"`.
2. Per-track and integrated review order:
   - Run spec-compliance review on integrated implementation before code-quality review (per subagent-driven-development guidance) and fix confirmed spec gaps with TDD via coder subagents.
   - Then run parallel independent quality/security reviewers on exact `BASE_SHA..HEAD` range (`BASE_SHA = origin/main` `577ede09...` or plan commit — state exact):
     a) **Backend & test-recovery reviewer** (`health.rs` timeout semantics/readiness status correctness, `Cargo.toml` `[[test]]` registrations, adapted tests preserve or strengthen assertions, WebSocket real-server + DB user auth correct, disposable DB/S3 cleanup, no production service changes outside `health.rs`, no `.sqlx`/`Cargo.lock` drift, clippy/fmt clean).
     b) **CI & workflow integrity reviewer** (`ci.yml` `Test`/`SQLx Prepare Check` PR execution safety and job runtime impact, `sqlx-cli 0.8.6` matching lockfile and migrations, `services` port collisions, `integration-tests.yml` non-ignored sweep flags/skips/timeouts, sole-admin isolated DB naming/URL construction, `check_registered_tests.py` & `check_action_pins.py` non-vacuous parsing incl. multi-line `with:`, `taiki`/`dtolnay` input correctness, all SHAs genuine GitHub commit SHAs matching tags).
     c) **Cross-cutting tests & docs reviewer** (PR body/docs/changelog accuracy, Python test sensitivity/mutation resistance, non-vacuous assertions, no secrets/paths leaks, non-disposable guard compliance). Also run Ponytail over-engineering review on diff and apply concrete net-reducing cuts that do not weaken tests.
   - Fix every confirmed finding via coder subagents with DCO sign-off (`git commit -s`), re-run affected checks, and re-review the new exact `HEAD` in a fresh round until a complete review round reports zero actionable findings from all reviewers (`Lean already. Ship.` for ponytail).
3. Full fresh verification on final frozen HEAD (capture bounded logs, report exact counts):
   - `cargo fmt --all --check`
   - `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo clippy --workspace --all-targets --all-features -- -D warnings` (compiles all newly registered targets)
   - `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test --workspace --all-features --lib`
   - Targeted non-ignored DB-free tests touched/recovered that do not need external services (e.g. `public_share_download_header_test`) — run if quick; DB-backed ones verified in Track B's disposable containers and full integration CI when PR opened later.
   - `python3 scripts/check_registered_tests.py` and `--self-test`; `python3 scripts/check_action_pins.py` and `--self-test`; `python3 scripts/check_handler_sql.py`; `python3 scripts/check_core_mailparse_boundary.py --self-test`; `test_ci_verification_gates.py` and `test_check_action_pins.py` via unittest discover.
   - All existing Python contract scripts run per their working invocation (34/35 baseline; `test-monitoring-integration.py` guard still respected, never forced).
   - PyYAML parse of all workflows, `bash -n` on modified workflow shell blocks (extract with Python) and changed shell scripts, actionlint final pass (zero new findings vs baseline).
   - Frontend unchanged by Phase 2 (`git diff origin/main -- frontend/` empty expected — verify and state so; if empty, no frontend rebuild needed beyond noting unchanged from green `main`).
   - Confirm all commits DCO-signed and `git status` clean; confirm root checkout `/srv/data01/projects/rustshare` `HEAD` and `git status --porcelain` and `git diff` identical to pre-Phase-2 fingerprints (save fingerprints to `/tmp` at start and `cmp` at end, then clean `/tmp` files).
   - Keep integration branch and worktree for inspection (report branch name, worktree path, HEAD SHA, commit list); remove any temporary task worktrees after cherry-picking. Do NOT push/open PR without next user instruction.

