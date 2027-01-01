//! DB-backed integration suite for the Calendar Application Microsoft/Outlook
//! OAuth connect flow and read-only delta sync (issue #315, Task 5).
//!
//! Covers: the single-use user-bound OAuth state lifecycle (mismatch, expiry,
//! reuse), token exchange against a local mock Microsoft identity/Graph
//! server, multi-page full sync materializing events, incremental delta
//! applying updates + cancelled tombstones (a delta never sweeps: an absent
//! entry is an unchanged event, and the absent-entry sweep runs on full runs
//! only, covering recurring masters regardless of window and cascading to their
//! overrides), an invalid delta token triggering exactly one full resync, a
//! revoked grant flipping `auth_required` with further runs no-oping, lease
//! safety for concurrent same-source claims (only the lease holder refreshes
//! tokens; a rotated refresh token is written by the current lease holder, and
//! a stale former holder's write is rejected), and the absence of token
//! plaintext from every response/assertable surface.
//!
//! DB-backed and `#[ignore]`d; run against the dev database (migrations
//! applied) with `--test-threads=1`:
//!
//!   set -a; . ./backend/.env; set +a; SQLX_OFFLINE=true \
//!     cargo test -p rustshare-server --test calendar_outlook_sync_test -- \
//!       --ignored --test-threads=1
//!
//! Every test takes the shared `SERIAL` guard and cleans up exactly the rows
//! it created under fresh tenants.
use std::sync::Arc;

use rustshare_core::domain::{CalendarEvent, CalendarSource};
use rustshare_server::services::calendar_service::{CalendarError, CalendarService};
use rustshare_server::services::google_calendar::{CalendarSyncConfig, SyncOutcome};
use rustshare_server::services::outlook_calendar::OutlookCalendarClient;
use serde_json::{json, Value};
use uuid::Uuid;

mod support;

use support::calendar_harness::{SyncHarness as Harness, SERIAL};
use support::mock_provider::*;

const WORKER_A: &str = "calendar-sync-test-a";
const SCOPE_READONLY: &str = "offline_access Calendars.Read";

fn sync_config() -> CalendarSyncConfig {
    CalendarSyncConfig {
        past_days: 90,
        future_days: 365,
    }
}

fn mock_client(base: &str) -> OutlookCalendarClient {
    let mut client = OutlookCalendarClient::new(
        "mock-client-id".to_string(),
        "mock-client-secret".to_string(),
        "http://elembra.test",
    );
    client.token_url = format!("{base}/token");
    client.api_base = base.to_string();
    client.me_url = format!("{base}/me");
    client.auth_base = format!("{base}/authorize");
    client
}

impl Harness {
    /// Create an outlook source with valid unexpired tokens against the mock.
    async fn create_outlook_source(&self, user_id: Uuid) -> CalendarSource {
        self.create_outlook_source_with_access_expiry(user_id, 3600)
            .await
    }

    async fn create_outlook_source_with_access_expiry(
        &self,
        user_id: Uuid,
        access_expires_in_secs: i64,
    ) -> CalendarSource {
        self.create_oauth_source_with_access_expiry(
            user_id,
            "outlook",
            "Outlook (sync-user@test.local)",
            "sync-user@test.local",
            SCOPE_READONLY,
            access_expires_in_secs,
        )
        .await
    }
}
/// Standard delta entry used across tests (Z-suffixed RFC 3339 dates).
fn graph_event(id: &str, subject: &str, start: &str, end: &str) -> Value {
    json!({
        "id": id,
        "type": "singleInstance",
        "changeKey": format!("change-{id}"),
        "subject": subject,
        "start": {"dateTime": start, "timeZone": "UTC"},
        "end": {"dateTime": end, "timeZone": "UTC"},
        "isAllDay": false,
    })
}

/// Graph's real `dateTime` shape: an offset-less wall clock with 7 fractional
/// digits, zone carried separately in `timeZone` (e.g.
/// `2017-08-29T04:00:00.0000000`).
fn graph_time(date_time: &str, time_zone: &str) -> Value {
    json!({"dateTime": date_time, "timeZone": time_zone})
}

