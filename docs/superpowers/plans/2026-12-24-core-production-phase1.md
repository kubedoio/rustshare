# Core Production Phase 1 Hardening Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the verified repository-level P0/P1 correctness and security defects that block a bounded core-only (Files, Notes, sharing, org/group admin) production candidate from passing release engineering gates.

**Architecture:** Three disjoint file-ownership tracks implemented by subagents in isolated git worktrees: Backend (`backend/**` only), Frontend (`frontend/**` only), and Release/Ops (`scripts/**`, `.github/**`, `ops/**`, `docs/runbooks/backup-restore.md`, `docs/release-process.md` only). Each task follows strict red-green TDD and lands as its own DCO-signed commit. The controller cherry-picks the Frontend and Release/Ops commits onto the Backend branch, updates `CHANGELOG.md`, runs the full repository baseline checks, and executes repeated spec-compliance and code-quality/security review loops until a full review round reports zero actionable findings.

**Tech Stack:** Rust 1.97.1 (Axum, tokio, `futures-util`, `zip` 9 with deflate, `tempfile`, `sqlx` offline), SvelteKit 5 / TypeScript / Vitest / npm overrides, Bash + Python 3 `unittest`, GitHub Actions YAML.

---

## Scope boundaries and non-negotiable safety rules

- **Never** touch `/srv/data01/projects/rustshare` working tree files, `.env`, `.elembra/`, `backend/.env`, live Docker containers (`rustshare-*`), running PostgreSQL (`127.0.0.1:5439`) or RustFS (`127.0.0.1:9009`), or GitHub remote settings/issues/PRs.
- Do not push branches and do not open pull requests. Work stays local on branches/worktrees.
- Use `CARGO_BUILD_JOBS=4` and `SQLX_OFFLINE=true` for local Rust commands. Never run DB-backed `#[ignore]` tests against host databases.
- Do not add new Rust crate dependencies or change `Cargo.lock`. Use `futures-util` (already in `backend/server/Cargo.toml:80`) and existing crates.
- Do not touch `CHANGELOG.md` in task branches; the controller updates it once after integration.
- Every commit must use DCO sign-off: `git commit -s`.
- Do not weaken vulnerability policy: keep Trivy `--ignore-unfixed=false` and `--exit-code 1` unchanged.
- Follow `AGENTS.md` safety boundaries: tests are mandatory on security/logging/secret-lifecycle/file-upload paths, and this plan includes a short security note below.

### Verified upstream facts and intentionally deferred items

- Current pinned `gcr.io/distroless/base-nossl-debian13:nonroot` digest `sha256:a6d287ece9070d33e24682f426e24c95f3ee30ca5a5ffc0826d6be87aba0441b` is still the upstream `:nonroot` tag digest, and Trivy reports `CVE-2026-146838` (`libc6 2.41-12+deb13u6`) with `FixedVersion=None`. Therefore Phase 1 does **not** fake a glibc fix; it makes the policy SARIF report publish to code scanning on failure, and documents the remaining external security-owner blocker.
- Deferred to explicit operator/maintainer action outside this automated phase: changing GitHub security settings/branch protection/tag rulesets, mutating the live host or rotating live tokens, choosing an unfixed-CVE exception policy or new runtime base, enabling automatic destructive GC defaults, switching default DB roles, alpha.8 #644 disposition/publication, desktop sync conflict policy (out-of-scope for core-only cut), and clean-target-host deployment acceptance.

### Phase 1 security note (for PR/review records)

- **Token confidentiality:** Backend tracing spans and rate-limit warnings will stop logging bearer tokens embedded in public-share, public-note, invite, and frontend share URL paths while keeping non-secret route context and resource IDs.
- **Availability and integrity:** Folder ZIP downloads stop buffering up to 1 GB of file bytes in RAM and stop silently omitting files on object-store read/hash failure; multipart metadata fields get bounded byte reads before allocation growth. Public-note object-store failures return HTTP 500 instead of empty successful content.
- **Immutable release integrity:** Exact version and source-SHA image tags remain strictly write-once; only recognized rolling aliases (`X`, `X.Y`, `latest`) may move, and only when the release workflow explicitly opts in after acceptance gates pass, with post-move digest read-back verification.
- **Backup confidentiality/completeness:** Offsite backup keeps `with-chat` as fail-closed default so a missing `chat.env` on a Chat deployment never silently produces a core-only backup. Core-only mode is explicit opt-in via `ELEMBRA_BACKUP_WITH_CHAT=false` and includes `.env` secrets plus core DB/storage/config.

---

## Task 1: Redact secret path tokens in backend logs

**Owner:** Backend track (in `/srv/data01/projects/rustshare/.worktrees/prod-phase1-integration`, sequential with Tasks 2–4).
**Files:**
- Create: `backend/server/src/middleware/log_redaction.rs`
- Modify: `backend/server/src/middleware/mod.rs` (register `pub(crate) mod log_redaction;` — check existing module declarations first)
- Modify: `backend/server/src/middleware/trace.rs:27-32`
- Modify: `backend/server/src/middleware/rate_limit.rs:203-214` and its existing `#[cfg(test)] mod tests` at `:405`

**Behavior contract:** Secret path segments are replaced by literal `REDACTED` (suffix path segments such as `/folder/files/{file_id}` or `/session` stay intact). Prefixes to redact (token is segment immediately after the prefix):
- `/api/v1/public/share/` (verified in `backend/server/src/routes.rs:1673-1697`)
- `/api/v1/public/notes/` (verified at `routes.rs:262` — unguessable public link `share_id`)
- `/api/v1/invites/` (invite bearer token at `routes.rs:1629-1631`)
- `/share/` (frontend public share route `/share/[token]`, defense-in-depth)

Also check `rg -n 'uri\(\)\.path\(\)' backend/server/src` for other logging macros that print raw paths; apply `sanitize_log_path` at any other non-test call site that logs raw request paths for requests (leave `classify_request` and rate-limit matching logic using the raw path unchanged).

- [ ] **Step 1: Write failing tests** in `backend/server/src/middleware/log_redaction.rs` (create file with tests + unimplemented function signature returning `path.into()` first only to run red test, or write tests first and observe missing-module failure; prefer stub `path.into()` so tests fail on assertion):

```rust
use std::borrow::Cow;

pub(crate) fn sanitize_log_path(path: &str) -> Cow<'_, str> {
    path.into()
}

#[cfg(test)]
mod tests {
    use super::sanitize_log_path;

    const TOKEN: &str = "SecRet_tok-en.123%2Fxyz";

    #[test]
    fn redacts_public_share_token_but_preserves_route_suffix() {
        let got = sanitize_log_path(&format!("/api/v1/public/share/{TOKEN}/folder/files/file-1"));
        assert_eq!(got, "/api/v1/public/share/REDACTED/folder/files/file-1");
        assert!(!got.contains(TOKEN));
    }

    #[test]
    fn redacts_public_note_and_invite_tokens_and_frontend_share_route() {
        assert_eq!(sanitize_log_path(&format!("/api/v1/public/notes/{TOKEN}")), "/api/v1/public/notes/REDACTED");
        assert_eq!(sanitize_log_path(&format!("/api/v1/invites/{TOKEN}/accept")), "/api/v1/invites/REDACTED/accept");
        assert_eq!(sanitize_log_path(&format!("/share/{TOKEN}")), "/share/REDACTED");
    }

    #[test]
    fn leaves_ordinary_or_tokenless_paths_borrowed_and_unchanged() {
        for path in ["/api/v1/files/file-1", "/api/v1/public/share", "/api/v1/public/share/", "/", "/"] {
            let got = sanitize_log_path(path);
            assert_eq!(got, path);
            assert!(matches!(got, std::borrow::Cow::Borrowed(_)), "clean paths must not allocate: {path}");
        }
    }
}
```