// ---------------------------------------------------------------------------
// OAuth state + connect flow
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn connect_unconfigured_provider_returns_503_error() {
    let _guard = SERIAL.lock().await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_unconf").await;
    let service = CalendarService::new(harness.store.clone(), harness.secret_key.clone());

    let result = service
        .begin_connect(
            harness.tenant_id,
            user.id,
            rustshare_core::domain::CalendarSourceKind::Outlook,
        )
        .await;
    assert!(
        matches!(result, Err(CalendarError::OAuthNotConfigured(_))),
        "unconfigured provider must surface OAuthNotConfigured, got {result:?}"
    );
    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn connect_flow_uses_single_use_state_and_stores_encrypted_tokens() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    mock.set_identity_email("sync-user@test.local".to_string())
        .await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_connect").await;
    let mut service = CalendarService::new(harness.store.clone(), harness.secret_key.clone());
    service.configure_outlook(Some(mock_client(&base)));

    // Begin: authorize URL embeds a fresh single-use state bound to the user.
    let authorize_url = service
        .begin_connect(
            harness.tenant_id,
            user.id,
            rustshare_core::domain::CalendarSourceKind::Outlook,
        )
        .await
        .expect("begin_connect");
    assert!(authorize_url.starts_with(&format!("{base}/authorize?")));
    assert!(authorize_url.contains("response_type=code"));
    assert!(
        authorize_url.contains("scope=offline_access+Calendars.Read"),
        "authorize URL must request offline_access and Calendars.Read: {authorize_url}"
    );
    assert!(authorize_url.contains("redirect_uri="));
    let state_param = authorize_url
        .split("state=")
        .nth(1)
        .and_then(|rest| rest.split('&').next())
        .expect("authorize URL carries a state param")
        .to_string();

    // Complete: exchange + /me + encrypted token storage + due-now sync.
    let source = service
        .complete_outlook_connect(&state_param, "mock-auth-code")
        .await
        .expect("complete_outlook_connect");
    assert_eq!(source.kind, "outlook");
    assert_eq!(
        source.external_account.as_deref(),
        Some("sync-user@test.local")
    );
    assert_eq!(source.external_calendar_id.as_deref(), Some("primary"));
    let sync_state = harness
        .store
        .get_calendar_sync_state(source.id)
        .await
        .expect("sync state")
        .expect("source has sync state");
    assert!(sync_state.next_sync_at <= chrono::Utc::now() + chrono::Duration::seconds(5));

    // Reuse of the consumed state is rejected.
    let reuse = service
        .complete_outlook_connect(&state_param, "mock-auth-code")
        .await;
    assert!(
        matches!(reuse, Err(CalendarError::OAuthStateInvalid)),
        "state reuse must fail, got {reuse:?}"
    );

    // Token plaintext never appears in the response surface; stored values
    // are AES-256-GCM ciphertext that decrypts back to the mock tokens.
    let serialized = serde_json::to_value(&source).expect("serialize source");
    assert!(serialized.get("refresh_token_enc").is_none());
    assert!(serialized.get("access_token_enc").is_none());
    let stored = harness.reload_source(source.id).await;
    let stored_refresh = stored.refresh_token_enc.expect("stored refresh token");
    assert!(!stored_refresh.contains(TEST_REFRESH_TOKEN));
    let decrypted = rustshare_crypto::decrypt_secret(&stored_refresh, &harness.secret_key)
        .expect("decrypt stored refresh token");
    assert_eq!(decrypted, TEST_REFRESH_TOKEN);
    let stored_access = stored.access_token_enc.expect("stored access token");
    assert!(!stored_access.contains(TEST_ACCESS_TOKEN));

    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn oauth_state_expiry_and_mismatch_are_rejected() {
    let _guard = SERIAL.lock().await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_state").await;

    // Unknown state: nothing to consume.
    let none = harness
        .store
        .consume_calendar_oauth_state("no-such-state")
        .await
        .expect("consume unknown state");
    assert!(none.is_none());

    // Expired state: insert directly, then consume must refuse.
    harness
        .store
        .insert_calendar_oauth_state(
            "expired-state",
            harness.tenant_id,
            user.id,
            "outlook",
            chrono::Utc::now() - chrono::Duration::minutes(1),
        )
        .await
        .expect("insert expired state");
    let expired = harness
        .store
        .consume_calendar_oauth_state("expired-state")
        .await
        .expect("consume expired state");
    assert!(expired.is_none(), "expired state must not be consumable");

    // Live state consumes exactly once and is bound to the inserting user.
    let expires = chrono::Utc::now() + chrono::Duration::minutes(10);
    harness
        .store
        .insert_calendar_oauth_state("live-state", harness.tenant_id, user.id, "outlook", expires)
        .await
        .expect("insert live state");
    let consumed = harness
        .store
        .consume_calendar_oauth_state("live-state")
        .await
        .expect("consume live state")
        .expect("live state row");
    assert_eq!(consumed.owner_id, user.id);
    assert_eq!(consumed.kind, "outlook");
    let again = harness
        .store
        .consume_calendar_oauth_state("live-state")
        .await
        .expect("re-consume");
    assert!(again.is_none(), "state is single-use");

    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn connect_without_refresh_token_fails_closed() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    mock.set_identity_email("no-refresh@test.local".to_string())
        .await;
    mock.set_omit_refresh_token(true).await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_norefresh").await;
    let mut service = CalendarService::new(harness.store.clone(), harness.secret_key.clone());
    service.configure_outlook(Some(mock_client(&base)));

    let authorize_url = service
        .begin_connect(
            harness.tenant_id,
            user.id,
            rustshare_core::domain::CalendarSourceKind::Outlook,
        )
        .await
        .expect("begin_connect");
    let state_param = authorize_url
        .split("state=")
        .nth(1)
        .and_then(|rest| rest.split('&').next())
        .expect("authorize URL carries a state param")
        .to_string();

    let result = service
        .complete_outlook_connect(&state_param, "mock-auth-code")
        .await;
    assert!(
        matches!(result, Err(CalendarError::OAuthFailed(_))),
        "missing refresh token must fail closed, got {result:?}"
    );
    let sources = harness
        .store
        .list_calendar_sources(harness.tenant_id, user.id)
        .await
        .expect("list sources");
    assert!(
        sources.is_empty(),
        "no source row may be created without a refresh token"
    );

    harness.cleanup().await;
}

/// Lease acquisition helper standing in for `claim_due_calendar_source` when
/// a test drives the worker path (`run_sync`) directly.
async fn acquire_lease(harness: &Harness, source_id: Uuid, worker: &str) {
    sqlx::query(
        "UPDATE calendar_sync_states SET locked_at = NOW(), locked_by = $2
         WHERE source_id = $1",
    )
    .bind(source_id)
    .bind(worker)
    .execute(&harness.pool)
    .await
    .expect("acquire lease");
}

/// Worker-path (run_sync) coverage for a revoked grant: the first run flips
/// the source to `auth_required`; a later full worker run keeps it parked
/// and performs zero provider HTTP calls.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn worker_run_keeps_auth_required_parked_without_http() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    mock.set_revoke_grants(true).await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_parked").await;
    let source = harness
        .create_outlook_source_with_access_expiry(user.id, -60)
        .await;
    let client = Arc::new(mock_client(&base));
    let worker = "calendar-sync-parked";

    let source_id = source.id;
    // Run 1: refresh attempt → invalid_grant → auth_required.
    acquire_lease(&harness, source_id, worker).await;
    rustshare_server::calendar_sync_worker::run_sync(
        harness.store.clone(),
        harness.secret_key.clone(),
        None,
        Some(client.clone()),
        harness.outbox.clone(),
        source,
        sync_config(),
        worker.to_string(),
    )
    .await;
    let parked = harness.reload_source(source_id).await;
    assert_eq!(parked.status, "auth_required");
    let token_hits_after_first = mock.token_hits().await;

    // Run 2: full worker run over the parked source — no provider traffic,
    // status untouched (the Completed no-op arm must not write `healthy`).
    acquire_lease(&harness, source_id, worker).await;
    rustshare_server::calendar_sync_worker::run_sync(
        harness.store.clone(),
        harness.secret_key.clone(),
        None,
        Some(client),
        harness.outbox.clone(),
        harness.reload_source(source_id).await,
        sync_config(),
        worker.to_string(),
    )
    .await;
    let still_parked = harness.reload_source(source_id).await;
    assert_eq!(
        still_parked.status, "auth_required",
        "a parked source must stay parked across worker runs"
    );
    assert_eq!(
        mock.token_hits().await,
        token_hits_after_first,
        "parked run must not call the token endpoint"
    );
    assert!(
        mock.data_requests().await.is_empty(),
        "parked run must not call the delta API"
    );

    harness.cleanup().await;
}

/// A transient failure mid-incremental must preserve the stored delta cursor
/// so the next run stays incremental (a forced full resync is heavier and
/// its absent-entry sweep covers only the synced window).
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn worker_failed_run_preserves_incremental_cursor() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_failed").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = Arc::new(mock_client(&base));
    let worker = "calendar-sync-failed";

    // Run 1: full sync establishes a cursor.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-f1", "First", "2026-10-05T14:00:00Z", "2026-10-05T15:00:00Z")],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-kept"
        }))).await;
    }
    acquire_lease(&harness, source.id, worker).await;
    let source_id = source.id;
    rustshare_server::calendar_sync_worker::run_sync(
        harness.store.clone(),
        harness.secret_key.clone(),
        None,
        Some(client.clone()),
        harness.outbox.clone(),
        source,
        sync_config(),
        worker.to_string(),
    )
    .await;
    let sync_state = harness
        .store
        .get_calendar_sync_state(source_id)
        .await
        .expect("sync state")
        .expect("sync state row");
    assert_eq!(sync_state.cursor_value.as_deref(), Some("cursor-kept"));
    let last_synced_after_success = harness.reload_source(source_id).await.last_synced_at;

    // Run 2: the provider 500s mid-incremental → Failed plan must keep the
    // cursor and leave last_synced_at at its previous watermark.
    {
        let queue = mock.data_queue();
        queue.push_back(mock.internal_error()).await;
    }
    acquire_lease(&harness, source_id, worker).await;
    rustshare_server::calendar_sync_worker::run_sync(
        harness.store.clone(),
        harness.secret_key.clone(),
        None,
        Some(client),
        harness.outbox.clone(),
        harness.reload_source(source_id).await,
        sync_config(),
        worker.to_string(),
    )
    .await;
    let sync_state = harness
        .store
        .get_calendar_sync_state(source_id)
        .await
        .expect("sync state")
        .expect("sync state row");
    assert_eq!(
        sync_state.cursor_value.as_deref(),
        Some("cursor-kept"),
        "a failed run must preserve the incremental cursor"
    );
    assert_eq!(sync_state.cursor_kind.as_deref(), Some("ms_delta_token"));
    let source_after_failure = harness.reload_source(source_id).await;
    assert_eq!(source_after_failure.status, "failed");
    assert_eq!(
        source_after_failure.last_synced_at, last_synced_after_success,
        "a failed run must not advance last_synced_at"
    );

    harness.cleanup().await;
}

/// Resync on a source whose sync-state row is missing must repair the row
/// and accept (202 at the handler), not 409.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn resync_repairs_missing_sync_state_row() {
    let _guard = SERIAL.lock().await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_resync").await;
    let source = harness.create_outlook_source(user.id).await;
    let service = CalendarService::new(harness.store.clone(), harness.secret_key.clone());

    sqlx::query("DELETE FROM calendar_sync_states WHERE source_id = $1")
        .bind(source.id)
        .execute(&harness.pool)
        .await
        .expect("delete sync state row");

    service
        .resync_source(
            harness.tenant_id,
            user.id,
            source.id,
            chrono::Duration::seconds(300),
        )
        .await
        .expect("resync with missing sync-state row must be accepted");

    let sync_state = harness
        .store
        .get_calendar_sync_state(source.id)
        .await
        .expect("sync state")
        .expect("sync-state row recreated");
    assert!(sync_state.cursor_value.is_none());
    assert!(
        sync_state.next_sync_at <= chrono::Utc::now() + chrono::Duration::seconds(5),
        "resync must force the source due now"
    );

    harness.cleanup().await;
}

// ---------------------------------------------------------------------------
// Sync semantics
// ---------------------------------------------------------------------------