- [ ] **Step 2: Run RED test**

Run: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib middleware::log_redaction`
Expected: FAIL on the 2 redaction assertions (stub returns input unchanged); borrowed/unchanged test passes. Capture this output.

- [ ] **Step 3: Implement minimal zero-allocation-on-clean-path helper and wire callers**

Implementation in `log_redaction.rs` (replace stub body only):

```rust
const SENSITIVE_PATH_PREFIXES: &[&str] = &[
    "/api/v1/public/share/",
    "/api/v1/public/notes/",
    "/api/v1/invites/",
    "/share/",
];

pub(crate) fn sanitize_log_path(path: &str) -> Cow<'_, str> {
    for prefix in SENSITIVE_PATH_PREFIXES {
        let Some(rest) = path.strip_prefix(prefix) else {
            continue;
        };
        let token_len = rest.find('/').unwrap_or(rest.len());
        if token_len == 0 {
            return Cow::Borrowed(path);
        }
        let mut out = String::with_capacity(prefix.len() + 8 + rest.len() - token_len);
        out.push_str(prefix);
        out.push_str("REDACTED");
        out.push_str(&rest[token_len..]);
        return Cow::Owned(out);
    }
    Cow::Borrowed(path)
}
```

In `trace.rs`: bind `let safe_path = crate::middleware::log_redaction::sanitize_log_path(request.uri().path());` before `info_span!` and use `path = %safe_path`. In `rate_limit.rs`: inside `Err(not_until)` branch bind `let safe_path = crate::middleware::log_redaction::sanitize_log_path(path);` and pass `safe_path` in place of `path` in the existing `tracing::warn!` format args (do not change format string or `classify_request`). Add a `rate_limit.rs` unit test asserting the sanitizer removes a token on a path like `/api/v1/public/share/<token>/file` (and any additional raw-path log call sites found by `rg`).

- [ ] **Step 4: Run GREEN + package checks**

Run:
```bash
SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib middleware::
SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo clippy -p rustshare-server --lib -- -D warnings
cargo fmt --all --check
```
Expected: all pass.

- [ ] **Step 5: Commit**
`git add backend/server/src/middleware/ && git commit -s -m "fix(security): redact bearer tokens from logged request paths"`

---

## Task 2: Return an error instead of empty content on public-note storage failure

**Owner:** Backend track (same worktree, sequential after Task 1).
**Files:**
- Modify: `backend/server/src/services/note_service.rs:3352-3356` (`get_public_note` object fetch) and its existing `mod tests` at `:3652`

Context: `NoteError::Storage(String)` already maps to `AppError::Internal("Internal server error")` at `backend/server/src/handlers/mod.rs:531-534` (HTTP 500 without internal detail leakage). Current code `Err(_) => String::new()` silently turns S3 outages/hash failures into an empty successful note.

- [ ] **Step 1: Add pure mapper and failing tests** in `note_service.rs` (place near `NoteError`):

```rust
fn decode_public_note_content(
    file_id: uuid::Uuid,
    result: anyhow::Result<bytes::Bytes>,
) -> Result<String, NoteError> {
    match result {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).to_string()),
        Err(e) => {
            tracing::error!(error = %e, file_id = %file_id, "Failed to read public note content from object store");
            Err(NoteError::Storage("object store read failed".to_string()))
        }
    }
}
```

First add tests calling this signature with a temporary `Ok`/stub body or write tests referencing the function so RED fails to compile because the function is not defined yet (both valid red evidence; record exact failure):

```rust
#[test]
fn public_note_content_returns_bytes_as_utf8() {
    let got = decode_public_note_content(
        uuid::Uuid::new_v4(),
        Ok(bytes::Bytes::from_static(b"# Title")),
    )
    .unwrap();
    assert_eq!(got, "# Title");
}

#[test]
fn public_note_storage_failure_maps_to_internal_error_not_empty_note() {
    let err = decode_public_note_content(
        uuid::Uuid::new_v4(),
        Err(anyhow::anyhow!("simulated object store outage")),
    )
    .unwrap_err();
    assert!(matches!(err, NoteError::Storage(_)));
    let app_err = crate::handlers::AppError::from(err);
    assert!(matches!(app_err, crate::handlers::AppError::Internal(_)));
}
```

Check `AppError` visibility and `use` path at top of `handlers/mod.rs` (`pub enum AppError` vs `pub(crate)` — adjust path or assert via `axum::response::IntoResponse` status `StatusCode::INTERNAL_SERVER_ERROR` if variant is not directly matchable).

- [ ] **Step 2: Run RED**
Run: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib public_note_`
Expected: compile failure `cannot find function decode_public_note_content in this scope` (or assertion failure if stubbed).

- [ ] **Step 3: Implement and wire into `get_public_note`**
Replace `let content = match ... { Ok(bytes) => ..., Err(_) => String::new() };` with:
```rust
let content = decode_public_note_content(file_id, self.object_store.get(&storage_key).await)?;
```
Implement `decode_public_note_content` body as shown above. Note `self.object_store.get` error type is `anyhow::Error` (`backend/crates/storage/src/object_store.rs` uses `anyhow::Result`); if its `get` returns another error type, adjust helper parameter generic `impl std::fmt::Display` + `into()` so no new deps.

- [ ] **Step 4: Run GREEN**
Run: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib note_service`
Expected: PASS (new tests + existing note_service unit tests).

- [ ] **Step 5: Commit**
`git add backend/server/src/services/note_service.rs && git commit -s -m "fix(notes): fail public note reads on object store errors"`

---

## Task 3: Stream folder ZIPs to disk with bounded memory and fail closed on errors

**Owner:** Backend track (same worktree, sequential after Task 2).
**Files:**
- Modify: `backend/server/src/handlers/folders.rs:788-965` (replace pre-fetch `Vec<(String, Bytes)>` + warn-and-continue loop)

Verified facts:
- `state.object_store.get_stream(&storage_key).await` (`backend/crates/storage/src/object_store.rs:200`) returns `(Option<String>, Option<i64>, impl Stream<Item = std::io::Result<Bytes>>)` and wraps bytes in `verify_blob_stream`, which checks content-hash integrity at EOF.
- Handler already writes ZIP into a `tempfile::NamedTempFile` inside `spawn_blocking` and opens that file for response streaming only after `spawn_blocking` succeeds (`folders.rs:963-971`). Dropping `temp` on `Err` removes the partial archive.
- `futures-util = "0.3"` is already a direct dependency of `rustshare-server`.

Design:
- Replace prefetch loop's `file_contents: Vec<(String, Bytes)>` with `entries: Vec<(String, String)>` of `(zip_path, storage_key)` (paths still sanitized via existing `sanitize_zip_path` with unchanged skip semantics).
- Extract a private async helper at file scope:

```rust
async fn write_zip_entry_from_stream<W, S>(
    zip: &mut zip::ZipWriter<W>,
    zip_path: &str,
    options: zip::write::SimpleFileOptions,
    stream: S,
) -> Result<(), AppError>
where
    W: std::io::Write + std::io::Seek,
    S: futures_util::Stream<Item = std::io::Result<bytes::Bytes>>,
{
    use futures_util::StreamExt;
    zip.start_file(zip_path, options)
        .map_err(|e| AppError::internal(format!("Failed to start zip entry {zip_path}: {e}")))?;
    tokio::pin!(stream);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk
            .map_err(|e| AppError::internal(format!("Failed to stream zip entry {zip_path}: {e}")))?;
        std::io::Write::write_all(zip, &chunk)
            .map_err(|e| AppError::internal(format!("Failed to write zip entry {zip_path}: {e}")))?;
    }
    Ok(())
}
```

- Inside `spawn_blocking`, capture `let runtime_handle = tokio::runtime::Handle::current();` before `spawn_blocking` and the `object_store` handle per how `AppState.object_store` is stored (`Arc<ObjectStore>` or cloneable `ObjectStore` — check field type in `AppState`; use the same cloning pattern as other handlers). Use `runtime_handle.block_on(async move { ... })` on the `spawn_blocking` thread so every file stream is fetched lazily and written directly to the ZIP writer with constant memory.
- **Fail closed:** object-store `get_stream` init errors, mid-stream errors (including blob hash mismatch at EOF), `start_file`, `write_all`, `add_directory`, and `finish` failures must all return `Err(AppError::internal(...))` — remove the warn-and-continue `if let Err(e)` branches for ZIP entries/directories.
- Keep response streaming and temp-file unlink behavior below the existing code unchanged.

- [ ] **Step 1: Write failing unit tests** in a new `#[cfg(test)] mod zip_download_tests` at bottom of `folders.rs`:

```rust
use super::*;
use std::io::{Read, Write};

#[tokio::test]
async fn zip_entry_stream_writes_all_chunks() {
    let mut cursor = std::io::Cursor::new(Vec::<u8>::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let stream = futures_util::stream::iter([
            Ok(bytes::Bytes::from_static(b"hello ")),
            Ok(bytes::Bytes::from_static(b"world")),
        ]);
        write_zip_entry_from_stream(
            &mut zip,
            "root/a.txt",
            zip::write::SimpleFileOptions::default(),
            stream,
        )
        .await
        .unwrap();
        zip.finish().unwrap();
    }
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(cursor.into_inner())).unwrap();
    let mut content = String::new();
    archive.by_name("root/a.txt").unwrap().read_to_string(&mut content).unwrap();
    assert_eq!(content, "hello world");
}

#[tokio::test]
async fn zip_entry_stream_aborts_archive_on_mid_stream_failure() {
    let mut cursor = std::io::Cursor::new(Vec::<u8>::new());
    let result = {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let stream = futures_util::stream::iter([
            Ok(bytes::Bytes::from_static(b"partial")),
            Err(std::io::Error::other("simulated object store failure")),
        ]);
        let result = write_zip_entry_from_stream(
            &mut zip,
            "root/a.txt",
            zip::write::SimpleFileOptions::default(),
            stream,
        )
        .await;
        drop(zip);
        result
    };
    assert!(result.is_err(), "mid-stream object store failure must fail the archive");
}
```
Also add a pure unit test for path-entry collection or extracted `build_zip_archive` helper if useful to prove an entry error prevents a finished `Ok` temp file — keep helper boundaries simple (YAGNI), the stream test + call-site wiring is sufficient when reviewed.

- [ ] **Step 2: Run RED**
Run: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib zip_download_tests`
Expected: FAIL to compile (`cannot find function write_zip_entry_from_stream`) or fail once stubbed to ignore stream errors. Record exact output.

- [ ] **Step 3: Implement streaming helper and rewire `download_folder`** as designed above. Ensure no `Vec<(String, Bytes)>` remains and no `Err(_) =>` object-store fetch skip remains.

- [ ] **Step 4: Run GREEN**
Run: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib zip_download_tests`
And compile/lint: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo clippy -p rustshare-server --lib -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**
`git add backend/server/src/handlers/folders.rs && git commit -s -m "fix(files): stream folder zip downloads and fail closed on storage errors"`

---

## Task 4: Bound multipart metadata text fields before buffering

**Owner:** Backend track (same worktree, sequential after Task 3).
**Files:**
- Modify: `backend/server/src/handlers/mod.rs` (near `stream_multipart_field_to_temp_file` at `:216-255`) plus new `#[cfg(test)]` unit tests in that file
- Modify: `backend/server/src/handlers/files.rs:85-101` (`name`, `parent_folder_id`)
- Modify: `backend/server/src/handlers/public_shares.rs:402-431` (`name`, `parent_folder_id`, `uploader_name`)

Verified call sites: `rg '\.text\(\)\.await' backend/server/src/handlers` finds only these five upload metadata calls (`files.rs:86,92` and `public_shares.rs:403,408,420`).

Limits and exact preserved semantics:
- `name`: 255 bytes (matches existing byte-length check `file_name.len() > 255` in Rust; do not change later name validation).
- `parent_folder_id`: 64 bytes (UUID is 36 bytes; existing `Uuid::parse_str` + 400 error preserved). In `public_shares.rs` empty string still means `None` (`if !text.is_empty()`).
- `uploader_name`: 120 raw bytes; existing `trim()` and `trimmed` non-empty / `<=120` behavior preserved.

Helper design in `handlers/mod.rs` — split pure sync functions out for direct TDD without HTTP multipart plumbing:

```rust
fn append_bounded_multipart_text(
    buf: &mut Vec<u8>,
    chunk: &[u8],
    max_bytes: usize,
    field_label: &str,
) -> Result<(), AppError> {
    if buf.len().saturating_add(chunk.len()) > max_bytes {
        return Err(AppError::payload_too_large(format!(
            "{field_label} exceeds maximum allowed {max_bytes} bytes"
        )));
    }
    buf.extend_from_slice(chunk);
    Ok(())
}

fn finish_bounded_multipart_text(
    buf: Vec<u8>,
    field_label: &str,
) -> Result<String, AppError> {
    String::from_utf8(buf)
        .map_err(|_| AppError::bad_request(format!("{field_label} must be valid UTF-8")))
}

pub(super) async fn read_bounded_multipart_text(
    field: &mut axum::extract::multipart::Field<'_>,
    max_bytes: usize,
    field_label: &str,
) -> Result<String, AppError> {
    let mut buf = Vec::with_capacity(max_bytes.min(1024));
    while let Some(chunk) = field.chunk().await.map_err(|e| {
        tracing::warn!(error = %e, field = %field_label, "Failed to read multipart text field");
        AppError::bad_request(format!("Failed to read {field_label} field"))
    })? {
        append_bounded_multipart_text(&mut buf, &chunk, max_bytes, field_label)?;
    }
    finish_bounded_multipart_text(buf, field_label)
}
```
Verify `AppError::payload_too_large` returns HTTP 413 (`handlers/mod.rs:328`); tests assert `buf` length stays unchanged on rejected chunk (proves allocation never grows past `max_bytes` before checking). Check the `AppError` HTTP status conversion for 413 vs 400 via `IntoResponse` test and assert it is a 4xx client error (413 expected).

- [ ] **Step 1: Write failing tests** in `handlers/mod.rs` test module:

```rust
#[test]
fn bounded_text_accepts_exact_limit_across_split_utf8_chunks() {
    let mut buf = Vec::new();
    append_bounded_multipart_text(&mut buf, &[0xc3], 3, "name").unwrap();
    append_bounded_multipart_text(&mut buf, &[0xa9], 3, "name").unwrap();
    assert_eq!(finish_bounded_multipart_text(buf, "name").unwrap(), "é");
}

#[test]
fn bounded_text_rejects_oversize_chunk_without_growing_buffer() {
    let mut buf = vec![b'a'; 4];
    let result = append_bounded_multipart_text(&mut buf, b"bcdef", 8, "name");
    assert!(result.is_err());
    assert_eq!(buf.len(), 4, "rejected chunk must never be appended first");
}

#[test]
fn bounded_text_rejects_invalid_utf8_as_client_error() {
    let err = finish_bounded_multipart_text(vec![0xff, 0xfe], "name").unwrap_err();
    let response = axum::response::IntoResponse::into_response(err);
    assert!(response.status().is_client_error());
}
```

- [ ] **Step 2: Run RED**
Run: `SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib bounded_text`
Expected: FAIL (compile error missing helper functions, or stub failure). Record output.

- [ ] **Step 3: Implement helpers and replace all five `.text()` call sites** with `read_bounded_multipart_text(&mut field, <limit>, "<field_name>").await?`. Keep surrounding error handling/validation logic unchanged.

- [ ] **Step 4: Run GREEN + focused checks**

Run:
```bash
SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo test -p rustshare-server --lib
cargo fmt --all --check
SQLX_OFFLINE=true CARGO_BUILD_JOBS=4 cargo clippy -p rustshare-server --all-targets --all-features -- -D warnings
python3 scripts/check_handler_sql.py
```
Expected: all pass (unit lib suite green; clippy `-D warnings` clean).

- [ ] **Step 5: Commit**
`git add backend/server/src/handlers/ && git commit -s -m "fix(security): bound multipart metadata text fields"`

---

## Task 5: Fix web Replace File `If-Match` header forwarding

**Owner:** Frontend track (in `/srv/data01/projects/rustshare/.worktrees/prod-phase1-frontend` on branch `feat/core-phase1-frontend`).
**Files:**
- Modify: `frontend/src/lib/api/client.ts:176-181`
- Modify: `frontend/src/lib/api/files.ts:225-237`
- Test: `frontend/src/lib/api/files.test.ts` and `frontend/src/lib/api/client.test.ts`

Facts verified:
- `updateFile` builds `headers = { 'If-Match': currentVersion.toString() }` but calls `apiClient.put('/files/' + fileId, formData)` without it.
- `apiClient.put` currently has signature `put<T>(endpoint: string, body?: object | FormData | null)` and forwards only `{ method, body }` to `this.request`.
- `apiClient.executeFetch` (`client.ts:60-85`) already merges `options.headers` with CSRF/Authorization headers and skips manual `Content-Type` for `FormData`, so forwarding `headers` through `request` is safe.

- [ ] **Step 1: Add failing tests** (TDD red):

In `frontend/src/lib/api/files.test.ts`: add `put: vi.fn()` to the mocked `apiClient` object, import `updateFile`, add:
```ts
it('sends If-Match when replacing a file', async () => {
	vi.mocked(apiClient.put).mockResolvedValue({ id: 'file-123' } as never);
	const file = new File(['new bytes'], 'report.pdf', { type: 'application/pdf' });
	await updateFile('file-123', file, 7);
	expect(apiClient.put).toHaveBeenCalledWith(
		'/files/file-123',
		expect.any(FormData),
		{ 'If-Match': '7' }
	);
});
```

In `frontend/src/lib/api/client.test.ts` (the file imports `{ ApiClient } from './client'` and stubs `globalThis.fetch` with `vi.fn().mockResolvedValue(jsonResponse({ ok: true }))` in `beforeEach`, `:1-22` — add this test inside the existing `describe` block):
```ts
	it('forwards custom headers on PUT alongside existing auth/CSRF headers', async () => {
		const client = new ApiClient('/api/v1');

		await client.put('/files/file-123', new FormData(), { 'If-Match': '7' });

		expect(fetch).toHaveBeenCalledWith(
			'/api/v1/files/file-123',
			expect.objectContaining({
				method: 'PUT',
				headers: expect.objectContaining({ 'If-Match': '7' })
			})
		);
		const init = vi.mocked(fetch).mock.calls[0][1] as RequestInit;
		const sentHeaders = init.headers as Record<string, string>;
		expect(sentHeaders['Content-Type']).toBeUndefined();
	});
```

- [ ] **Step 2: Run RED**
Run: `cd frontend && npx vitest run src/lib/api/files.test.ts src/lib/api/client.test.ts`
Expected: both new tests FAIL (`apiClient.put` received 2 arguments instead of 3 in `files.test.ts`; `If-Match` undefined in `fetch` headers in `client.test.ts`).

- [ ] **Step 3: Minimal implementation**
In `client.ts`:
```ts
	async put<T>(
		endpoint: string,
		body?: object | FormData | null,
		headers?: Record<string, string>
	): Promise<T> {
		return this.request<T>(endpoint, {
			method: 'PUT',
			body: body instanceof FormData ? body : JSON.stringify(body),
			headers
		});
	}
```
In `files.ts` change the return line to `return apiClient.put<File>(`/files/${fileId}`, formData, headers);` (keep the already-built `headers` constant).

- [ ] **Step 4: Run GREEN**
Run: `cd frontend && npx vitest run src/lib/api src/lib/components/modals`
Expected: all pass. Also run `npm run check` and report exit 0.

- [ ] **Step 5: Commit**
`git add frontend/src/lib/api/client.ts frontend/src/lib/api/files.ts frontend/src/lib/api/files.test.ts frontend/src/lib/api/client.test.ts && git commit -s -m "fix(frontend): pass If-Match header when replacing files"`

---

## Task 6: Update `es-toolkit` override to clear the HIGH production advisory

**Owner:** Frontend track (same frontend worktree, sequential after Task 5).
**Files:**
- Modify: `frontend/package.json` (`overrides` block at `:80-100`)
- Modify: `frontend/package-lock.json` (regenerated via npm, never hand-edited)

Current verified finding: `npm audit --omit=dev --json` reports HIGH `GHSA-mc5p-3gj7-h877` for `es-toolkit@1.46.1` (`>=1.26.0 <1.53.1`, fix available). Note `package.json` `dependencies` also contains `"es-toolkit": "^1.5..."`? Check `package.json` — the audit showed it is transitive via Excalidraw/mermaid. An `overrides` entry applies to transitive resolution without forcing root to EOVERRIDE (all overrides in package.json match package.json deps or transitive entries).

- [ ] **Step 1: Record RED advisory failure**
Run: `cd frontend && npm audit --omit=dev --audit-level=high`
Expected: non-zero exit with `es-toolkit` HIGH `GHSA-mc5p-3gj7-h877`. Save concise summary.

- [ ] **Step 2: Apply minimal override and regenerate lockfile**
Add `"es-toolkit": "^1.53.1",` inside top-level `"overrides"` (alphabetical/near-dependency position matching file style; note existing list is mostly sorted). Run:
```bash
cd frontend
npm install --package-lock-only --no-audit --no-fund
npm ci --no-audit --no-fund
```
Expected: no `EOVERRIDE` error, lockfile updates `node_modules/es-toolkit` to `>=1.53.1 <2`.

- [ ] **Step 3: Verify GREEN audit, dependency tree, and build/test impact**
Run:
```bash
cd frontend
npm audit --omit=dev --audit-level=high
npm ls es-toolkit
npm run check
npm run build
npx vitest run
```
Expected:
- `npm audit` exits 0 for `>=high` (report any remaining low/moderate count honestly).
- `npm ls es-toolkit` shows every resolved `es-toolkit` version `>=1.53.1` (no nested 1.46.1 copies). If a nested version persists, scope override to `@excalidraw/excalidraw` / `mermaid` as necessary rather than leaving a vulnerable copy; verify `npm ls` again.
- typecheck, production build, and Vitest suite pass (expected ~1,546+ tests on `f83726cd`; report actual count).

- [ ] **Step 4: Commit**
`git add frontend/package.json frontend/package-lock.json && git commit -s -m "fix(deps): override es-toolkit to patched version"`

---

## Task 7: Add explicit core-only mode to encrypted off-host backup