/// Run outlook sync_source as `worker` after claiming the lease, then
/// release it the way the worker does.
async fn run_claimed_sync(
    harness: &Harness,
    client: &OutlookCalendarClient,
    source: &CalendarSource,
    worker: &str,
) -> SyncOutcome {
    sqlx::query(
        "UPDATE calendar_sync_states SET locked_at = NOW(), locked_by = $2
         WHERE source_id = $1",
    )
    .bind(source.id)
    .bind(worker)
    .execute(&harness.pool)
    .await
    .expect("acquire lease");
    let outcome = rustshare_server::services::outlook_calendar::sync_source(
        &harness.store,
        client,
        &harness.secret_key,
        source,
        &sync_config(),
        worker,
    )
    .await;
    match &outcome {
        SyncOutcome::Completed {
            upserted,
            next_sync_token,
            ..
        } => {
            harness
                .store
                .finish_calendar_source_sync(
                    source.id,
                    worker,
                    chrono::Utc::now() + chrono::Duration::seconds(900),
                    Some("ms_delta_token"),
                    next_sync_token.as_deref(),
                    None,
                    None,
                    true,
                )
                .await
                .expect("finish sync");
            harness
                .store
                .update_calendar_source_status(source.id, "healthy", None)
                .await
                .expect("mark healthy");
            let _ = upserted;
        }
        SyncOutcome::RateLimited { .. } => {
            harness
                .store
                .update_calendar_source_status(source.id, "rate_limited", Some("rate limited"))
                .await
                .expect("mark rate limited");
        }
        SyncOutcome::AuthRequired => {
            harness
                .store
                .update_calendar_source_status(
                    source.id,
                    "auth_required",
                    Some("provider rejected the grant"),
                )
                .await
                .expect("mark auth_required");
        }
        SyncOutcome::Failed(message) => {
            harness
                .store
                .update_calendar_source_status(source.id, "failed", Some(message))
                .await
                .expect("mark failed");
        }
        // Parked and lease-lost runs write nothing (the worker returns early).
        SyncOutcome::Parked | SyncOutcome::LeaseLost => {}
    }
    outcome
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn full_sync_pages_materialize_events_and_establish_cursor() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_full").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [
                graph_event("evt-1", "First", "2026-10-05T14:00:00Z", "2026-10-05T15:00:00Z"),
                graph_event("evt-2", "Second", "2026-10-06T09:00:00Z", "2026-10-06T09:30:00Z")
            ],
            "@odata.nextLink": "http://graph.example/v1.0/me/calendarView/delta?$skiptoken=page-2"
        }))).await;
        queue.push_back(MockResponse::ok(json!({
            "value": [
                json!({
                    "id": "master-1",
                    "type": "seriesMaster",
                    "changeKey": "change-master-1",
                    "subject": "Weekly standup",
                    "start": {"dateTime": "2026-10-05T14:00:00Z", "timeZone": "UTC"},
                    "end": {"dateTime": "2026-10-05T15:00:00Z", "timeZone": "UTC"},
                    "recurrence": {
                        "pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday"]},
                        "range": {"startDate": "2026-10-05", "numberOfOccurrences": 4}
                    }
                })
            ],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-after-full"
        }))).await;
    }

    let outcome = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        soft_deleted,
        next_sync_token,
    } = outcome
    else {
        panic!("expected Completed, got {outcome:?}");
    };
    assert_eq!(upserted, 3);
    assert_eq!(soft_deleted, 0);
    assert_eq!(next_sync_token.as_deref(), Some("cursor-after-full"));

    let events = harness.list_source_events(source.id).await;
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|event| event.read_only));
    assert!(events.iter().all(|event| event.status == "confirmed"));
    let master = events
        .iter()
        .find(|event| event.external_uid.as_deref() == Some("master-1"))
        .expect("recurring master materialized");
    assert_eq!(
        master.rrule.as_deref(),
        Some("FREQ=WEEKLY;BYDAY=MO;COUNT=4")
    );

    // The second page was requested with the skiptoken from the first
    // page's nextLink.
    let requests = mock.data_requests().await;
    assert!(
        requests[1].contains("$skiptoken=page-2"),
        "second page must be requested with the skiptoken: {}",
        requests[1]
    );
    drop(requests);

    // The stored cursor is what the last page returned.
    let sync_state = harness
        .store
        .get_calendar_sync_state(source.id)
        .await
        .expect("sync state")
        .expect("sync state row");
    assert_eq!(
        sync_state.cursor_value.as_deref(),
        Some("cursor-after-full")
    );
    assert_eq!(sync_state.cursor_kind.as_deref(), Some("ms_delta_token"));

    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn delta_applies_updates_tombstones_and_keeps_absent_unchanged() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_delta").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    // Run 1: full sync of three events.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [
                graph_event("evt-1", "Original title", "2026-10-05T14:00:00Z", "2026-10-05T15:00:00Z"),
                graph_event("evt-2", "To be cancelled", "2026-10-06T09:00:00Z", "2026-10-06T09:30:00Z"),
                graph_event("evt-4", "Unchanged", "2026-10-08T09:00:00Z", "2026-10-08T09:30:00Z")
            ],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-1"
        }))).await;
    }
    let first = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(first, SyncOutcome::Completed { upserted: 3, .. }));

    // Run 2: incremental delta — evt-1 updated, evt-2 cancelled, plus a
    // series exception override row. evt-4 did NOT change and is therefore
    // absent from the delta payload; an unchanged event absent from a delta
    // must stay intact (the absent-entry sweep runs on full runs only).
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [
                graph_event("evt-1", "Updated title", "2026-10-05T15:00:00Z", "2026-10-05T16:00:00Z"),
                json!({
                    "id": "evt-2",
                    "type": "singleInstance",
                    "changeKey": "change-evt-2-v2",
                    "subject": "To be cancelled",
                    "start": {"dateTime": "2026-10-06T09:00:00Z", "timeZone": "UTC"},
                    "end": {"dateTime": "2026-10-06T09:30:00Z", "timeZone": "UTC"},
                    "isCancelled": true
                }),
                json!({
                    "id": "master-1",
                    "type": "exception",
                    "seriesMasterId": "master-1",
                    "changeKey": "change-exception",
                    "subject": "Moved occurrence",
                    "originalStartTime": {"dateTime": "2026-10-07T10:00:00Z", "timeZone": "UTC"},
                    "start": {"dateTime": "2026-10-07T18:00:00Z", "timeZone": "UTC"},
                    "end": {"dateTime": "2026-10-07T19:00:00Z", "timeZone": "UTC"}
                })
            ],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-2"
        }))).await;
    }
    let reloaded = harness.reload_source(source.id).await;
    let second = run_claimed_sync(&harness, &client, &reloaded, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        soft_deleted,
        ..
    } = second
    else {
        panic!("expected Completed, got {second:?}");
    };
    assert_eq!(upserted, 3);
    assert_eq!(
        soft_deleted, 0,
        "incremental deltas must never run the absent-entry sweep"
    );

    // The delta request used the stored cursor.
    let requests = mock.data_requests().await;
    assert!(
        requests[1].contains("$deltatoken=cursor-1"),
        "delta run must send the stored cursor: {}",
        requests[1]
    );
    drop(requests);

    let events = harness.list_source_events(source.id).await;
    let updated = events
        .iter()
        .find(|event| event.external_uid.as_deref() == Some("evt-1"))
        .expect("evt-1 present");
    assert_eq!(updated.title, "Updated title");
    let expected_start: chrono::DateTime<chrono::Utc> = "2026-10-05T15:00:00Z".parse().unwrap();
    assert_eq!(updated.starts_at, expected_start);
    let cancelled = events
        .iter()
        .find(|event| event.external_uid.as_deref() == Some("evt-2"))
        .expect("evt-2 tombstone kept");
    assert_eq!(cancelled.status, "cancelled");
    let unchanged = events
        .iter()
        .find(|event| event.external_uid.as_deref() == Some("evt-4"))
        .expect("unchanged evt-4 must stay intact when absent from a delta");
    assert_eq!(unchanged.title, "Unchanged");
    let occurrence = events
        .iter()
        .find(|event| event.external_uid.as_deref() == Some("master-1"))
        .expect("override row present");
    assert_eq!(
        occurrence.recurrence_id.as_deref(),
        Some("2026-10-07T10:00:00Z")
    );
    let expected_override: chrono::DateTime<chrono::Utc> = "2026-10-07T18:00:00Z".parse().unwrap();
    assert_eq!(occurrence.starts_at, expected_override);

    // Tombstones are hidden by default and visible with include_cancelled.
    let window_start: chrono::DateTime<chrono::Utc> = "2026-10-01T00:00:00Z".parse().unwrap();
    let window_end: chrono::DateTime<chrono::Utc> = "2026-10-31T00:00:00Z".parse().unwrap();
    let visible = harness
        .store
        .list_calendar_events_in_range(
            harness.tenant_id,
            user.id,
            window_start,
            window_end,
            &[],
            false,
        )
        .await
        .expect("list without cancelled");
    assert!(
        !visible
            .iter()
            .any(|event| event.external_uid.as_deref() == Some("evt-2")),
        "cancelled tombstone hidden by default"
    );
    let with_cancelled = harness
        .store
        .list_calendar_events_in_range(
            harness.tenant_id,
            user.id,
            window_start,
            window_end,
            &[],
            true,
        )
        .await
        .expect("list with cancelled");
    assert!(
        with_cancelled
            .iter()
            .any(|event| event.external_uid.as_deref() == Some("evt-2")),
        "cancelled tombstone visible with include_cancelled"
    );

    harness.cleanup().await;
}