**Owner:** Release/Ops track (in `/srv/data01/projects/rustshare/.worktrees/prod-phase1-ops` on branch `feat/core-phase1-release-ops`).
**Files:**
- Modify: `scripts/elembra-offsite-backup.sh:63-95` (required files, backup invocation, secret tar list, final message)
- Create: `scripts/test_elembra_offsite_backup_modes.py`
- Modify: `.github/workflows/ci.yml` (add test to `restore-compose-contract` job at `:45-58` — its job name is `Restore Compose Contract`, not a required branch check but runs on PR/main)
- Modify: `docs/runbooks/backup-restore.md:85-155` (document `ELEMBRA_BACKUP_WITH_CHAT=false` in `/etc/elembra/offsite-backup.env` and fail-closed default)

Design (security-critical — default must stay fail-closed for Chat deployments):
- Add near top after `umask 077`:
```bash
include_chat="${ELEMBRA_BACKUP_WITH_CHAT:-true}"
if [[ "${include_chat}" != true && "${include_chat}" != false ]]; then
	printf 'ELEMBRA_BACKUP_WITH_CHAT must be true or false.\n' >&2
	exit 2
fi
```
- Required files:
  - Always `.env`.
  - When `include_chat == true`: also `config/buzz-compatibility.env` and `.elembra/chat.env` (exact existing list).
  - When `include_chat == false`: do **not** require `config/buzz-compatibility.env` or `.elembra/chat.env`.
- Bundle call:
  - `true`: `"${PROJECT_ROOT}/scripts/backup-stack.sh" --with-chat "${bundle_root}"` (unchanged).
  - `false`: `"${PROJECT_ROOT}/scripts/backup-stack.sh" "${bundle_root}"` (positional root without `--with-chat`, supported at `backup-stack.sh:88-102`). `verify-backup-bundle.sh "${bundle_dir}"` works for core bundles because Buzz archives are optional in it (`verify-backup-bundle.sh:46-54`).
- `secret_files` array:
  - Initialize `( .env )` -> bash `secret_files=(.env)`.
  - Append `config/buzz-compatibility.env` and `.elembra/chat.env` when `include_chat == true`.
  - Keep existing optional `.elembra/rustfs-kms.override.yml` append unchanged for both modes.
- Final success message: print `Encrypted Elembra core backup uploaded:` when `include_chat == false` and `Encrypted Elembra/Buzz backup uploaded:` when `true` (keep S3 key `elembra/...` unchanged for lifecycle compatibility).

- [ ] **Step 1: Write failing offline Python test `scripts/test_elembra_offsite_backup_modes.py`**
Use `unittest.TestCase` with `tempfile.TemporaryDirectory()`; copy real `scripts/elembra-offsite-backup.sh` into `<tmp>/project/scripts/` so its `PROJECT_ROOT` resolves to `<tmp>/project`. Write a dummy `<tmp>/project/.env`. Put fake executables earlier in `PATH`:
- `backup-stack.sh` stub placed in `<tmp>/project/scripts/backup-stack.sh` (mode 0755): records `"$@"` to `${TEST_LOG_DIR}/backup-args`, creates `${last_arg}/20261224T000000Z/{postgres.sql.gz,rustfs-data.tar.gz,config.tar.gz,manifest.env}` (just `touch`/small files; our stubbed `verify-backup-bundle.sh` checks consistency with expected mode) and exits 0.
- `verify-backup-bundle.sh` stub in `<tmp>/project/scripts/`: records args and verifies bundle dir exists.
- `age` stub in fake PATH: reads stdin to stdout (`#!/usr/bin/env bash\ncat` — redirection `> encrypted` in real script captures stdout, so the produced "encrypted" file is valid for `sha256sum`/`stat`/tar checks).
- `aws` stub: logs args to `${TEST_LOG_DIR}/aws-calls` and exits 0 (for `s3 cp <local> s3://...`, create nothing or touch local copy if needed — script only checks exit status).
- `curl` stub: exits 0 (heartbeat).
Required env passed to subprocess: `ELEMBRA_BACKUP_S3_ENDPOINT=https://s3.example.invalid`, `ELEMBRA_BACKUP_S3_BUCKET=elembra-test-bucket`, `ELEMBRA_BACKUP_AGE_RECIPIENT=age1test`, `ELEMBRA_BACKUP_HEARTBEAT_URL=https://heartbeat.example.invalid/hb`, `AWS_ACCESS_KEY_ID=test`, `AWS_SECRET_ACCESS_KEY=test`, `ELEMBRA_BACKUP_STAGING_DIR=<tmp>/staging`, `PATH=<fake_bin>:/usr/bin:/bin`, `TEST_LOG_DIR=<tmp>/logs`. Never use real AWS/S3 credentials.

Required test methods:
```python
def test_default_requires_chat_env_and_fails_closed(self):
    # With no chat.env and ELEMBRA_BACKUP_WITH_CHAT unset, exit != 0,
    # stderr names .elembra/chat.env, backup-stack stub NOT called, zero aws calls.

def test_default_with_chat_archives_chat_secrets_and_passes_with_chat_flag(self):
    # With chat.env + config/buzz-compatibility.env present and flag unset:
    # exit 0; logged backup args include "--with-chat"; inspect the tar stream
    # captured by the `age` stub (have `age` stub write its stdin to
    # ${TEST_LOG_DIR}/plain.tar too, then copy stdin out with `cat > ...; cat file`)
    # so test can `tarfile.open` it and assert `.env`, `config/buzz-compatibility.env`,
    # and `.elembra/chat.env` are present.

def test_core_only_mode_runs_without_chat_files_and_excludes_chat_secrets(self):
    # Set ELEMBRA_BACKUP_WITH_CHAT='false', no chat.env or buzz-compatibility.env:
    # exit 0; backup args == [bundle_root] (no '--with-chat'); tar member names
    # contain '.env' and the core bundle dir but NOT '.elembra/chat.env' or
    # 'config/buzz-compatibility.env'.

def test_invalid_chat_flag_rejected_before_any_command(self):
    # ELEMBRA_BACKUP_WITH_CHAT='yes' -> exit 2, no backup-stack or aws calls.
```
(For the `age` stub tee trick: `#!/usr/bin/env bash\nset -e\ntee "${TEST_LOG_DIR}/plain.tar"` — `tee` copies stdin to both stdout and `plain.tar`.)

- [ ] **Step 2: Run RED**
Run: `python3 -m unittest discover -s scripts -p 'test_elembra_offsite_backup_modes.py' -v`
Expected: FAIL on `test_core_only_mode_runs_without_chat_files_and_excludes_chat_secrets` (current script exits non-zero missing chat.env) and `test_invalid_chat_flag_rejected_before_any_command` (current script ignores env var). Existing chat default tests pass.

- [ ] **Step 3: Implement script changes** as specified above. Run `bash -n scripts/elembra-offsite-backup.sh` and shellcheck on it if `shellcheck` is installed.

- [ ] **Step 4: Run GREEN and wire CI**
Run: `python3 -m unittest discover -s scripts -p 'test_elembra_offsite_backup_modes.py' -v` -> all 4 pass.
Add to `.github/workflows/ci.yml` `restore-compose-contract` job:
```yaml
      - name: Verify off-host backup chat/core mode safety
        run: python3 -m unittest discover -s scripts -p 'test_elembra_offsite_backup_modes.py'
```
Update `docs/runbooks/backup-restore.md` so the offsite section states: default remains `--with-chat` and fails closed if `.elembra/chat.env` is missing; core-only deployments (`elembra.sh --core-only`) must set `ELEMBRA_BACKUP_WITH_CHAT=false` in `/etc/elembra/offsite-backup.env` before enabling `elembra-offsite-backup.timer`, and core-only backups omit Buzz state and Chat secrets. Do not edit existing Docker-based `scripts/test-elembra-offsite-backup.sh` (default mode preserves its assertions).

- [ ] **Step 5: Commit**
`git add scripts/elembra-offsite-backup.sh scripts/test_elembra_offsite_backup_modes.py .github/workflows/ci.yml docs/runbooks/backup-restore.md && git commit -s -m "fix(ops): support fail-closed core-only offsite backups"`

---

## Task 8: Allow verified rolling-alias updates without weakening tag immutability

**Owner:** Release/Ops track (same ops worktree, sequential after Task 7).
**Files:**
- Modify: `scripts/promote-release-images.sh:57-100` (release non-qualification path)
- Modify: `scripts/test-release-image-promotion.py`
- Modify: `.github/workflows/release.yml:968-976` (`Publish verified image references` step `env:`)
- Modify: `docs/release-process.md:48-62`

Tag grammar from `scripts/release-tag.sh:91-100` (already verified):
- Prerelease `docker_tags`: ONLY exact version `X.Y.Z-<pre>`.
- Stable `docker_tags`: `X.Y.Z` then rolling aliases `X.Y`, `X`, `latest`.
- Script also appends `sha-<first 7 of RELEASE_COMMIT>` (immutable source identity).

Exact classification rule inside `promote-release-images.sh` (pure bash regex, no external tools):
- A parsed tag from `RELEASE_TAGS` is a **rolling alias** if and only if `tag == "latest"` OR `tag =~ ^[0-9]+$` OR `tag =~ ^[0-9]+\.[0-9]+$`.
- Every other tag from `RELEASE_TAGS` is **immutable**, and `sha-${RELEASE_COMMIT:0:7}` is **immutable**.
- Unknown strings like `edge` or `foo` therefore fall into immutable (must be absent), never silently overwritten.

Behavior contract:
- `QUALIFICATION_ONLY=true` branch unchanged (must still require `qualified-<full-sha>` absent).
- Non-qualification path:
  1. Validate `ALLOW_ROLLING_ALIAS_UPDATES` is `true` or `false` (default `false`; anything else exit 1). This env guard runs before registry calls.
  2. Build three ref lists (or separate arrays): `immutable_verify_refs` (exact version tags + `sha-<short>`), `rolling_refs` (backend + observer refs per rolling tag).
  3. Always run `ensure_tag_absent` on **all immutable refs** first. If any exists or inspect fails closed, exit non-zero with **zero** `imagetools create` calls.
  4. For rolling refs: only run `ensure_tag_absent` when `ALLOW_ROLLING_ALIAS_UPDATES != true` (preserving strict pre-existing behavior by default and for callers that do not opt in). Even when rolling update is allowed, create immutable tags FIRST, then rolling aliases, and run `resolve-qualified-image-digests.sh --verify` covering **all** final refs (immutable + rolling) after all creates so an observer collision or verify failure never mutates rolling aliases before immutable refs succeed.
     - Concretely:
       - `docker buildx imagetools create "${immutable_backend_tags[@]}" "${IMAGE_NAME}@${IMAGE_DIGEST}"` (and same for observer) — note bash array expansion when arrays are non-empty (immutable is always non-empty because `sha-<short>` and exact version are always present).
       - Run `"${ROOT}/scripts/resolve-qualified-image-digests.sh" --verify "${immutable_verify_refs[@]}"` immediately after immutable creates (fail -> rolling aliases untouched).
       - Then if `ALLOW_ROLLING_ALIAS_UPDATES == true` and rolling arrays non-empty: `imagetools create "${rolling_backend_tags[@]}" ...` and observer, followed by `resolve-qualified-image-digests.sh --verify "${rolling_verify_refs[@]}"`. (For `ALLOW_ROLLING_ALIAS_UPDATES != true` with empty rolling arrays do nothing.)
  5. Keep failure semantics honest: if immutable creation partially succeeds, do not claim rollback; docs keep "stop on collision and escalate to maintainers" rather than auto-deleting tags.
- In `release.yml` `Publish verified image references` step `env:` add:
  `ALLOW_ROLLING_ALIAS_UPDATES: ${{ needs.validate-tag.outputs.qualification_only != 'true' }}`
  (Workflow expression outputs lowercase `'true'`/`'false'`, matching the script's strict `true|false` check. The script's own default `false` keeps tests/manual callers opt-in.)

- [ ] **Step 1: Write failing tests in `scripts/test-release-image-promotion.py`**
Note the fake `docker` in `setUp` (`:25-50`) writes `create` tags to `DOCKER_STATE` and already supports pre-existing `state['tags']` (`inspect` returns `Digest:` with exit 0 if `ref in state['tags']`, while `COLLISION` env overrides `collision` digest check). Inspect how `resolve-qualified-image-digests.sh` calls `docker` — run existing tests first to confirm it passes offline (`python3 scripts/test-release-image-promotion.py`). Add tests using `RELEASE_TAGS` for stable release:
`"type=raw,value=0.8.0\ntype=raw,value=0.8\ntype=raw,value=0\ntype=raw,value=latest"` (the `while IFS= read -r entry` loop handles embedded newlines in env var):

```python
STABLE_TAGS = (
    "type=raw,value=0.8.0\n"
    "type=raw,value=0.8\n"
    "type=raw,value=0\n"
    "type=raw,value=latest"
)

    def run_stable(self, allow_rolling=None, preexisting_tags=()):
        state_path = Path(self.env["DOCKER_STATE"])
        state = json.loads(state_path.read_text())
        for ref in preexisting_tags:
            state["tags"][ref] = "sha256:" + "3" * 64
        state_path.write_text(json.dumps(state))
        extra = {"RELEASE_TAGS": STABLE_TAGS}
        if allow_rolling is not None:
            extra["ALLOW_ROLLING_ALIAS_UPDATES"] = allow_rolling
        self.env.update(extra)
        return subprocess.run(
            [str(ROOT / "scripts/promote-release-images.sh")],
            env=self.env | {"QUALIFICATION_ONLY": "false", "COLLISION": ""},
            capture_output=True,
            text=True,
        )
```
(Place `run_stable` and `STABLE_TAGS` inside `ImagePromotionTest` / module scope with matching indentation. Read `scripts/resolve-qualified-image-digests.sh` to confirm the exact digest output format `inspect` must print — fake `docker` in `setUp` already prints `Digest: <digest>` and passes existing verify calls.)

Required test cases:
1. `test_stable_release_updates_existing_rolling_aliases_after_immutable_verify`:
   - Seed existing rolling tags `0.8`, `0`, `latest` in `DOCKER_STATE['tags']` for both backend and observer with old digest `"3"*64` (or valid hex `"3"` * 64), exact `0.8.0` and `sha-0123456` absent; set `ALLOW_ROLLING_ALIAS_UPDATES=true`.
   - Result exit 0.
   - Final `state['tags']` maps `0.8.0`, `sha-0123456`, `0.8`, `0`, `latest` for BOTH backend and observer to the new expected digests.
   - Ordering assertion from `DOCKER_CALLS`: all `inspect` absence checks for immutable refs precede the first `create`; all immutable `create` calls precede the first rolling `create`; every rolling `create` is followed by a digest read-back `inspect` (or check final state proves verify script passed all 10 refs).
2. `test_immutable_collision_blocks_even_when_rolling_updates_allowed`:
   - Same pre-existing rolling tags, but exact `0.8.0` pre-exists; `ALLOW_ROLLING_ALIAS_UPDATES=true`. Result non-zero; **zero** `imagetools create` calls.