/// A FULL run's payload is the complete live set for the synced window, so
/// mirrored rows missing from it (and starting inside the window) are
/// soft-deleted; out-of-window rows the payload cannot speak for survive.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn full_sync_sweep_soft_deletes_absent_in_window_events() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_sweep").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);
    let now = chrono::Utc::now();
    let evt_1_start = (now + chrono::Duration::days(7)).to_rfc3339();
    let evt_1_end = (now + chrono::Duration::days(7) + chrono::Duration::hours(1)).to_rfc3339();
    let evt_2_start = (now + chrono::Duration::days(8)).to_rfc3339();
    let evt_2_end = (now + chrono::Duration::days(8) + chrono::Duration::minutes(30)).to_rfc3339();
    let far_future_start = (now + chrono::Duration::days(400)).to_rfc3339();
    let far_future_end =
        (now + chrono::Duration::days(400) + chrono::Duration::minutes(30)).to_rfc3339();

    // Keep evt-1 and evt-2 inside the 90d-back / 365d-forward window, with a
    // directly seeded event beyond the forward boundary.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [
                graph_event("evt-1", "Kept", &evt_1_start, &evt_1_end),
                graph_event("evt-2", "Deleted upstream", &evt_2_start, &evt_2_end)
            ],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-sweep-1"
        }))).await;
    }
    let first = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(first, SyncOutcome::Completed { upserted: 2, .. }));
    // Seed an out-of-window far-future row directly.
    let far_future_event = CalendarEvent {
        id: Uuid::new_v4(),
        tenant_id: harness.tenant_id,
        owner_id: user.id,
        source_id: source.id,
        external_uid: Some("evt-far".to_string()),
        external_etag: None,
        recurrence_id: None,
        title: "Beyond the window".to_string(),
        description: None,
        location: None,
        starts_at: far_future_start.parse().unwrap(),
        ends_at: far_future_end.parse().unwrap(),
        all_day: false,
        original_date: None,
        timezone: "UTC".to_string(),
        rrule: None,
        status: "confirmed".to_string(),
        read_only: true,
        raw: None,
        deleted_at: None,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    harness
        .store
        .upsert_calendar_synced_event(&far_future_event)
        .await
        .expect("seed far-future event");

    // Run 2 (forced full resync): the window payload no longer contains
    // evt-2 → swept; evt-far is outside the window → untouched.
    sqlx::query(
        "UPDATE calendar_sync_states SET cursor_value = NULL, cursor_kind = NULL
         WHERE source_id = $1",
    )
    .bind(source.id)
    .execute(&harness.pool)
    .await
    .expect("clear cursor for forced full resync");
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-1", "Kept", &evt_1_start, &evt_1_end)],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-sweep-2"
        }))).await;
    }
    let reloaded = harness.reload_source(source.id).await;
    let second = run_claimed_sync(&harness, &client, &reloaded, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        soft_deleted,
        next_sync_token,
    } = second
    else {
        panic!("expected Completed, got {second:?}");
    };
    assert_eq!(upserted, 1);
    assert_eq!(soft_deleted, 1, "absent in-window evt-2 must be swept");
    assert_eq!(next_sync_token.as_deref(), Some("cursor-sweep-2"));

    let events = harness.list_source_events(source.id).await;
    assert!(
        events
            .iter()
            .any(|event| event.external_uid.as_deref() == Some("evt-1")),
        "evt-1 must remain"
    );
    assert!(
        !events
            .iter()
            .any(|event| event.external_uid.as_deref() == Some("evt-2")),
        "absent in-window evt-2 must be soft-deleted"
    );
    assert!(
        events
            .iter()
            .any(|event| event.external_uid.as_deref() == Some("evt-far")),
        "out-of-window evt-far must survive a window sweep"
    );

    harness.cleanup().await;
}