3. `test_rolling_aliases_stay_strict_absent_by_default`:
   - `ALLOW_ROLLING_ALIAS_UPDATES` unset/false with existing `0.8` alias -> non-zero and zero `create` calls.
4. `test_unknown_tags_are_treated_as_immutable`:
   - `RELEASE_TAGS = "type=raw,value=0.8.0\ntype=raw,value=edge"` with pre-existing `edge` tag and `ALLOW_ROLLING_ALIAS_UPDATES=true` -> non-zero and zero `create` calls.
5. Update `test_release_preflights_every_image_before_publishing_and_verifies_all_tags` expectations for the two-stage create/verify sequence (exact version prerelease path still passes and all read-backs happen after creates for their stage).
6. Assert `release.yml` `Publish verified image references` step passes `ALLOW_ROLLING_ALIAS_UPDATES` in env (extend workflow test in `test-release-image-promotion.py`).

- [ ] **Step 2: Run RED**
Run: `python3 scripts/test-release-image-promotion.py`
Expected: new stable rolling tests fail because existing script aborts on pre-existing rolling tags before any create. Record failure count.

- [ ] **Step 3: Implement script, workflow env, and doc update**
Update `docs/release-process.md` paragraph at `:55-60`: replace the "Promotion currently checks that each destination tag is absent... An existing alias can therefore block" paragraph with accurate behavior:
- exact version and `sha-<short>` tags must be absent and are verified before rolling aliases are touched;
- recognized rolling aliases (`X.Y`, `X`, `latest`) are moved only after all release gates and immutable-tag verification pass, via digest-preserving `imagetools create`, then verified by digest read-back;
- on a partial registry failure maintainers must escalate per runbook rather than deleting tags to force progress.

- [ ] **Step 4: Run GREEN + related release contract scripts**
Run:
```bash
python3 scripts/test-release-image-promotion.py
python3 scripts/test_release_manifest_workflow.py
bash scripts/release-tag.sh --selftest
python3 -m unittest discover -s scripts -p 'test_candidate_qualification_workflow.py' -v
bash -n scripts/promote-release-images.sh
```
Expected: all pass.

- [ ] **Step 5: Commit**
`git add scripts/promote-release-images.sh scripts/test-release-image-promotion.py .github/workflows/release.yml docs/release-process.md && git commit -s -m "fix(release): separate immutable tags from verified rolling aliases"`

---

## Task 9: Publish Pilot exact-image Trivy SARIF even when the policy gate fails

**Owner:** Release/Ops track (same ops worktree, sequential after Task 8).
**Files:**
- Modify: `.github/workflows/pilot-release.yml` — `pilot-compose-smoke` job `permissions:` (`:25-32`) and `Enforce exact-image vulnerability policy` step (`:289-330`) plus an upload step immediately after it
- Create: `scripts/test_pilot_policy_sarif.py`
- Modify: `.github/workflows/ci.yml` — `restore-compose-contract` or `release-digest-contract` job to run the new test on every PR/main

Facts verified on `origin/main`:
- `pilot-compose-smoke` currently runs Trivy via `docker run` to produce JSON only and fails at `Enforce exact-image vulnerability policy` before `publish-pilot-image` (which owns the existing `trivy-results.sarif` steps at `:2633-2646`, and those are skipped on push).
- Current `pilot-compose-smoke.permissions` is only `contents: read` and `packages: read`; `upload-sarif` needs `security-events: write`.
- SARIF must be written **outside** `/tmp/rustshare-pilot-evidence/` so `scripts/pilot_image_evidence.py` / `prepare_pilot_scan_diagnostics.py` strict evidence-file allowlists do not reject an unexpected file. Use `${{ runner.temp }}/trivy-policy.sarif` (pass via env `SARIF_OUTPUT="${{ runner.temp }}/trivy-policy.sarif"` in the step so the shell script does not hardcode runner paths in tests).

Design for the SARIF generation inside `Enforce exact-image vulnerability policy` step:
1. Keep the existing Trivy JSON policy run **verbatim** (including `--ignore-unfixed=false` and `--exit-code 1`) producing `trivy-policy.json` and computing `policy_status`.
2. **Before** `if [[ "${policy_status}" -ne 0 ]]` / exit block, convert the already-produced sanitized JSON report into SARIF using the **same pinned Trivy image** (`trivy convert`) mounted over `/tmp/rustshare-pilot-evidence` (read/write or write SARIF to a separate temp mount):
   - First verify locally that the pinned Trivy image supports `convert`:
     `docker run --rm aquasec/trivy@sha256:e2b22eac59c02003d8749f5b8d9bd073b62e30fefaef5b7c8371204e0a4b0c08 convert --help` (read-only help check; if image not cached Docker pulls ~50-80 MB).
   - Convert syntax is `trivy convert --format sarif --output <out> <input.json>` (verify exact flags from `--help`, e.g. `--template` not needed for SARIF). Mount a temp dir containing a copy or symlink of `trivy-policy.json` so container writes only SARIF:
     `-v /tmp/trivy-sarif-work:/work` where host copies `trivy-policy.json` into `/tmp/trivy-sarif-work/report.json` (outside `/tmp/rustshare-pilot-evidence`), then container command:
     `convert --format sarif --output /work/trivy-policy.sarif /work/report.json`.
     Move `${SARIF_OUTPUT}` into place, verify non-empty and `jq -e '.runs | type == "array" and length >= 1'`, `rm -rf` work dir, and `echo "sarif_ready=true" >> "$GITHUB_OUTPUT"`.
   - Generate SARIF whenever `trivy-policy.json` exists (including when `policy_status != 0` and when `policy_status == 0` — uploading on both pass and fail clears stale alerts on pass and reports on fail). Make sure SARIF generation failure on a scan that otherwise *passed* is surfaced appropriately: if SARIF conversion fails and `policy_status == 0`, exit 1 with clear message (fail closed on missing evidence in passing path); if `policy_status != 0`, attempt SARIF best-effort (warn, still exit original `policy_status`, and only set `sarif_ready=true` if SARIF validated). Keep logic simple and auditable.
   - Keep `--scanners vuln` unchanged (no secret-scanner output in SARIF). Also verify the JSON input to `convert` is the **redacted** `/tmp/rustshare-pilot-evidence/trivy-policy.json` (already piped through `redact_pilot_logs.py --require-all`).
3. Add upload step **immediately after** `Enforce exact-image vulnerability policy`:
```yaml
      - name: Upload pilot policy Trivy SARIF
        if: always() && steps.scan-policy.outputs.sarif_ready == 'true'
        uses: github/codeql-action/upload-sarif@v4.39.5
        with:
          sarif_file: ${{ runner.temp }}/trivy-policy.sarif
          category: pilot-policy
```
   Use the exact path value for `sarif_file` matching how `SARIF_OUTPUT` was set (if `SARIF_OUTPUT` is `${{ runner.temp }}/trivy-policy.sarif`, use that literal in `sarif_file`).
4. Add `security-events: write` under `pilot-compose-smoke.permissions` (job `permissions` block), with a comment explaining it publishes exact-image Trivy findings for triage.

- [ ] **Step 1: Write failing Python workflow contract test `scripts/test_pilot_policy_sarif.py`**
Parse the workflow text (split the `pilot-compose-smoke:` job block from the next top-level job) and assert:
1. `security-events: write` appears in `pilot-compose-smoke` permissions block (before `jobs:` first job step list).
2. In `pilot-compose-smoke` block, `Enforce exact-image vulnerability policy` contains:
   - unchanged `--ignore-unfixed=false` and `--exit-code 1` (guard against weakening the gate);
   - SARIF conversion output written to `runner.temp` path and `sarif_ready=true` written to `GITHUB_OUTPUT`;
   - SARIF conversion command occurs **before** `exit "${policy_status}"` (so failing scan still produces SARIF);
   - SARIF output path is NOT inside `/tmp/rustshare-pilot-evidence`.