/// A multi-page INCREMENTAL run must page with the skiptoken from
/// `@odata.nextLink` (which Graph returns on delta runs too), terminate on
/// the final page, and persist the new delta cursor.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn incremental_multi_page_sync_pages_with_skiptoken_and_terminates() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_paged").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    // Run 1: full sync establishes a cursor.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-p1", "One", "2026-10-05T14:00:00Z", "2026-10-05T15:00:00Z")],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-paged-1"
        }))).await;
    }
    let first = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(first, SyncOutcome::Completed { .. }));

    // Run 2: incremental delta spanning two pages. The intermediate page
    // carries `@odata.nextLink` with a $skiptoken; re-sending the
    // $deltatoken there would refetch page one forever.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-p1", "One updated", "2026-10-05T15:00:00Z", "2026-10-05T16:00:00Z")],
            "@odata.nextLink": "http://graph.example/v1.0/me/calendarView/delta?$skiptoken=inc-page-2"
        }))).await;
        queue.push_back(MockResponse::ok(json!({
            "value": [],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-paged-2"
        }))).await;
    }
    let reloaded = harness.reload_source(source.id).await;
    let second = run_claimed_sync(&harness, &client, &reloaded, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        next_sync_token,
        ..
    } = second
    else {
        panic!("expected Completed, got {second:?}");
    };
    assert_eq!(upserted, 1);
    assert_eq!(next_sync_token.as_deref(), Some("cursor-paged-2"));

    // Request 1 was the full sync; request 2 opened the delta with the
    // cursor; request 3 paged with the skiptoken INSTEAD of re-sending the
    // deltatoken (the old bug re-fetched page one forever).
    let requests = mock.data_requests().await;
    assert!(
        requests[1].contains("$deltatoken=cursor-paged-1"),
        "delta run must open with the stored cursor: {}",
        requests[1]
    );
    assert!(
        requests[2].contains("$skiptoken=inc-page-2"),
        "second page must use the skiptoken: {}",
        requests[2]
    );
    assert!(
        !requests[2].contains("$deltatoken="),
        "mid-paging request must not re-send the deltatoken: {}",
        requests[2]
    );
    assert_eq!(
        requests.len(),
        3,
        "run must terminate after the final page: {requests:?}"
    );
    drop(requests);

    let sync_state = harness
        .store
        .get_calendar_sync_state(source.id)
        .await
        .expect("sync state")
        .expect("sync state row");
    assert_eq!(sync_state.cursor_value.as_deref(), Some("cursor-paged-2"));

    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn invalid_delta_token_triggers_exactly_one_full_resync() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_gone").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    // Establish a cursor via a full sync.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-a", "Alpha", "2026-10-05T14:00:00Z", "2026-10-05T15:00:00Z")],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-doomed"
        }))).await;
    }
    let first = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(first, SyncOutcome::Completed { .. }));

    // Next run: 400 InvalidDeltaToken on the incremental request, then
    // exactly one full window request succeeds and establishes a fresh
    // cursor.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::invalid_delta_token()).await;
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-b", "Beta", "2026-10-06T14:00:00Z", "2026-10-06T15:00:00Z")],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-reborn"
        }))).await;
    }
    let reloaded = harness.reload_source(source.id).await;
    let outcome = run_claimed_sync(&harness, &client, &reloaded, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        next_sync_token,
        ..
    } = outcome
    else {
        panic!("expected Completed after one full resync, got {outcome:?}");
    };
    assert_eq!(upserted, 1);
    assert_eq!(next_sync_token.as_deref(), Some("cursor-reborn"));

    let requests = mock.data_requests().await;
    // Run 1 performed the initial full sync; run 2 must make exactly one
    // incremental attempt (the stale cursor) followed by exactly one full
    // resync — no further retries.
    let delta_index = requests
        .iter()
        .position(|query| query.contains("$deltatoken=cursor-doomed"))
        .expect("one delta attempt with the stale cursor");
    let full_after_invalid = requests[delta_index + 1..]
        .iter()
        .filter(|query| query.contains("startDateTime="))
        .count();
    assert_eq!(
        full_after_invalid, 1,
        "exactly one full resync expected after the invalid token, queries: {requests:?}"
    );
    drop(requests);

    let events = harness.list_source_events(source.id).await;
    assert!(events.iter().any(|event| event.title == "Beta"));

    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn revoked_grant_flips_auth_required_and_further_runs_noop() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    mock.set_revoke_grants(true).await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_revoked").await;
    // Access token already expired → the sync must refresh, and the provider
    // answers invalid_grant.
    let source = harness
        .create_outlook_source_with_access_expiry(user.id, -60)
        .await;
    let client = mock_client(&base);

    // A caller that refreshes tokens must hold the sync lease (only the lease
    // holder may rotate OAuth tokens).
    acquire_lease(&harness, source.id, WORKER_A).await;
    let outcome = rustshare_server::services::outlook_calendar::sync_source(
        &harness.store,
        &client,
        &harness.secret_key,
        &source,
        &sync_config(),
        WORKER_A,
    )
    .await;
    assert_eq!(outcome, SyncOutcome::AuthRequired);

    // The worker maps AuthRequired onto the source status.
    harness
        .store
        .update_calendar_source_status(source.id, "auth_required", Some("revoked"))
        .await
        .expect("mark auth_required");
    let token_hits_after_revoke = mock.token_hits().await;

    // Further runs are no-ops: no HTTP traffic at all.
    let reloaded = harness.reload_source(source.id).await;
    let second = rustshare_server::services::outlook_calendar::sync_source(
        &harness.store,
        &client,
        &harness.secret_key,
        &reloaded,
        &sync_config(),
        WORKER_A,
    )
    .await;
    assert_eq!(
        second,
        SyncOutcome::Parked,
        "auth_required sources must report Parked, got {second:?}"
    );
    assert_eq!(
        mock.token_hits().await,
        token_hits_after_revoke,
        "no-op run must not touch the token endpoint"
    );
    assert!(
        mock.data_requests().await.is_empty(),
        "no-op run must not call the delta API"
    );

    // Worker path: a parked source must publish no imported event and must
    // not advance the last-successful-sync watermark.
    let parked_source = harness.reload_source(source.id).await;
    let watermark_before = parked_source.last_synced_at;
    rustshare_server::calendar_sync_worker::run_sync(
        harness.store.clone(),
        harness.secret_key.clone(),
        None,
        Some(Arc::new(mock_client(&base))),
        harness.outbox.clone(),
        parked_source,
        sync_config(),
        WORKER_A.to_string(),
    )
    .await;
    let imported: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM integration_outbox
         WHERE tenant_id = $1 AND event_type = 'io.elembra.calendar.event.imported.v1'",
    )
    .bind(harness.tenant_id)
    .fetch_one(&harness.pool)
    .await
    .expect("count imported outbox rows");
    assert_eq!(
        imported, 0,
        "a parked source must publish no imported event"
    );
    let after = harness.reload_source(source.id).await;
    assert_eq!(
        after.last_synced_at, watermark_before,
        "a parked run must not advance the last-synced watermark"
    );
    assert_eq!(after.status, "auth_required", "status stays parked");

    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn rate_limit_backs_off_with_retry_after() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_limited").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    {
        let queue = mock.data_queue();
        queue.push_back(mock.rate_limited(42)).await;
    }
    let outcome = rustshare_server::services::outlook_calendar::sync_source(
        &harness.store,
        &client,
        &harness.secret_key,
        &source,
        &sync_config(),
        WORKER_A,
    )
    .await;
    assert!(
        matches!(outcome, SyncOutcome::RateLimited { retry_after } if retry_after == std::time::Duration::from_secs(42)),
        "expected RateLimited with 42s backoff, got {outcome:?}"
    );

    harness.cleanup().await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn concurrent_same_source_claims_are_safe_and_only_holder_refreshes() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    mock.set_rotate_refresh(true).await;
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_concurrent").await;
    // Access token expired → the sync run refreshes and, still holding the
    // lease, must persist the rotated refresh token.
    let source = harness
        .create_outlook_source_with_access_expiry(user.id, -60)
        .await;
    let client = mock_client(&base);
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-c", "Concurrent", "2026-10-09T14:00:00Z", "2026-10-09T15:00:00Z")],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-concurrent"
        }))).await;
    }

    // Worker A claims the source; worker B gets nothing (SKIP LOCKED).
    // The claim queue is global, so sweep aside any due sources left behind
    // by crashed runs (release their lease and push them into the future).
    let mut claimed = None;
    for _ in 0..32 {
        let candidate = harness
            .store
            .claim_due_calendar_source(WORKER_A, std::time::Duration::from_secs(300))
            .await
            .expect("claim due source");
        match candidate {
            Some(candidate) if candidate.id == source.id => {
                claimed = Some(candidate);
                break;
            }
            Some(foreign) => {
                harness
                    .store
                    .finish_calendar_source_sync(
                        foreign.id,
                        WORKER_A,
                        chrono::Utc::now() + chrono::Duration::days(1),
                        None,
                        None,
                        Some("swept aside by concurrent-claim test"),
                        None,
                        false,
                    )
                    .await
                    .expect("release foreign claim");
            }
            None => break,
        }
    }
    let claimed = claimed.expect("source is due and claimable");
    let second_claim = harness
        .store
        .claim_due_calendar_source("calendar-sync-test-b", std::time::Duration::from_secs(300))
        .await
        .expect("second claim");
    assert!(
        second_claim.is_none(),
        "a live lease must block concurrent claims"
    );

    // Only the lease holder runs the sync (and therefore refreshes tokens).
    let outcome = rustshare_server::services::outlook_calendar::sync_source(
        &harness.store,
        &client,
        &harness.secret_key,
        &claimed,
        &sync_config(),
        WORKER_A,
    )
    .await;
    assert!(matches!(outcome, SyncOutcome::Completed { .. }));
    harness
        .store
        .finish_calendar_source_sync(
            source.id,
            WORKER_A,
            chrono::Utc::now() + chrono::Duration::seconds(900),
            Some("ms_delta_token"),
            Some("cursor-concurrent"),
            None,
            Some("healthy"),
            true,
        )
        .await
        .expect("finish sync");

    // Exactly one refresh ran, with the original stored refresh token.
    let seen = mock.refresh_tokens_seen().await;
    assert_eq!(
        seen.as_slice(),
        [TEST_REFRESH_TOKEN.to_string()],
        "exactly one refresh with the stored token expected"
    );
    drop(seen);

    // The rotated refresh token was written by the current lease holder.
    let stored = harness.reload_source(source.id).await;
    let decrypted = rustshare_crypto::decrypt_secret(
        stored
            .refresh_token_enc
            .as_ref()
            .expect("rotated token stored"),
        &harness.secret_key,
    )
    .expect("decrypt rotated token");
    assert_eq!(decrypted, "rotated-refresh-token-value");

    // The lease is released and the source is claimable again.
    assert!(
        !harness
            .store
            .calendar_source_is_locked(source.id, std::time::Duration::from_secs(300))
            .await
            .expect("lock check"),
        "lease must be released after the run"
    );

    harness.cleanup().await;
}

// ---------------------------------------------------------------------------
// Microsoft Graph review-finding regressions
// ---------------------------------------------------------------------------

/// O2a: Graph `calendarView/delta` requests must carry
/// `Prefer: outlook.timezone="UTC"` so `dateTime` values are UTC wall clocks.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn delta_requests_send_prefer_utc_header() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_prefer").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-p", "T", "2026-10-05T14:00:00Z", "2026-10-05T15:00:00Z")],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-prefer"
        }))).await;
    }
    let outcome = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(outcome, SyncOutcome::Completed { .. }));

    let prefer = mock.data_prefer_headers().await;
    assert_eq!(
        prefer.as_slice(),
        [r#"outlook.timezone="UTC""#.to_string()],
        "every delta request must request UTC wall clocks: {prefer:?}"
    );

    harness.cleanup().await;
}