3. In `pilot-compose-smoke` block, immediately after policy step there is `Upload pilot policy Trivy SARIF` with:
   - `if: always() && steps.scan-policy.outputs.sarif_ready == 'true'`
   - `github/codeql-action/upload-sarif@`
   - `category: pilot-policy`
4. Also run the step's YAML through Python `yaml.safe_load` if PyYAML installed (`python3 -c 'import yaml'` check; skip parser-only assertion if module absent) or assert basic indentation validity.

- [ ] **Step 2: Run RED**
Run: `python3 -m unittest discover -s scripts -p 'test_pilot_policy_sarif.py' -v`
Expected: FAIL (no `security-events: write`, no `sarif_ready` / upload step in `pilot-compose-smoke`).

- [ ] **Step 3: Implement workflow change** per design (verifying `trivy convert --help` flags first and recording output). Add the test to `.github/workflows/ci.yml` `release-digest-contract` job alongside other release/pilot contract tests:
```yaml
      - name: Publish Pilot policy Trivy SARIF on gate failure
        run: python3 -m unittest discover -s scripts -p 'test_pilot_policy_sarif.py'
```

- [ ] **Step 4: Run GREEN and regression suites**
Run:
```bash
python3 -m unittest discover -s scripts -p 'test_pilot_policy_sarif.py' -v
python3 scripts/test_pilot_image_evidence.py
python3 scripts/test_prepare_pilot_scan_diagnostics.py
python3 scripts/test_redact_pilot_logs.py
```
Expected: all pass. Also run PyYAML parse on `.github/workflows/pilot-release.yml` if installed.

- [ ] **Step 5: Commit**
`git add .github/workflows/pilot-release.yml .github/workflows/ci.yml scripts/test_pilot_policy_sarif.py && git commit -s -m "ci(pilot): upload policy Trivy SARIF when scan gate fails"`

---

## Task 10: Integration, full verification, and repeated review loops (controller)

**Owner:** Main controller (no implementation left for task branches to share).

1. Confirm each task branch has clean worktree state, only permitted paths changed, DCO sign-off on every commit (`git log --format='%h %s%n%b'` shows `Signed-off-by:`), and run `git diff --stat` per task branch to verify file-ownership boundaries.
2. Cherry-pick Frontend Tasks 5–6 and Ops Tasks 7–9 commits (in order) onto integration branch `feat/core-production-phase-1` in `.worktrees/prod-phase1-integration`. Resolve only trivial non-overlapping conflicts if any (none expected given disjoint files).
3. Update `CHANGELOG.md` in the **first** `## Unreleased` block (`:9`) with concise user-visible entries for:
   - log redaction for share/note/invite URL tokens;
   - public-note storage errors no longer returning empty notes;
   - folder ZIP streaming + failure on object-store error;
   - bounded multipart metadata fields;
   - Replace File `If-Match` fix;
   - `es-toolkit` override security bump;
   - core-only `ELEMBRA_BACKUP_WITH_CHAT=false` offsite backup option;
   - stable rolling-alias promotion fix;
   - Pilot policy Trivy SARIF publication on failure.
   Commit with `git commit -s -m "docs(changelog): record core production hardening phase 1"`.
4. Run full baselines on the integrated branch (sequentially where Cargo/RAM heavy, capture logs to `/tmp` and show bounded summaries):
   - Rust:
     - `cargo fmt --all --check`
     - `SQLX_OFFLINE=true cargo clippy --workspace --all-targets --all-features -- -D warnings`
     - `SQLX_OFFLINE=true cargo test --workspace --all-features --lib`
     - `python3 scripts/check_handler_sql.py`
     - `python3 scripts/check_core_mailparse_boundary.py --self-test`
     - Note on SQLx prepare: CI runs `cargo sqlx prepare --workspace --check -- --all-targets --all-features` against a live migrated PostgreSQL (`ci.yml:355-382`). This phase changes zero SQL queries (verified by diff check on `.sqlx` and SQLx macros); state explicitly if local live-DB SQLx prepare was not run.
   - Frontend (in integration worktree `frontend/`, run `npm ci` after cherry-pick):
     - `npm run check`
     - `npm run lint`
     - `npm run test`
     - `npm run build`
     - `npm audit --omit=dev --audit-level=high`
   - Scripts/workflows:
     - Run all 26+ Python `scripts/test_*.py` contract suites using each script's documented invocation style (`python3 scripts/<name>.py` vs `python3 -m unittest` for module-import scripts — inspect before running and never report an invocation-style import error as a product bug without checking module invocation).
     - Run new unittest suites, `bash -n` on changed shell scripts, `shellcheck` on changed shell scripts if available, PyYAML parse of changed workflow YAMLs.
5. **Review loop (repeated until zero actionable findings in a complete round):**
   - Invoke `superpowers:receiving-code-review` before applying review feedback; verify reviewer claims technically before changing code.
   - **Stage A — Spec compliance review (before quality review):** Dispatch spec-compliance reviewer subagent(s) against `BASE_SHA` (commit before Task 1, i.e. `f83726cd` or plan commit — record exact base SHA explicitly) and current `HEAD` with the full task requirements above. Spec reviewers check missing requirements, extra scope, wrong types/names, and safety-boundary compliance only. Fix verified gaps via coder subagents (with TDD for code behavior changes), commit with DCO sign-off, re-run targeted tests, and re-review spec until approved.
   - **Stage B — Code quality, security, and over-engineering review:** Dispatch parallel specialized reviewers on the exact `BASE_SHA..HEAD` diff:
     1. Backend security/data-safety reviewer (secret redaction completeness, no log detail leaks, stream/hash error propagation, tempfile cleanup, multipart bounds/UTF-8/Unicode behavior, handler SQL guard, no performance regressions).
     2. Frontend correctness/tests reviewer (If-Match merge with CSRF/FormData headers, no regression in other PUT callers, `es-toolkit` lockfile integrity/no stray versions, test quality).
     3. Ops/release/workflows reviewer (bash strict-mode safety `set -Eeuo pipefail`, empty-array expansion safety under older bash / bash 4+, fail-closed defaults, rolling-alias promotion race/order/immutability, Trivy SARIF `security-events` permissions and no evidence-allowlist breakage, shellcheck/YAML validity, unnecessary complexity).
     Fix all confirmed Critical/Important/actionable Minor findings via coder subagents (TDD for behavior fixes), commit with DCO, re-run full relevant tests. Repeat Stage B review rounds on the updated exact `HEAD` SHA until **all reviewers report zero actionable findings** (note genuine non-actionable observations separately; do not silently ignore real issues or accept unresolved findings).
   - After any code change triggered during review, re-run the relevant full verification baseline fresh on the final `HEAD` before claiming completion (per `superpowers:verification-before-completion`).

6. **Cleanup and reporting:**
   - Remove temporary per-task frontend/ops worktrees once their commits are cherry-picked and verified (`git worktree remove ...`), and remove any large temporary task target dirs inside them first (`cargo clean` or removing the specific worktree's own `target` dir only). Keep the integration branch and integration worktree (or report exact location clearly) so the user can inspect `git diff origin/main...HEAD`; state branch name, path, commit list, and that nothing was pushed.
   - Confirm user's original `/srv/data01/projects/rustshare` checkout `git status` is byte-for-byte unchanged from the pre-work status (compare status output and `HEAD` `2560ed6b`).