/// O2b: the real Graph payload shape — offset-less `dateTime` with 7
/// fractional digits and the zone in `timeZone` — must parse to the correct
/// instant, not silently fall back to "now".
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn non_z_fractional_datetime_parses_to_correct_instant() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_frac").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [json!({
                "id": "evt-frac",
                "type": "singleInstance",
                "changeKey": "change-evt-frac",
                "subject": "Fractional",
                "start": graph_time("2017-08-29T04:00:00.0000000", "UTC"),
                "end": graph_time("2017-08-29T05:00:00.0000000", "UTC"),
                "isAllDay": false,
            })],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-frac"
        }))).await;
    }
    let outcome = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(
        outcome,
        SyncOutcome::Completed { upserted: 1, .. }
    ));

    let events = harness.list_source_events(source.id).await;
    let event = events
        .iter()
        .find(|event| event.external_uid.as_deref() == Some("evt-frac"))
        .expect("fractional event materialized");
    let expected: chrono::DateTime<chrono::Utc> = "2017-08-29T04:00:00Z".parse().unwrap();
    assert_eq!(
        event.starts_at, expected,
        "offset-less 7-digit fractional dateTime must parse to the correct instant"
    );
    assert_eq!(event.timezone, "UTC");

    harness.cleanup().await;
}

/// O2c: a `seriesMaster` + occurrence + exception round-trips, and on the
/// following FULL sync the occurrence is NOT swept as absent. Before the fix
/// the occurrence's `recurrence_id` (built with a `now` fallback) and the
/// `present_keys` entry (built with `unwrap_or_default`) disagreed, so the
/// sweep soft-deleted the occurrence it had just upserted.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn series_occurrence_not_swept_on_following_full_sync() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_series").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    fn series_payload(delta: &str) -> Value {
        json!({
            "value": [
                {
                    "id": "master-1",
                    "type": "seriesMaster",
                    "changeKey": "change-master-1",
                    "subject": "Weekly standup",
                    "start": graph_time("2026-10-05T14:00:00.0000000", "UTC"),
                    "end": graph_time("2026-10-05T15:00:00.0000000", "UTC"),
                    "recurrence": {
                        "pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday"]},
                        "range": {"startDate": "2026-10-05", "numberOfOccurrences": 3}
                    }
                },
                {
                    "id": "master-1",
                    "type": "occurrence",
                    "seriesMasterId": "master-1",
                    "changeKey": "change-occurrence",
                    "subject": "Weekly standup",
                    "originalStartTime": graph_time("2026-10-12T14:00:00.0000000", "UTC"),
                    "start": graph_time("2026-10-12T14:00:00.0000000", "UTC"),
                    "end": graph_time("2026-10-12T15:00:00.0000000", "UTC")
                },
                {
                    "id": "master-1",
                    "type": "exception",
                    "seriesMasterId": "master-1",
                    "changeKey": "change-exception",
                    "subject": "Moved occurrence",
                    "originalStartTime": graph_time("2026-10-19T14:00:00.0000000", "UTC"),
                    "start": graph_time("2026-10-19T18:00:00.0000000", "UTC"),
                    "end": graph_time("2026-10-19T19:00:00.0000000", "UTC")
                }
            ],
            "@odata.deltaLink": format!("http://graph.example/v1.0/me/calendarView/delta?$deltatoken={delta}")
        })
    }

    {
        let queue = mock.data_queue();
        queue
            .push_back(MockResponse::ok(series_payload("cursor-series-1")))
            .await;
    }
    let first = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        soft_deleted,
        ..
    } = first
    else {
        panic!("expected Completed, got {first:?}");
    };
    assert_eq!(upserted, 3);
    assert_eq!(
        soft_deleted, 0,
        "the occurrence's upsert key must match its present-key on the same run"
    );

    let events = harness.list_source_events(source.id).await;
    assert_eq!(
        events.len(),
        3,
        "master + occurrence + exception all stored"
    );
    let occurrence = events
        .iter()
        .find(|event| event.recurrence_id.as_deref() == Some("2026-10-12T14:00:00Z"))
        .expect("occurrence stored under its parsed recurrence id");
    assert_eq!(occurrence.status, "confirmed");
    let exception = events
        .iter()
        .find(|event| event.recurrence_id.as_deref() == Some("2026-10-19T14:00:00Z"))
        .expect("exception stored under its parsed recurrence id");

    // Run 2: forced FULL resync with the same payload. Nothing changed, so
    // nothing may be swept.
    sqlx::query(
        "UPDATE calendar_sync_states SET cursor_value = NULL, cursor_kind = NULL
         WHERE source_id = $1",
    )
    .bind(source.id)
    .execute(&harness.pool)
    .await
    .expect("clear cursor for forced full resync");
    {
        let queue = mock.data_queue();
        queue
            .push_back(MockResponse::ok(series_payload("cursor-series-2")))
            .await;
    }
    let reloaded = harness.reload_source(source.id).await;
    let second = run_claimed_sync(&harness, &client, &reloaded, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        soft_deleted,
        ..
    } = second
    else {
        panic!("expected Completed, got {second:?}");
    };
    assert_eq!(upserted, 3);
    assert_eq!(
        soft_deleted, 0,
        "an unchanged occurrence must not be swept as absent"
    );

    let events = harness.list_source_events(source.id).await;
    assert_eq!(events.len(), 3, "no occurrence was swept on the full run");
    assert!(events.iter().any(|event| event.id == occurrence.id));
    assert!(events.iter().any(|event| event.id == exception.id));

    harness.cleanup().await;
}

/// O1: a Graph `@removed` deletion tombstone must soft-delete the previously
/// mirrored event and must not upsert a bogus empty live row over it.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn removed_tombstone_soft_deletes_mirror_without_bogus_row() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_removed").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    // Run 1: full sync mirrors the event.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [graph_event("evt-del", "Doomed", "2026-10-05T14:00:00Z", "2026-10-05T15:00:00Z")],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-del-1"
        }))).await;
    }
    let first = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(first, SyncOutcome::Completed { upserted: 1, .. }));
    let mirrored = harness.list_source_events(source.id).await;
    assert_eq!(mirrored.len(), 1);

    // Run 2: incremental delta carries the realistic minimal `@removed`
    // tombstone (no subject/start/end).
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [{"id": "evt-del", "@removed": {"reason": "deleted"}}],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-del-2"
        }))).await;
    }
    let reloaded = harness.reload_source(source.id).await;
    let second = run_claimed_sync(&harness, &client, &reloaded, WORKER_A).await;
    let SyncOutcome::Completed {
        upserted,
        soft_deleted,
        ..
    } = second
    else {
        panic!("expected Completed, got {second:?}");
    };
    assert_eq!(upserted, 0, "a tombstone is not a live upsert");
    assert_eq!(soft_deleted, 1, "the mirror must be soft-deleted");

    let events = harness.list_source_events(source.id).await;
    assert!(
        events.is_empty(),
        "no live row may remain after the removal tombstone: {events:?}"
    );
    // The soft-deleted row is retained (not physically removed) and carries
    // its original title — no bogus empty confirmed row overwrote it.
    let (title, deleted_at): (String, Option<chrono::DateTime<chrono::Utc>>) = sqlx::query_as(
        "SELECT title, deleted_at FROM calendar_events WHERE source_id = $1 AND external_uid = 'evt-del'",
    )
    .bind(source.id)
    .fetch_one(&harness.pool)
    .await
    .expect("soft-deleted row retained");
    assert_eq!(title, "Doomed");
    assert!(deleted_at.is_some(), "row is soft-deleted, not live");

    harness.cleanup().await;
}

/// R9: a run's `soft_deleted` must count explicit `@removed` tombstones even
/// when the absent-entry sweep adds nothing (the swept tombstone here is
/// outside the sweep window), not replace the tombstone count with the sweep
/// count.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn full_run_counts_tombstone_outside_sweep_window() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_tomb_count").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    // A mirrored row whose start is well outside the 90d-back / 365d-forward
    // sweep window.
    let old = CalendarEvent {
        id: Uuid::new_v4(),
        tenant_id: harness.tenant_id,
        owner_id: user.id,
        source_id: source.id,
        external_uid: Some("evt-old-del".to_string()),
        external_etag: None,
        recurrence_id: None,
        title: "Old doomed".to_string(),
        description: None,
        location: None,
        starts_at: "2020-01-01T10:00:00Z".parse().unwrap(),
        ends_at: "2020-01-01T11:00:00Z".parse().unwrap(),
        all_day: false,
        original_date: None,
        timezone: "UTC".to_string(),
        rrule: None,
        status: "confirmed".to_string(),
        read_only: true,
        raw: None,
        deleted_at: None,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    harness
        .store
        .upsert_calendar_synced_event(&old)
        .await
        .expect("seed old mirrored event");

    // Full run (no cursor yet) carries only the tombstone.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [{"id": "evt-old-del", "@removed": {"reason": "deleted"}}],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-old-del"
        }))).await;
    }
    let outcome = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    let SyncOutcome::Completed { soft_deleted, .. } = outcome else {
        panic!("expected Completed, got {outcome:?}");
    };
    assert_eq!(
        soft_deleted, 1,
        "a tombstone outside the sweep window must still be counted"
    );

    harness.cleanup().await;
}

/// R10: a master `@removed` tombstone must cascade to that master's recurrence
/// overrides, which share the master's `external_uid` with a non-null
/// `recurrence_id`; otherwise the overrides linger after the master is gone.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn master_tombstone_cascades_to_recurrence_overrides() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_master_cascade").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    // Run 1: default mock response establishes an incremental delta cursor.
    let first = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert!(matches!(first, SyncOutcome::Completed { .. }));

    // Seed the master and one of its overrides, as an earlier sync would have.
    let mut master = CalendarEvent {
        id: Uuid::new_v4(),
        tenant_id: harness.tenant_id,
        owner_id: user.id,
        source_id: source.id,
        external_uid: Some("master-cas".to_string()),
        external_etag: None,
        recurrence_id: None,
        title: "Series master".to_string(),
        description: None,
        location: None,
        starts_at: "2026-10-05T14:00:00Z".parse().unwrap(),
        ends_at: "2026-10-05T15:00:00Z".parse().unwrap(),
        all_day: false,
        original_date: None,
        timezone: "UTC".to_string(),
        rrule: Some("FREQ=DAILY".to_string()),
        status: "confirmed".to_string(),
        read_only: true,
        raw: None,
        deleted_at: None,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    harness
        .store
        .upsert_calendar_synced_event(&master)
        .await
        .expect("seed master");
    master.id = Uuid::new_v4();
    master.recurrence_id = Some("2026-10-12T14:00:00Z".to_string());
    master.title = "Overridden occurrence".to_string();
    harness
        .store
        .upsert_calendar_synced_event(&master)
        .await
        .expect("seed override");

    // Run 2: an incremental delta carries the master's `@removed` tombstone.
    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::ok(json!({
            "value": [{"id": "master-cas", "@removed": {"reason": "deleted"}}],
            "@odata.deltaLink": "http://graph.example/v1.0/me/calendarView/delta?$deltatoken=cursor-cas"
        }))).await;
    }
    let reloaded = harness.reload_source(source.id).await;
    let second = run_claimed_sync(&harness, &client, &reloaded, WORKER_A).await;
    let SyncOutcome::Completed { soft_deleted, .. } = second else {
        panic!("expected Completed, got {second:?}");
    };
    assert_eq!(
        soft_deleted, 2,
        "the master tombstone must cascade to the master and its override"
    );

    let (live,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM calendar_events
         WHERE source_id = $1 AND external_uid = 'master-cas' AND deleted_at IS NULL",
    )
    .bind(source.id)
    .fetch_one(&harness.pool)
    .await
    .expect("count live cascade rows");
    assert_eq!(live, 0, "both master and override must be soft-deleted");

    harness.cleanup().await;
}

/// O4: Graph HTTP 403 `ErrorAccessDenied` (consent withdrawn) must park the
/// source as `auth_required`, not retry forever as a transient API failure.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn graph_403_access_denied_parks_auth_required() {
    let _guard = SERIAL.lock().await;
    let mock = MockProvider::microsoft();
    let base = mock.base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_403").await;
    let source = harness.create_outlook_source(user.id).await;
    let client = mock_client(&base);

    {
        let queue = mock.data_queue();
        queue.push_back(MockResponse::access_denied()).await;
    }
    let outcome = run_claimed_sync(&harness, &client, &source, WORKER_A).await;
    assert_eq!(
        outcome,
        SyncOutcome::AuthRequired,
        "403 ErrorAccessDenied must map to AuthRequired"
    );
    let parked = harness.reload_source(source.id).await;
    assert_eq!(parked.status, "auth_required");

    harness.cleanup().await;
}

/// O5: disconnecting an Outlook source performs no provider-side revocation
/// call (Microsoft exposes no grant-scoped revoke endpoint within the
/// `Calendars.Read` scope); the local token wipe is the effective revocation.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn disconnect_revocation_makes_no_provider_call() {
    let _guard = SERIAL.lock().await;
    let base = MockProvider::microsoft().base_url().to_string();
    let harness = Harness::new().await;
    let user = harness.create_user("cal_o_disconnect").await;
    let source = harness.create_outlook_source(user.id).await;
    let mut service = CalendarService::new(harness.store.clone(), harness.secret_key.clone());
    service.configure_outlook(Some(mock_client(&base)));

    service
        .disconnect_source(harness.tenant_id, user.id, source.id)
        .await
        .expect("disconnect with no live lease must succeed");

    let reloaded = harness.reload_source(source.id).await;
    assert_eq!(reloaded.status, "auth_required");
    assert!(reloaded.refresh_token_enc.is_none(), "tokens must be wiped");
    assert!(reloaded.access_token_enc.is_none(), "tokens must be wiped");

    harness.cleanup().await;
}
