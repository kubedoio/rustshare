//! DB-backed integration suite for the Calendar Application internal-events
//! API (issue #315, Task 1 of the calendar implementation plan).
//!
//! Covers: 403 when the Application is disabled for the tenant, the
//! create/list/update/delete round-trip (including lazy internal-source
//! creation and idempotent delete), 404 for foreign-owned event IDs, the
//! 400-day range-window rejection, and the 409 read-only-mirror rejection
//! for events of non-internal sources.
//!
//! DB-backed and `#[ignore]`d; run against the dev database (migrations
//! applied) with `--test-threads=1`:
//!
//!   set -a; . ./backend/.env; set +a; SQLX_OFFLINE=true \
//!     cargo test -p rustshare-server --test calendar_api_test -- \
//!       --ignored --test-threads=1
//!
//! Every test takes the shared `SERIAL` guard and cleans up exactly the rows
//! it created under fresh tenants.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use chrono::{DateTime, Utc};
use rustshare_core::domain::{ApplicationRegistry, MailMessage, MailSourceMode};
use rustshare_resource_auth::{ResourceOwnerRegistry, SourceAuthorizer};
use rustshare_server::services::calendar_service::CalendarError;
use rustshare_server::services::google_calendar::{
    CalendarSyncConfig, GoogleCalendarClient, SyncOutcome,
};
use rustshare_server::state::AppState;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod support;

use support::calendar_harness::*;

fn install_notes_authorizer(state: &mut AppState) {
    let applications = ApplicationRegistry::first_party().expect("first-party applications");
    let mut owners = ResourceOwnerRegistry::new();
    owners
        .register(
            Arc::new(rustshare_server::authz::NotesResourceOwner::new(
                state.note_service.clone(),
            )),
            &applications,
        )
        .expect("register Notes owner");
    state.source_authorizer = Arc::new(SourceAuthorizer::new(owners));
}

async fn meeting_modified_event_count(pool: &PgPool, meeting_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*)::bigint FROM events
          WHERE aggregate_id = $1 AND event_type LIKE '%MeetingNoteModified%'",
    )
    .bind(meeting_id)
    .fetch_one(pool)
    .await
    .expect("count meeting modification events")
}

fn create_event_body() -> Value {
    json!({
        "title": "Sprint review",
        "description": "Weekly sync",
        "location": "Room 1",
        "starts_at": "2026-10-05T14:00:00Z",
        "ends_at": "2026-10-05T15:00:00Z",
        "all_day": false,
        "timezone": "Europe/Berlin",
        "rrule": null
    })
}

/// Exactly the payload the Calendar UI sends for a create: the required
/// fields plus explicit nulls for the optional ones, with no `all_day` and no
/// `rrule` keys (serde defaults `all_day`, treats `rrule` as absent).
fn minimal_ui_event_body() -> Value {
    json!({
        "title": "Board meeting",
        "starts_at": "2026-10-14T09:00:00Z",
        "ends_at": "2026-10-14T10:00:00Z",
        "timezone": "Europe/Berlin",
        "description": null,
        "location": null
    })
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn create_accepts_the_minimal_ui_payload() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_minimal_ui", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(minimal_ui_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    assert_eq!(body["title"], "Board meeting");
    assert_eq!(body["timezone"], "Europe/Berlin");
    assert_eq!(body["starts_at"], "2026-10-14T09:00:00Z");
    assert!(body["description"].is_null());
    assert!(body["location"].is_null());

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn event_note_is_idempotent_durable_and_survives_event_deletion() {
    let _guard = SERIAL.lock().await;
    let mut state = setup_test_env().await;
    install_notes_authorizer(&mut state);
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_event_note", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(create_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, created_event) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED);
    let event_id = created_event["id"].as_str().unwrap();

    let open_note = || {
        app.clone().oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/notes"))
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    let (first_response, concurrent_response) = tokio::join!(open_note(), open_note());
    let (first_status, first_payload) = response_json(first_response.unwrap()).await;
    let (concurrent_status, concurrent) = response_json(concurrent_response.unwrap()).await;
    assert_ne!(
        first_status, concurrent_status,
        "first response: {first_payload:?}; concurrent response: {concurrent:?}"
    );
    assert!(
        [first_status, concurrent_status].contains(&StatusCode::CREATED)
            && [first_status, concurrent_status].contains(&StatusCode::OK)
    );
    assert_eq!(concurrent["note_id"], first_payload["note_id"]);
    let first = if first_status == StatusCode::CREATED {
        first_payload
    } else {
        concurrent.clone()
    };
    assert_eq!(first["resource"]["application"], "io.elembra.notes");
    assert_eq!(first["resource"]["resourceType"], "notes.resource");

    let other_tenant_id = create_test_tenant(&state.db_pool).await;
    let other_user = create_test_user(&state, "calendar_event_note_other", other_tenant_id).await;
    configure_calendar(&state, other_tenant_id, other_user.id, true).await;
    let other_token = create_auth_token(&state, other_user.id, other_tenant_id);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/notes"))
                .method("POST")
                .header("Authorization", format!("Bearer {other_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/calendar/notes/{}/event",
                    first["note_id"].as_str().unwrap()
                ))
                .header("Authorization", format!("Bearer {other_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = open_note().await.unwrap();
    let (status, repeated) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(repeated["note_id"], first["note_id"]);

    for _ in 0..2 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/calendar/events/{event_id}/notes"))
                    .method("DELETE")
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }
    let response = open_note().await.unwrap();
    let (status, after_unlink) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_ne!(after_unlink["note_id"], first["note_id"]);
    let first_note_id = Uuid::parse_str(first["note_id"].as_str().unwrap()).unwrap();
    state
        .note_service
        .get_note(first_note_id, user.id, tenant_id)
        .await
        .expect("unlinking preserves the independent Note");

    let mut restarted_state = setup_test_env().await;
    install_notes_authorizer(&mut restarted_state);
    let restarted_token = create_auth_token(&restarted_state, user.id, tenant_id);
    let restarted_app = build_app(restarted_state.clone());
    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/notes"))
                .method("POST")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, after_restart) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after_restart["note_id"], after_unlink["note_id"]);

    let note_id = Uuid::parse_str(after_unlink["note_id"].as_str().unwrap()).unwrap();
    let note = restarted_state
        .note_service
        .get_note(note_id, user.id, tenant_id)
        .await
        .expect("linked Notes Application note persists");
    assert!(note.content.contains("## Agenda"));
    assert!(note.content.contains("Weekly sync"));

    restarted_state
        .note_service
        .delete_note(note_id, user.id, tenant_id)
        .await
        .expect("delete linked Note");
    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/notes"))
                .method("POST")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, replacement_note) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED);
    let replacement_note_id =
        Uuid::parse_str(replacement_note["note_id"].as_str().unwrap()).unwrap();
    assert_ne!(replacement_note_id, note_id);

    restarted_state
        .calendar_service
        .delete_event(tenant_id, user.id, Uuid::parse_str(event_id).unwrap())
        .await
        .expect("delete Calendar event");
    restarted_state
        .calendar_service
        .delete_event(tenant_id, user.id, Uuid::parse_str(event_id).unwrap())
        .await
        .expect("repeated event deletion is idempotent");
    let remaining_link: Option<Uuid> = sqlx::query_scalar(
        "SELECT note_id FROM calendar_event_note_links WHERE tenant_id = $1 AND event_id = $2",
    )
    .bind(tenant_id)
    .bind(Uuid::parse_str(event_id).unwrap())
    .fetch_optional(&restarted_state.db_pool)
    .await
    .expect("event link is removed with the event");
    assert!(remaining_link.is_none());
    restarted_state
        .note_service
        .get_note(replacement_note_id, user.id, tenant_id)
        .await
        .expect("deleting an event preserves its independent Note");

    for note_id in [first_note_id, replacement_note_id] {
        restarted_state
            .note_service
            .delete_note(note_id, user.id, tenant_id)
            .await
            .expect("clean up preserved test Note");
    }
    sqlx::query("DELETE FROM file_versions WHERE tenant_id = $1")
        .bind(tenant_id)
        .execute(&restarted_state.db_pool)
        .await
        .expect("clean up test Note versions");

    cleanup_tenant(&restarted_state.db_pool, other_tenant_id).await;
    cleanup_tenant(&restarted_state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn mail_calendar_link_reauthorizes_and_is_idempotent() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let foreign_tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_mail_link", tenant_id).await;
    let other = create_test_user(&state, "calendar_mail_link_other", tenant_id).await;
    let foreign_user =
        create_test_user(&state, "calendar_mail_link_foreign", foreign_tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    state
        .application_service
        .enable_application("io.elembra.mail", user.id, tenant_id)
        .await
        .expect("enable Mail");
    configure_calendar(&state, tenant_id, other.id, true).await;
    configure_calendar(&state, foreign_tenant_id, foreign_user.id, true).await;
    state
        .application_service
        .enable_application("io.elembra.mail", foreign_user.id, foreign_tenant_id)
        .await
        .expect("enable foreign Mail");
    let token = create_auth_token(&state, user.id, tenant_id);
    let other_token = create_auth_token(&state, other.id, tenant_id);
    let mut message = MailMessage::new(tenant_id, user.id, user.id, MailSourceMode::EmlUpload);
    message.subject = Some("Private subject".to_string());
    state
        .metadata_store
        .create_mail_message(&message)
        .await
        .expect("insert saved message");
    let mut foreign_message = MailMessage::new(
        foreign_tenant_id,
        foreign_user.id,
        foreign_user.id,
        MailSourceMode::EmlUpload,
    );
    foreign_message.subject = Some("Foreign private subject".to_string());
    state
        .metadata_store
        .create_mail_message(&foreign_message)
        .await
        .expect("insert foreign saved message");
    let app = build_app(state.clone());

    let event_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(minimal_ui_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, event) = response_json(event_response).await;
    assert_eq!(status, StatusCode::CREATED);
    let event_id = event["id"].as_str().unwrap();
    let mail_ref = format!("elembra://io.elembra.mail/message/{}", message.id);

    for (reference, expected_status, hidden_text) in [
        (
            "elembra://io.elembra.mail/message/not-a-uuid".to_string(),
            StatusCode::BAD_REQUEST,
            "Private subject",
        ),
        (
            format!("elembra://io.elembra.mail/message/{}", foreign_message.id),
            StatusCode::NOT_FOUND,
            "Foreign private subject",
        ),
    ] {
        let (status, body) = response_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/calendar/mail-links")
                        .method("POST")
                        .header("Authorization", format!("Bearer {token}"))
                        .header("Content-Type", "application/json")
                        .body(Body::from(
                            json!({ "event_id": event_id, "mail_message_ref": reference })
                                .to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(status, expected_status);
        assert!(!body.to_string().contains(hidden_text));
    }

    let foreign_event_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {other_token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(create_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, foreign_event) = response_json(foreign_event_response).await;
    assert_eq!(status, StatusCode::CREATED);
    let foreign_event_id = foreign_event["id"].as_str().unwrap();
    let (status, hidden_event) = response_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/calendar/mail-links")
                    .method("POST")
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({ "event_id": foreign_event_id, "mail_message_ref": mail_ref })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!hidden_event.to_string().contains("Sprint review"));

    let create_link = || {
        Request::builder()
            .uri("/api/v1/calendar/mail-links")
            .method("POST")
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(Body::from(
                json!({ "event_id": event_id, "mail_message_ref": mail_ref }).to_string(),
            ))
            .unwrap()
    };
    let (status, first) = response_json(app.clone().oneshot(create_link()).await.unwrap()).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, second) = response_json(app.clone().oneshot(create_link()).await.unwrap()).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(first["id"], second["id"]);
    let (concurrent_a, concurrent_b) = tokio::join!(
        app.clone().oneshot(create_link()),
        app.clone().oneshot(create_link())
    );
    let (status, concurrent_a) = response_json(concurrent_a.unwrap()).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, concurrent_b) = response_json(concurrent_b.unwrap()).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(concurrent_a["id"], concurrent_b["id"]);

    let (status, resolved) = response_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/calendar/events/{event_id}/mail-link"))
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resolved["mail_message_id"], message.id.to_string());
    assert!(resolved.get("subject").is_none());

    let (status, denied) = response_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/calendar/events/{event_id}/mail-link"))
                    .header("Authorization", format!("Bearer {other_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!denied.to_string().contains("Private subject"));

    state
        .application_service
        .disable_application("io.elembra.mail", user.id, tenant_id)
        .await
        .expect("disable Mail");
    let (status, _) = response_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/calendar/events/{event_id}/mail-link"))
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    state
        .application_service
        .enable_application("io.elembra.mail", user.id, tenant_id)
        .await
        .expect("reenable Mail");
    state
        .application_service
        .disable_application("io.elembra.calendar", user.id, tenant_id)
        .await
        .expect("disable Calendar");
    let (status, _) = response_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/calendar/events/{event_id}/mail-link"))
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    state
        .application_service
        .enable_application("io.elembra.calendar", user.id, tenant_id)
        .await
        .expect("reenable Calendar");
    state
        .metadata_store
        .delete_mail_message(message.id, user.id)
        .await
        .expect("delete source message");
    let (status, _) = response_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/calendar/events/{event_id}/mail-link"))
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    state
        .calendar_service
        .delete_event(tenant_id, user.id, Uuid::parse_str(event_id).unwrap())
        .await
        .expect("delete event");
    state
        .calendar_service
        .delete_event(
            tenant_id,
            other.id,
            Uuid::parse_str(foreign_event_id).unwrap(),
        )
        .await
        .expect("delete foreign user's event");

    cleanup_tenant(&state.db_pool, tenant_id).await;
    cleanup_tenant(&state.db_pool, foreign_tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn create_with_null_timezone_is_rejected_400() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_null_timezone", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    // The stale-bundle payload that produced the user's "JSON error".
    let mut payload = minimal_ui_event_body();
    payload["timezone"] = Value::Null;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "Invalid JSON payload");

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn calendar_disabled_returns_403() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_disabled", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, false).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/sources")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "Calendar module is disabled");

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn event_crud_round_trip() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_crud", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    // Create.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(create_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let event_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    assert_eq!(body["title"], "Sprint review");
    assert_eq!(body["source_kind"], "internal");
    assert_eq!(body["read_only"], false);

    // The internal source was created lazily.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/sources")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    let sources = body["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["kind"], "internal");

    // Range list contains the event.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["id"], event_id.to_string());

    // Single get.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}"))
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["description"], "Weekly sync");

    // Partial update.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}"))
                .method("PATCH")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"title": "Renamed review"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["title"], "Renamed review");

    // Delete (idempotent).
    for _ in 0..2 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/calendar/events/{event_id}"))
                    .method("DELETE")
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, body) = response_json(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["ok"], true);
    }

    // The event is gone from range lists.
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["events"].as_array().unwrap().len(), 0);

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn calendar_event_opens_persistent_meeting_and_denies_other_tenant() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let foreign_tenant_id = create_test_tenant(&state.db_pool).await;
    let owner = create_test_user(&state, "calendar_meeting_owner", tenant_id).await;
    let foreign = create_test_user(&state, "calendar_meeting_foreign", foreign_tenant_id).await;
    configure_calendar(&state, tenant_id, owner.id, true).await;
    configure_calendar(&state, foreign_tenant_id, foreign.id, true).await;
    let owner_token = create_auth_token(&state, owner.id, tenant_id);
    let foreign_token = create_auth_token(&state, foreign.id, foreign_tenant_id);
    let app = rustshare_server::routes::calendar_routes()
        .merge(rustshare_server::routes::meeting_routes())
        .with_state(state.clone())
        .layer(axum::middleware::from_fn_with_state(
            rustshare_server::middleware::BrowserPolicy::new("false", None, "http://localhost", "")
                .unwrap(),
            rustshare_server::middleware::security_headers_middleware,
        ));

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {owner_token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(create_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, event) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{event}");
    let event_id = event["id"].as_str().unwrap();

    let open = || {
        app.clone().oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/meeting"))
                .method("POST")
                .header("Authorization", format!("Bearer {owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    let second_state = setup_test_env().await;
    let second_app = rustshare_server::routes::calendar_routes()
        .merge(rustshare_server::routes::meeting_routes())
        .with_state(second_state);
    let second_open = || {
        second_app.clone().oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/meeting"))
                .method("POST")
                .header("Authorization", format!("Bearer {owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    let (response_a, response_b) = tokio::join!(open(), second_open());
    let (status_a, meeting_a) = response_json(response_a.unwrap()).await;
    let (status_b, meeting_b) = response_json(response_b.unwrap()).await;
    assert_eq!(status_a, StatusCode::OK, "{meeting_a}");
    assert_eq!(status_b, StatusCode::OK, "{meeting_b}");
    assert_eq!(meeting_a["id"], meeting_b["id"]);
    let meeting = meeting_a;
    assert_eq!(meeting["metadata"]["calendar_event_id"], event_id);
    assert!(meeting["path"]
        .as_str()
        .unwrap()
        .starts_with("/Workspace/Meetings/"));
    assert!(meeting["content"].as_str().unwrap().contains("Weekly sync"));

    let meeting_id = meeting["id"].as_str().unwrap();
    assert_eq!(
        meeting_modified_event_count(&state.db_pool, meeting_id.parse().unwrap()).await,
        1
    );
    let association_count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM calendar_event_meeting_links
          WHERE tenant_id = $1 AND owner_id = $2 AND event_id = $3 AND meeting_folder_id = $4 AND state = 'ready'",
    )
    .bind(tenant_id)
    .bind(owner.id)
    .bind(Uuid::parse_str(event_id).unwrap())
    .bind(Uuid::parse_str(meeting_id).unwrap())
    .fetch_one(&state.db_pool)
    .await
    .expect("one ready canonical event association");
    assert_eq!(association_count, 1);

    let response = open().await.unwrap();
    let (status, reopened) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reopened["id"], meeting_id);
    assert_eq!(
        meeting_modified_event_count(&state.db_pool, meeting_id.parse().unwrap()).await,
        1
    );

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/meetings/{meeting_id}/duplicate"))
                .method("POST")
                .header("Authorization", format!("Bearer {owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, copied) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{copied}");
    assert!(copied["metadata"]["calendar_event_id"].is_null());
    assert_eq!(copied["metadata"]["copied_from_meeting_id"], meeting_id);
    assert_eq!(
        meeting_modified_event_count(
            &state.db_pool,
            copied["id"].as_str().unwrap().parse().unwrap()
        )
        .await,
        1
    );
    let response = open().await.unwrap();
    let (status, still_canonical) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(still_canonical["id"], meeting_id);
    assert_eq!(
        meeting_modified_event_count(&state.db_pool, meeting_id.parse().unwrap()).await,
        1
    );

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/meetings/{meeting_id}"))
                .method("PUT")
                .header("Authorization", format!("Bearer {owner_token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"content": "Edited minutes"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, edited) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(edited["metadata"]["calendar_event_id"], event_id);
    assert_eq!(edited["content"], "Edited minutes");
    assert_eq!(
        meeting_modified_event_count(&state.db_pool, meeting_id.parse().unwrap()).await,
        2
    );

    let restarted_state = setup_test_env().await;
    let restarted_token = create_auth_token(&restarted_state, owner.id, tenant_id);
    let restarted_app = rustshare_server::routes::calendar_routes()
        .merge(rustshare_server::routes::meeting_routes())
        .with_state(restarted_state)
        .layer(axum::middleware::from_fn_with_state(
            rustshare_server::middleware::BrowserPolicy::new("false", None, "http://localhost", "")
                .unwrap(),
            rustshare_server::middleware::security_headers_middleware,
        ));
    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/meetings/{meeting_id}"))
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, restored) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(restored["content"], "Edited minutes");
    assert_eq!(restored["metadata"]["calendar_event_id"], event_id);
    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/meeting"))
                .method("POST")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, reopened_after_restart) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reopened_after_restart["id"], meeting_id);
    assert_eq!(
        meeting_modified_event_count(&state.db_pool, meeting_id.parse().unwrap()).await,
        2
    );
    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/meetings?per_page=100")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, history) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert!(history
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == meeting_id));

    state
        .calendar_service
        .delete_event(tenant_id, owner.id, Uuid::parse_str(event_id).unwrap())
        .await
        .expect("delete linked calendar event");
    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/meetings/{meeting_id}"))
                .method("PUT")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({"content": "Edited after event deletion"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, updated_after_event_deletion) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert!(updated_after_event_deletion["metadata"]["calendar_event_id"].is_null());

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/meeting"))
                .method("POST")
                .header("Authorization", format!("Bearer {foreign_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    sqlx::query(
        "UPDATE users SET credentials_revoked_at = now() + interval '1 second' WHERE id = $1",
    )
    .bind(owner.id)
    .execute(&state.db_pool)
    .await
    .expect("revoke the owner's credentials");
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/meeting"))
                .method("POST")
                .header("Authorization", format!("Bearer {owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");

    sqlx::query("DELETE FROM file_versions WHERE created_by = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting file versions");
    sqlx::query("DELETE FROM files WHERE owner_id = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting files");
    sqlx::query("DELETE FROM folders WHERE owner_id = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting folders");
    cleanup_tenant(&state.db_pool, tenant_id).await;
    cleanup_tenant(&state.db_pool, foreign_tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn calendar_event_opener_adopts_existing_sidecar_link() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let owner = create_test_user(&state, "calendar_meeting_legacy", tenant_id).await;
    configure_calendar(&state, tenant_id, owner.id, true).await;
    let token = create_auth_token(&state, owner.id, tenant_id);
    let event = state
        .calendar_service
        .create_event(
            tenant_id,
            owner.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "Legacy linked meeting".into(),
                description: None,
                location: None,
                starts_at: "2026-10-05T14:00:00Z".parse().unwrap(),
                ends_at: "2026-10-05T15:00:00Z".parse().unwrap(),
                all_day: false,
                timezone: "UTC".into(),
                rrule: None,
            },
        )
        .await
        .expect("create calendar event");
    let legacy = state
        .meeting_service
        .create_meeting(
            owner.id,
            tenant_id,
            "Legacy linked meeting".into(),
            "General".into(),
            event.starts_at,
            "# Legacy linked meeting\n\nMinutes\n".into(),
        )
        .await
        .expect("create pre-existing meeting note");
    let mut metadata = legacy.metadata.clone();
    metadata.calendar_event_id = Some(event.id);
    state
        .file_service
        .upload_file(
            owner.id,
            ".rustshare.json".into(),
            Some(legacy.id),
            bytes::Bytes::from(serde_json::to_vec(&metadata).unwrap()),
            "application/json".into(),
            tenant_id,
        )
        .await
        .expect("write legacy calendar link to sidecar");

    let mut copied_metadata = rustshare_server::services::meeting_service::MeetingMetadata::new(
        "A copied legacy meeting",
        "General",
        event.starts_at,
    );
    copied_metadata.calendar_event_id = Some(event.id);
    let legacy_copy = state
        .meeting_service
        .create_meeting(
            owner.id,
            tenant_id,
            copied_metadata.title.clone(),
            "General".into(),
            event.starts_at,
            "# Copied legacy meeting\n\nCopied minutes\n".into(),
        )
        .await
        .expect("create old-style copied meeting note");
    state
        .file_service
        .upload_file(
            owner.id,
            ".rustshare.json".into(),
            Some(legacy_copy.id),
            bytes::Bytes::from(serde_json::to_vec(&copied_metadata).unwrap()),
            "application/json".into(),
            tenant_id,
        )
        .await
        .expect("write stale calendar link to copied note");

    let app = rustshare_server::routes::calendar_routes()
        .merge(rustshare_server::routes::meeting_routes())
        .with_state(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{}/meeting", event.id))
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, opened) = response_json(response).await;
    let link_state: String = sqlx::query_scalar(
        "SELECT state FROM calendar_event_meeting_links
          WHERE tenant_id = $1 AND owner_id = $2 AND event_id = $3 AND meeting_folder_id = $4",
    )
    .bind(tenant_id)
    .bind(owner.id)
    .bind(event.id)
    .bind(legacy.id)
    .fetch_one(&state.db_pool)
    .await
    .expect("adopt sidecar into durable association");
    let emitted = meeting_modified_event_count(&state.db_pool, legacy.id).await;

    sqlx::query("DELETE FROM file_versions WHERE created_by = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting file versions");
    sqlx::query("DELETE FROM files WHERE owner_id = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting files");
    sqlx::query("DELETE FROM folders WHERE owner_id = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting folders");
    cleanup_tenant(&state.db_pool, tenant_id).await;

    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["id"], legacy.id.to_string());
    assert!(legacy_copy.path < legacy.path);
    assert_eq!(
        opened["metadata"]["calendar_event_id"],
        event.id.to_string()
    );
    assert_eq!(link_state, "ready");
    assert_eq!(
        emitted, 0,
        "adopting an existing note is not a modification"
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn calendar_event_open_returns_retryable_status_while_legacy_scan_is_active() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let owner = create_test_user(&state, "calendar_meeting_scan_busy", tenant_id).await;
    configure_calendar(&state, tenant_id, owner.id, true).await;
    let token = create_auth_token(&state, owner.id, tenant_id);
    let event = state
        .calendar_service
        .create_event(
            tenant_id,
            owner.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "Wait for old-link scan".into(),
                description: None,
                location: None,
                starts_at: "2026-10-05T14:00:00Z".parse().unwrap(),
                ends_at: "2026-10-05T15:00:00Z".parse().unwrap(),
                all_day: false,
                timezone: "UTC".into(),
                rrule: None,
            },
        )
        .await
        .expect("create calendar event");
    sqlx::query(
        "INSERT INTO calendar_event_meeting_legacy_scans
            (tenant_id, owner_id, lease_token, lease_expires_at)
         VALUES ($1, $2, $3, now() + interval '5 minutes')",
    )
    .bind(tenant_id)
    .bind(owner.id)
    .bind(Uuid::new_v4())
    .execute(&state.db_pool)
    .await
    .expect("simulate an active legacy sidecar scan");

    let app = rustshare_server::routes::calendar_routes()
        .merge(rustshare_server::routes::meeting_routes())
        .with_state(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{}/meeting", event.id))
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    let associations: i64 =
        sqlx::query_scalar("SELECT count(*) FROM calendar_event_meeting_links WHERE event_id = $1")
            .bind(event.id)
            .fetch_one(&state.db_pool)
            .await
            .expect("check no competing canonical was reserved");

    cleanup_tenant(&state.db_pool, tenant_id).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(associations, 0);
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn calendar_meeting_upload_failure_recovers_reserved_note_after_restart() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let owner = create_test_user(&state, "calendar_meeting_rollback", tenant_id).await;
    configure_calendar(&state, tenant_id, owner.id, true).await;
    let token = create_auth_token(&state, owner.id, tenant_id);
    let app = rustshare_server::routes::calendar_routes()
        .merge(rustshare_server::routes::meeting_routes())
        .with_state(state.clone())
        .layer(axum::middleware::from_fn_with_state(
            rustshare_server::middleware::BrowserPolicy::new("false", None, "http://localhost", "")
                .unwrap(),
            rustshare_server::middleware::security_headers_middleware,
        ));

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(create_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, canonical_event) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{canonical_event}");
    let canonical_event_id = canonical_event["id"].as_str().unwrap();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/calendar/events/{canonical_event_id}/meeting"
                ))
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, canonical) = response_json(response).await;
    assert_eq!(status, StatusCode::OK, "{canonical}");
    let canonical_id = canonical["id"].as_str().unwrap().to_string();

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(create_event_body().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, event) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{event}");
    let event_id = event["id"].as_str().unwrap();

    sqlx::query(
        "CREATE FUNCTION p4_fail_meeting_sidecar() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF NEW.name = '.rustshare.json' THEN
                 RAISE EXCEPTION 'forced meeting sidecar failure';
             END IF;
             RETURN NEW;
         END $$",
    )
    .execute(&state.db_pool)
    .await
    .expect("install sidecar upload failure trigger");
    sqlx::query(
        "CREATE TRIGGER p4_fail_meeting_sidecar BEFORE INSERT ON files
         FOR EACH ROW EXECUTE FUNCTION p4_fail_meeting_sidecar()",
    )
    .execute(&state.db_pool)
    .await
    .expect("install sidecar upload failure trigger");

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/meeting"))
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (failure_status, failure_body) = response_json(response).await;

    sqlx::query("DROP TRIGGER p4_fail_meeting_sidecar ON files")
        .execute(&state.db_pool)
        .await
        .expect("remove sidecar upload failure trigger");
    sqlx::query("DROP FUNCTION p4_fail_meeting_sidecar()")
        .execute(&state.db_pool)
        .await
        .expect("remove sidecar upload failure function");

    let reserved_folder_id: Uuid = sqlx::query_scalar(
        "SELECT meeting_folder_id FROM calendar_event_meeting_links
          WHERE tenant_id = $1 AND owner_id = $2 AND event_id = $3 AND state = 'creating'",
    )
    .bind(tenant_id)
    .bind(owner.id)
    .bind(Uuid::parse_str(event_id).unwrap())
    .fetch_one(&state.db_pool)
    .await
    .expect("incomplete meeting reservation remains recoverable");
    sqlx::query(
        "UPDATE calendar_event_meeting_links
            SET lease_expires_at = now() - interval '1 second'
          WHERE tenant_id = $1 AND owner_id = $2 AND event_id = $3 AND meeting_folder_id = $4",
    )
    .bind(tenant_id)
    .bind(owner.id)
    .bind(Uuid::parse_str(event_id).unwrap())
    .bind(reserved_folder_id)
    .execute(&state.db_pool)
    .await
    .expect("simulate an interrupted server's expired lease");

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/meetings?per_page=100")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (before_recovery_status, before_recovery_history) = response_json(response).await;
    assert_eq!(before_recovery_status, StatusCode::OK);
    assert!(before_recovery_history
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == canonical_id));

    let restarted_state = setup_test_env().await;
    let restarted_token = create_auth_token(&restarted_state, owner.id, tenant_id);
    let restarted_app = rustshare_server::routes::calendar_routes()
        .merge(rustshare_server::routes::meeting_routes())
        .with_state(restarted_state);
    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}/meeting"))
                .method("POST")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (recovery_status, recovered) = response_json(response).await;
    let recovered_id = recovered["id"].as_str().unwrap_or_default().to_string();
    let emitted_events = meeting_modified_event_count(&state.db_pool, reserved_folder_id).await;

    let response = restarted_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/meetings?per_page=100")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (history_status, history) = response_json(response).await;

    let response = restarted_app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/calendar/events/{canonical_event_id}/meeting"
                ))
                .method("POST")
                .header("Authorization", format!("Bearer {restarted_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (canonical_status, still_canonical) = response_json(response).await;

    sqlx::query("DELETE FROM file_versions WHERE created_by = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting file versions");
    sqlx::query("DELETE FROM files WHERE owner_id = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting files");
    sqlx::query("DELETE FROM folders WHERE owner_id = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("clean up meeting folders");
    cleanup_tenant(&state.db_pool, tenant_id).await;

    assert_eq!(
        failure_status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{failure_body}"
    );
    assert_eq!(before_recovery_status, StatusCode::OK);
    assert!(before_recovery_history
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["id"] == canonical_id));
    assert_eq!(recovery_status, StatusCode::OK, "{recovered}");
    assert_eq!(recovered_id, reserved_folder_id.to_string());
    assert_eq!(emitted_events, 1);
    assert_eq!(history_status, StatusCode::OK, "{history}");
    assert_eq!(history.as_array().unwrap().len(), 2, "{history}");
    assert_eq!(canonical_status, StatusCode::OK, "{still_canonical}");
    assert_eq!(still_canonical["id"], canonical_id);
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn foreign_event_id_returns_404() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user_a = create_test_user(&state, "calendar_owner_a", tenant_id).await;
    let user_b = create_test_user(&state, "calendar_owner_b", tenant_id).await;
    configure_calendar(&state, tenant_id, user_a.id, true).await;
    configure_calendar(&state, tenant_id, user_b.id, true).await;

    let event = state
        .calendar_service
        .create_event(
            tenant_id,
            user_a.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "Private".to_string(),
                description: None,
                location: None,
                starts_at: "2026-10-05T14:00:00Z"
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .unwrap(),
                ends_at: "2026-10-05T15:00:00Z"
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .unwrap(),
                all_day: false,
                timezone: "UTC".to_string(),
                rrule: None,
            },
        )
        .await
        .expect("create event");

    let token_b = create_auth_token(&state, user_b.id, tenant_id);
    let app = build_app(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{}", event.id))
                .header("Authorization", format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn single_event_export_requires_enabled_calendar_and_event_ownership() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let owner = create_test_user(&state, "calendar_export_owner", tenant_id).await;
    let other = create_test_user(&state, "calendar_export_other", tenant_id).await;
    configure_calendar(&state, tenant_id, owner.id, true).await;
    configure_calendar(&state, tenant_id, other.id, true).await;
    let owner_token = create_auth_token(&state, owner.id, tenant_id);

    let event = state
        .calendar_service
        .create_event(
            tenant_id,
            owner.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "Export me".to_string(),
                description: None,
                location: None,
                starts_at: "2026-10-05T14:00:00Z"
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .unwrap(),
                ends_at: "2026-10-05T15:00:00Z"
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .unwrap(),
                all_day: false,
                timezone: "Europe/Berlin".to_string(),
                rrule: None,
            },
        )
        .await
        .expect("create event");

    let uri = format!("/api/v1/calendar/events/{}/export", event.id);
    let app = build_app(state.clone());
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header("Authorization", format!("Bearer {owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-type"],
        "text/calendar; charset=utf-8"
    );
    assert_eq!(
        response.headers()["content-disposition"],
        format!("attachment; filename=\"{}.ics\"", event.id)
    );
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("read exported calendar");
    let body = String::from_utf8(body.to_vec()).expect("calendar is UTF-8");
    assert!(body.contains("BEGIN:VCALENDAR\r\n"));
    assert!(body.contains("SUMMARY:Export me\r\n"));

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header(
                    "Authorization",
                    format!("Bearer {}", create_auth_token(&state, other.id, tenant_id)),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    state
        .application_service
        .disable_application("io.elembra.calendar", owner.id, tenant_id)
        .await
        .expect("disable Calendar");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header("Authorization", format!("Bearer {owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    state
        .application_service
        .enable_application("io.elembra.calendar", owner.id, tenant_id)
        .await
        .expect("re-enable Calendar for the account-level check");
    sqlx::query("UPDATE users SET disabled_at = NOW() WHERE id = $1")
        .bind(owner.id)
        .execute(&state.db_pool)
        .await
        .expect("disable event owner");
    let response = app
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header("Authorization", format!("Bearer {owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn range_window_over_366_days_returns_400() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_window", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-01-01T00:00:00Z&to=2027-02-05T00:00:00Z")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn invalid_rrule_returns_400() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_rrule", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    let mut body = create_event_body();
    body["rrule"] = json!("FREQ=NOT_A_FREQUENCY");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A valid RRULE is accepted.
    let mut body = create_event_body();
    body["rrule"] = json!("FREQ=WEEKLY;BYDAY=MO");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED);

    // And it expands within a range window.
    let event_id = body["id"].as_str().unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().unwrap();
    assert!(events.iter().all(|event| event["id"] == event_id));
    assert!(events
        .iter()
        .any(|event| event["instance_start"].is_string()));
    assert!(events.len() > 1, "weekly master should expand in-window");

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn repeated_source_id_query_params_parse() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_src_filter", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;

    let internal = state
        .calendar_service
        .ensure_internal_source(tenant_id, user.id)
        .await
        .expect("internal source");
    let imported = state
        .calendar_service
        .create_source(
            tenant_id,
            user.id,
            rustshare_core::domain::CalendarSourceKind::IcalImport,
            "Imported".to_string(),
        )
        .await
        .expect("ical source");

    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z&source_id={}&source_id={}",
                    internal.id, imported.id
                ))
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn patch_on_read_only_mirror_event_returns_409() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_mirror", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;

    // Mirror fixtures: a Google source with one read-only mirrored event,
    // inserted the way the sync worker (Tasks 4/5) will.
    let source_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO calendar_sources
            (id, tenant_id, owner_id, kind, display_name, external_account, external_calendar_id, status)
         VALUES ($1, $2, $3, 'google', 'Work Google', 'user@example.com', 'primary', 'healthy')",
    )
    .bind(source_id)
    .bind(tenant_id)
    .bind(user.id)
    .execute(&state.db_pool)
    .await
    .expect("insert google source");
    let event_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO calendar_events
            (id, tenant_id, owner_id, source_id, external_uid, title, starts_at, ends_at,
             timezone, status, read_only)
         VALUES ($1, $2, $3, $4, 'ext-1', 'Mirrored standup', '2026-10-05T09:00:00Z',
                 '2026-10-05T09:30:00Z', 'UTC', 'confirmed', true)",
    )
    .bind(event_id)
    .bind(tenant_id)
    .bind(user.id)
    .bind(source_id)
    .execute(&state.db_pool)
    .await
    .expect("insert mirrored event");

    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}"))
                .method("PATCH")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"title": "Nope"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "Event is synchronized read-only from an external source"
    );

    // DELETE on the mirror is likewise rejected.
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}"))
                .method("DELETE")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::CONFLICT);

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

/// Latest outbox envelope of a calendar event type for the tenant.
async fn latest_calendar_outbox_event(
    pool: &PgPool,
    tenant_id: Uuid,
    event_type: &str,
) -> Option<Value> {
    sqlx::query_scalar::<_, Value>(
        "SELECT event_json FROM integration_outbox \
         WHERE tenant_id = $1 AND event_type = $2 \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(tenant_id)
    .bind(event_type)
    .fetch_optional(pool)
    .await
    .expect("query integration_outbox")
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn internal_event_mutations_publish_minimal_outbox_envelopes() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_outbox", tenant_id).await;

    let created = state
        .calendar_service
        .create_event(
            tenant_id,
            user.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "Secret standup".to_string(),
                description: Some("classified agenda".to_string()),
                location: Some("Room 42".to_string()),
                starts_at: "2026-10-05T14:00:00Z".parse().unwrap(),
                ends_at: "2026-10-05T15:00:00Z".parse().unwrap(),
                all_day: false,
                timezone: "Europe/Berlin".to_string(),
                rrule: None,
            },
        )
        .await
        .expect("create event");

    let envelope = latest_calendar_outbox_event(
        &state.db_pool,
        tenant_id,
        "io.elembra.calendar.event.created.v1",
    )
    .await
    .expect("created envelope published");
    assert_eq!(envelope["source"], "elembra://io.elembra.calendar");
    assert_eq!(envelope["elembraTenant"], tenant_id.to_string());
    assert_eq!(envelope["data"]["event_id"], created.id.to_string());
    assert_eq!(envelope["elembraResource"]["resourceType"], "event");
    // Minimum-safe-data: titles/descriptions/locations never leak into events.
    for forbidden in ["title", "description", "location"] {
        assert!(
            envelope["data"].get(forbidden).is_none(),
            "data must not carry `{forbidden}`"
        );
    }

    let updated = state
        .calendar_service
        .update_event(
            tenant_id,
            user.id,
            created.id,
            rustshare_server::services::calendar_service::CalendarEventPatch {
                title: Some("Renamed secret".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("update event");
    let envelope = latest_calendar_outbox_event(
        &state.db_pool,
        tenant_id,
        "io.elembra.calendar.event.updated.v1",
    )
    .await
    .expect("updated envelope published");
    assert_eq!(envelope["data"]["event_id"], updated.id.to_string());
    assert!(envelope["data"].get("title").is_none());

    state
        .calendar_service
        .delete_event(tenant_id, user.id, created.id)
        .await
        .expect("delete event");
    let envelope = latest_calendar_outbox_event(
        &state.db_pool,
        tenant_id,
        "io.elembra.calendar.event.deleted.v1",
    )
    .await
    .expect("deleted envelope published");
    assert_eq!(envelope["data"]["event_id"], created.id.to_string());

    cleanup_outbox(&state.db_pool, tenant_id).await;
    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn outbox_publish_rolls_back_with_source_transaction() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_outbox_rollback", tenant_id).await;

    let source = state
        .calendar_service
        .ensure_internal_source(tenant_id, user.id)
        .await
        .expect("internal source");
    let now = chrono::Utc::now();
    let event = rustshare_core::domain::CalendarEvent {
        id: Uuid::new_v4(),
        tenant_id,
        owner_id: user.id,
        source_id: source.id,
        external_uid: None,
        external_etag: None,
        recurrence_id: None,
        title: "Rollback probe".to_string(),
        description: None,
        location: None,
        starts_at: now + chrono::Duration::days(1),
        ends_at: now + chrono::Duration::days(1) + chrono::Duration::hours(1),
        all_day: false,
        original_date: None,
        timezone: "UTC".to_string(),
        rrule: None,
        status: "confirmed".to_string(),
        read_only: false,
        raw: None,
        deleted_at: None,
        created_at: now,
        updated_at: now,
    };
    let envelope = rustshare_server::services::calendar_service::build_event_envelope(
        tenant_id,
        user.id,
        &event,
        "io.elembra.calendar.event.created.v1",
    )
    .expect("envelope builds");

    // The mutation and the outbox insert commit or vanish together.
    let mut tx = state.db_pool.begin().await.expect("begin tx");
    state
        .metadata_store
        .create_calendar_event_in_tx(&mut tx, &event)
        .await
        .expect("insert event in tx");
    state
        .outbox_store
        .insert_in_tx(&mut tx, &envelope)
        .await
        .expect("insert outbox in tx");
    tx.rollback().await.expect("rollback");

    let event_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calendar_events WHERE id = $1")
        .bind(event.id)
        .fetch_one(&state.db_pool)
        .await
        .expect("count events");
    assert_eq!(
        event_rows, 0,
        "rolled-back mutation must leave no event row"
    );
    let outbox_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM integration_outbox WHERE event_id = $1")
            .bind(envelope.id)
            .fetch_one(&state.db_pool)
            .await
            .expect("count outbox rows");
    assert_eq!(
        outbox_rows, 0,
        "rolled-back mutation must leave no outbox row"
    );

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

// ---------------------------------------------------------------------------
// B1: override suppression for recurring external events
// ---------------------------------------------------------------------------

async fn insert_google_source(pool: &PgPool, tenant_id: Uuid, owner_id: Uuid) -> Uuid {
    insert_google_source_with_account(pool, tenant_id, owner_id, "u@example.com").await
}

async fn insert_google_source_with_account(
    pool: &PgPool,
    tenant_id: Uuid,
    owner_id: Uuid,
    account: &str,
) -> Uuid {
    let source_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO calendar_sources
            (id, tenant_id, owner_id, kind, display_name, external_account, external_calendar_id, status)
         VALUES ($1, $2, $3, 'google', 'Test Google', $4, 'primary', 'healthy')",
    )
    .bind(source_id)
    .bind(tenant_id)
    .bind(owner_id)
    .bind(account)
    .execute(pool)
    .await
    .expect("insert google source");
    source_id
}

#[allow(clippy::too_many_arguments)]
async fn insert_mirrored_event(
    pool: &PgPool,
    tenant_id: Uuid,
    owner_id: Uuid,
    source_id: Uuid,
    external_uid: &str,
    recurrence_id: Option<&str>,
    title: &str,
    starts_at: &str,
    ends_at: &str,
    status: &str,
    rrule: Option<&str>,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO calendar_events
            (id, tenant_id, owner_id, source_id, external_uid, recurrence_id, title,
             starts_at, ends_at, timezone, rrule, status, read_only)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'UTC', $10, $11, true)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(owner_id)
    .bind(source_id)
    .bind(external_uid)
    .bind(recurrence_id)
    .bind(title)
    .bind(starts_at.parse::<DateTime<Utc>>().unwrap())
    .bind(ends_at.parse::<DateTime<Utc>>().unwrap())
    .bind(rrule)
    .bind(status)
    .execute(pool)
    .await
    .expect("insert mirrored event");
    id
}

/// A cancelled override of a recurring master must not be regenerated as a
/// phantom occurrence: with `include_cancelled=false` the cancelled slot is
/// absent, and with `include_cancelled=true` it renders as a cancelled row.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn cancelled_recurring_override_suppresses_phantom_occurrence() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_override_cancelled", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;

    let source_id = insert_google_source(&state.db_pool, tenant_id, user.id).await;
    insert_mirrored_event(
        &state.db_pool,
        tenant_id,
        user.id,
        source_id,
        "series-1",
        None,
        "Weekly series",
        "2026-10-05T14:00:00Z",
        "2026-10-05T15:00:00Z",
        "confirmed",
        Some("FREQ=WEEKLY;COUNT=3"),
    )
    .await;
    // The cancelled occurrence is stored with its ORIGINAL slot as
    // recurrence_id (the master's start), but may be excluded by status.
    insert_mirrored_event(
        &state.db_pool,
        tenant_id,
        user.id,
        source_id,
        "series-1",
        Some("2026-10-12T14:00:00Z"),
        "Weekly series",
        "2026-10-12T14:00:00Z",
        "2026-10-12T15:00:00Z",
        "cancelled",
        None,
    )
    .await;

    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    // include_cancelled=false: master expands to 10-05 and 10-19 only.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().unwrap();
    let starts: Vec<&str> = events
        .iter()
        .map(|event| event["instance_start"].as_str().unwrap())
        .collect();
    assert_eq!(starts, vec!["2026-10-05T14:00:00Z", "2026-10-19T14:00:00Z"]);
    assert!(
        !events
            .iter()
            .any(|event| event["starts_at"] == "2026-10-12T14:00:00Z"),
        "cancelled occurrence must not reappear as a phantom"
    );

    // include_cancelled=true: the cancelled override renders as its own row.
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z&include_cancelled=true")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().unwrap();
    let cancelled = events
        .iter()
        .filter(|event| event["status"] == "cancelled")
        .collect::<Vec<_>>();
    assert_eq!(cancelled.len(), 1, "cancelled override must be listed");
    assert_eq!(cancelled[0]["starts_at"], "2026-10-12T14:00:00Z");
    // The master still expands to the two non-overridden occurrences.
    let instance_starts: Vec<&str> = events
        .iter()
        .filter_map(|event| event["instance_start"].as_str())
        .collect();
    assert_eq!(
        instance_starts,
        vec!["2026-10-05T14:00:00Z", "2026-10-19T14:00:00Z"]
    );

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

/// A moved override whose new time falls outside the requested window must
/// still suppress the master's original slot (which is inside the window).
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn moved_recurring_override_outside_window_suppresses_original_slot() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_override_moved", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;

    let source_id = insert_google_source(&state.db_pool, tenant_id, user.id).await;
    insert_mirrored_event(
        &state.db_pool,
        tenant_id,
        user.id,
        source_id,
        "series-2",
        None,
        "Moved series",
        "2026-10-05T14:00:00Z",
        "2026-10-05T15:00:00Z",
        "confirmed",
        Some("FREQ=WEEKLY;COUNT=2"),
    )
    .await;
    // The 10-12 instance was moved to 11-20, outside the October window.
    insert_mirrored_event(
        &state.db_pool,
        tenant_id,
        user.id,
        source_id,
        "series-2",
        Some("2026-10-12T14:00:00Z"),
        "Moved series",
        "2026-11-20T09:00:00Z",
        "2026-11-20T10:00:00Z",
        "confirmed",
        None,
    )
    .await;

    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().unwrap();
    assert_eq!(events.len(), 1, "only the 10-05 occurrence should render");
    assert_eq!(events[0]["instance_start"], "2026-10-05T14:00:00Z");
    assert!(
        !events
            .iter()
            .any(|event| event["starts_at"] == "2026-10-12T14:00:00Z"
                || event["instance_start"] == "2026-10-12T14:00:00Z"),
        "the moved slot must not appear at its original time"
    );

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

/// Override suppression is keyed by `(source_id, external_uid)`: two sources
/// exposing the same external UID must not let one source's override suppress
/// the other source's legitimate occurrence.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn override_in_one_source_does_not_suppress_other_source_with_same_uid() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_override_cross_source", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;

    let source_a = insert_google_source(&state.db_pool, tenant_id, user.id).await;
    let source_b =
        insert_google_source_with_account(&state.db_pool, tenant_id, user.id, "other@example.com")
            .await;

    // Both sources expose a recurring series under the SAME external UID.
    for source_id in [source_a, source_b] {
        insert_mirrored_event(
            &state.db_pool,
            tenant_id,
            user.id,
            source_id,
            "shared-uid",
            None,
            "Shared series",
            "2026-10-05T14:00:00Z",
            "2026-10-05T15:00:00Z",
            "confirmed",
            Some("FREQ=WEEKLY;COUNT=2"),
        )
        .await;
    }
    // Source A cancels its 10-12 instance.
    insert_mirrored_event(
        &state.db_pool,
        tenant_id,
        user.id,
        source_a,
        "shared-uid",
        Some("2026-10-12T14:00:00Z"),
        "Shared series",
        "2026-10-12T14:00:00Z",
        "2026-10-12T15:00:00Z",
        "cancelled",
        None,
    )
    .await;

    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().unwrap();

    let source_b_starts: Vec<&str> = events
        .iter()
        .filter(|event| event["source_id"] == source_b.to_string())
        .map(|event| event["instance_start"].as_str().unwrap())
        .collect();
    assert_eq!(
        source_b_starts,
        vec!["2026-10-05T14:00:00Z", "2026-10-12T14:00:00Z"],
        "source B's 10-12 occurrence must survive source A's override"
    );
    let source_a_starts: Vec<&str> = events
        .iter()
        .filter(|event| event["source_id"] == source_a.to_string())
        .map(|event| event["instance_start"].as_str().unwrap())
        .collect();
    assert_eq!(source_a_starts, vec!["2026-10-05T14:00:00Z"]);

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

// ---------------------------------------------------------------------------
// B3: empty string clears optional PATCH fields
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn patch_empty_string_clears_optional_fields() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_clear_fields", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    // Create treats an empty string as "no value".
    let mut create_body = create_event_body();
    create_body["description"] = json!("");
    create_body["location"] = json!("");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(create_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(body["description"].is_null());
    assert!(body["location"].is_null());
    let event_id = body["id"].as_str().unwrap().to_string();

    // Set recurrence + fields, then clear them via empty strings.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}"))
                .method("PATCH")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({"description": "note", "location": "Room 7", "rrule": "FREQ=WEEKLY;COUNT=2"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["description"], "note");
    assert_eq!(body["rrule"], "FREQ=WEEKLY;COUNT=2");

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}"))
                .method("PATCH")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({"description": "", "location": "", "rrule": ""}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["description"].is_null(), "empty string must clear");
    assert!(body["location"].is_null(), "empty string must clear");
    assert!(body["rrule"].is_null(), "empty string must stop recurrence");

    // A null value leaves the field unchanged.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{event_id}"))
                .method("PATCH")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({"description": null, "title": "Renamed"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["title"], "Renamed");
    assert!(body["description"].is_null());

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

// ---------------------------------------------------------------------------
// B4: concurrent soft-delete during update must not publish updated.v1
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn update_on_soft_deleted_event_returns_404_and_publishes_nothing() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_update_race", tenant_id).await;

    let created = state
        .calendar_service
        .create_event(
            tenant_id,
            user.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "Race".to_string(),
                description: None,
                location: None,
                starts_at: "2026-10-05T14:00:00Z".parse().unwrap(),
                ends_at: "2026-10-05T15:00:00Z".parse().unwrap(),
                all_day: false,
                timezone: "UTC".to_string(),
                rrule: None,
            },
        )
        .await
        .expect("create event");

    // Simulate the row being soft-deleted between the read and the write.
    sqlx::query("UPDATE calendar_events SET deleted_at = NOW() WHERE id = $1")
        .bind(created.id)
        .execute(&state.db_pool)
        .await
        .expect("soft delete row");

    let err = state
        .calendar_service
        .update_event(
            tenant_id,
            user.id,
            created.id,
            rustshare_server::services::calendar_service::CalendarEventPatch {
                title: Some("Renamed".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect_err("update of a soft-deleted row must fail");
    assert!(matches!(err, CalendarError::NotFound(_)), "got {err:?}");

    let updated_envelopes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM integration_outbox \
         WHERE tenant_id = $1 AND event_type = 'io.elembra.calendar.event.updated.v1'",
    )
    .bind(tenant_id)
    .fetch_one(&state.db_pool)
    .await
    .expect("count updated envelopes");
    assert_eq!(
        updated_envelopes, 0,
        "no updated.v1 envelope may be published for a mutation that did not land"
    );

    cleanup_outbox(&state.db_pool, tenant_id).await;
    cleanup_tenant(&state.db_pool, tenant_id).await;
}

// B4b: the non-outbox update path (the fix that returns NotFound when
// `update_calendar_event_in_tx` reports false). The existing test above
// soft-deletes before the read, so it exits at the read; a true
// read-then-delete race cannot be forced deterministically here. This test
// therefore covers both halves it can: the storage helper reports `false` for a
// soft-deleted row, and the service's read path returns NotFound (not a stale
// 200) when built WITHOUT `configure_outbox`.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn update_on_soft_deleted_event_returns_not_found_without_outbox() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_update_nooutbox", tenant_id).await;

    // Mirror the harness's service construction but deliberately skip
    // `configure_outbox`, exercising the non-outbox branch.
    let service = rustshare_server::services::calendar_service::CalendarService::new(
        state.metadata_store.clone(),
        Arc::new(state.secret_key.clone()),
    );

    let created = service
        .create_event(
            tenant_id,
            user.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "No outbox".to_string(),
                description: None,
                location: None,
                starts_at: "2026-10-05T14:00:00Z".parse().unwrap(),
                ends_at: "2026-10-05T15:00:00Z".parse().unwrap(),
                all_day: false,
                timezone: "UTC".to_string(),
                rrule: None,
            },
        )
        .await
        .expect("create event");

    sqlx::query("UPDATE calendar_events SET deleted_at = NOW() WHERE id = $1")
        .bind(created.id)
        .execute(&state.db_pool)
        .await
        .expect("soft delete row");

    // Storage helper: a soft-deleted row yields Ok(false), the signal the
    // service branch relies on.
    let mut tx = state.db_pool.begin().await.expect("begin tx");
    let updated = state
        .metadata_store
        .update_calendar_event_in_tx(&mut tx, &created)
        .await
        .expect("update in tx");
    assert!(
        !updated,
        "update_calendar_event_in_tx must report a soft-deleted row as not updated"
    );
    tx.rollback().await.expect("rollback");

    // Service without an outbox must surface NotFound, not a stale 200.
    let err = service
        .update_event(
            tenant_id,
            user.id,
            created.id,
            rustshare_server::services::calendar_service::CalendarEventPatch {
                title: Some("Renamed".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect_err("update of a soft-deleted row must be NotFound");
    assert!(matches!(err, CalendarError::NotFound(_)), "got {err:?}");

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

// ---------------------------------------------------------------------------
// B5: disconnect lease coordination
// ---------------------------------------------------------------------------

async fn insert_oauth_source_with_tokens(state: &AppState, tenant_id: Uuid, user_id: Uuid) -> Uuid {
    let refresh_enc =
        rustshare_crypto::encrypt_secret("refresh-token-value", &state.secret_key).unwrap();
    let access_enc =
        rustshare_crypto::encrypt_secret("access-token-value", &state.secret_key).unwrap();
    state
        .metadata_store
        .create_oauth_calendar_source(
            tenant_id,
            user_id,
            "google",
            "Google (disconnect@test.local)",
            "disconnect@test.local",
            "primary",
            &refresh_enc,
            &access_enc,
            Utc::now() + chrono::Duration::hours(1),
            "scope",
        )
        .await
        .expect("create oauth source")
        .id
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn disconnect_without_lease_wipes_tokens_and_parks_source() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_disconnect_ok", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let source_id = insert_oauth_source_with_tokens(&state, tenant_id, user.id).await;

    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/sources/{source_id}/disconnect"))
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);

    let reloaded = state
        .metadata_store
        .get_calendar_source(tenant_id, user.id, source_id)
        .await
        .expect("load source")
        .expect("source exists");
    assert_eq!(reloaded.status, "auth_required");
    assert!(reloaded.refresh_token_enc.is_none(), "tokens must be wiped");
    assert!(reloaded.access_token_enc.is_none(), "tokens must be wiped");

    // A parked source makes subsequent sync runs no-ops: `sync_source` returns
    // `Parked` before any provider call or token use.
    let mut client = GoogleCalendarClient::new(
        "id".to_string(),
        "secret".to_string(),
        "http://elembra.test",
    );
    client.api_base = "http://127.0.0.1:1/calendar/v3".to_string();
    let outcome = rustshare_server::services::google_calendar::sync_source(
        &state.metadata_store,
        &client,
        &state.secret_key,
        &reloaded,
        &CalendarSyncConfig {
            past_days: 90,
            future_days: 365,
        },
        "disconnect-test",
    )
    .await;
    assert!(
        matches!(outcome, SyncOutcome::Parked),
        "a parked source must no-op, got {outcome:?}"
    );

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn disconnect_while_lease_held_returns_409_and_keeps_tokens() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_disconnect_busy", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let source_id = insert_oauth_source_with_tokens(&state, tenant_id, user.id).await;

    state
        .metadata_store
        .ensure_calendar_sync_state(source_id)
        .await
        .expect("sync state");
    sqlx::query(
        "UPDATE calendar_sync_states SET locked_at = NOW(), locked_by = 'disconnect-test' \
         WHERE source_id = $1",
    )
    .bind(source_id)
    .execute(&state.db_pool)
    .await
    .expect("acquire lease");

    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/sources/{source_id}/disconnect"))
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let reloaded = state
        .metadata_store
        .get_calendar_source(tenant_id, user.id, source_id)
        .await
        .expect("load source")
        .expect("source exists");
    assert_eq!(
        reloaded.status, "healthy",
        "a rejected disconnect must not wipe"
    );
    assert!(reloaded.refresh_token_enc.is_some());
    assert!(reloaded.access_token_enc.is_some());

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

/// The lease guard lives inside the wipe itself, so a worker that claims the
/// source after the caller's pre-check cannot be overwritten: `false` is
/// returned and the tokens are left intact.
#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn wipe_tokens_is_lease_guarded() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_wipe_guard", tenant_id).await;
    let source_id = insert_oauth_source_with_tokens(&state, tenant_id, user.id).await;

    state
        .metadata_store
        .ensure_calendar_sync_state(source_id)
        .await
        .expect("sync state");
    sqlx::query(
        "UPDATE calendar_sync_states SET locked_at = NOW(), locked_by = 'wipe-guard' \
         WHERE source_id = $1",
    )
    .bind(source_id)
    .execute(&state.db_pool)
    .await
    .expect("acquire lease");

    let wiped = state
        .metadata_store
        .wipe_calendar_source_tokens(source_id, std::time::Duration::from_secs(300))
        .await
        .expect("lease-guarded wipe");
    assert!(!wiped, "a live lease must block the token wipe");

    let reloaded = state
        .metadata_store
        .get_calendar_source(tenant_id, user.id, source_id)
        .await
        .expect("load source")
        .expect("source exists");
    assert_eq!(reloaded.status, "healthy", "the wipe must not have run");
    assert!(reloaded.refresh_token_enc.is_some());
    assert!(reloaded.access_token_enc.is_some());

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

// ---------------------------------------------------------------------------
// B6 + T1: cross-tenant IDs are indistinguishable from unknown ones
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn cross_tenant_ids_are_not_visible() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_a = create_test_tenant(&state.db_pool).await;
    let tenant_b = create_test_tenant(&state.db_pool).await;
    let user_a = create_test_user(&state, "calendar_xtenant_a", tenant_a).await;
    let user_b = create_test_user(&state, "calendar_xtenant_b", tenant_b).await;
    configure_calendar(&state, tenant_a, user_a.id, true).await;
    configure_calendar(&state, tenant_b, user_b.id, true).await;

    let event_a = state
        .calendar_service
        .create_event(
            tenant_a,
            user_a.id,
            rustshare_server::services::calendar_service::NewCalendarEvent {
                title: "Tenant A private".to_string(),
                description: None,
                location: None,
                starts_at: "2026-10-05T14:00:00Z".parse().unwrap(),
                ends_at: "2026-10-05T15:00:00Z".parse().unwrap(),
                all_day: false,
                timezone: "UTC".to_string(),
                rrule: None,
            },
        )
        .await
        .expect("create event");
    let source_a = state
        .calendar_service
        .create_source(
            tenant_a,
            user_a.id,
            rustshare_core::domain::CalendarSourceKind::IcalImport,
            "Tenant A import".to_string(),
        )
        .await
        .expect("create source");
    let now = Utc::now();
    let job_a = rustshare_core::domain::CalendarImportJob {
        id: Uuid::new_v4(),
        tenant_id: tenant_a,
        owner_id: user_a.id,
        source_id: source_a.id,
        claim_token: None,
        status: "pending".to_string(),
        filename: "tenant-a.ics".to_string(),
        size_bytes: 16,
        total_events: 0,
        processed_events: 0,
        failed_events: 0,
        last_error: None,
        started_at: None,
        completed_at: None,
        deleted_at: None,
        created_at: now,
        updated_at: now,
    };
    state
        .metadata_store
        .create_calendar_import_job(&job_a, b"BEGIN:VCALENDAR", None)
        .await
        .expect("create import job");

    let token_a = create_auth_token(&state, user_a.id, tenant_a);
    let token_b = create_auth_token(&state, user_b.id, tenant_b);
    let app = build_app(state.clone());

    // The event list excludes resources owned by another tenant.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/events?from=2026-10-01T00:00:00Z&to=2026-10-31T00:00:00Z")
                .header("Authorization", format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|listed| listed["id"] == event_a.id.to_string()));

    // Tenant-B user cannot read or update tenant-A's event, source, or import job.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{}", event_a.id))
                .header("Authorization", format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "cross-tenant event must be 404"
    );

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{}", event_a.id))
                .method("PATCH")
                .header("Authorization", format!("Bearer {token_b}"))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"title": "Hijacked"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "cross-tenant event update must be 404"
    );

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/sources/{}", source_a.id))
                .method("PATCH")
                .header("Authorization", format!("Bearer {token_b}"))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"display_name": "Hijacked"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "cross-tenant source must be 404"
    );

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/import-jobs/{}", job_a.id))
                .header("Authorization", format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "cross-tenant job must be 404"
    );

    // B6: DELETE of a foreign-tenant event is indistinguishable from a random
    // ID — an idempotent success, never a 404 that would confirm existence in
    // another tenant.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{}", event_a.id))
                .method("DELETE")
                .header("Authorization", format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, _) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);

    // The foreign-tenant delete was a no-op; the owner can still read it.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/calendar/events/{}", event_a.id))
                .header("Authorization", format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = response_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["title"], "Tenant A private");

    cleanup_tenant(&state.db_pool, tenant_a).await;
    cleanup_tenant(&state.db_pool, tenant_b).await;
}

// ---------------------------------------------------------------------------
// B7: oversized multipart text field is bounded
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn oversized_source_id_multipart_field_is_rejected() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_big_field", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;
    let token = create_auth_token(&state, user.id, tenant_id);
    let app = build_app(state.clone());

    let boundary = "----rustshareTestBoundary";
    let oversized = "a".repeat(1024);
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"source_id\"\r\n\r\n\
         {oversized}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.ics\"\r\n\
         Content-Type: text/calendar\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n\
         --{boundary}--\r\n"
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendar/import")
                .method("POST")
                .header("Authorization", format!("Bearer {token}"))
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::PAYLOAD_TOO_LARGE,
        "an oversized source_id field must be rejected before parsing"
    );

    cleanup_tenant(&state.db_pool, tenant_id).await;
}

// ---------------------------------------------------------------------------
// T2: malformed provider payload fails the run safely
// ---------------------------------------------------------------------------

async fn spawn_non_json_google() -> String {
    let app = axum::Router::new().route(
        "/calendar/v3/calendars/primary/events",
        get(|| async { (StatusCode::OK, "definitely not json") }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock server");
    let addr = listener.local_addr().expect("mock addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
#[ignore = "requires DATABASE_URL and migrations applied"]
async fn malformed_provider_payload_fails_run_without_corruption() {
    let _guard = SERIAL.lock().await;
    let state = setup_test_env().await;
    let tenant_id = create_test_tenant(&state.db_pool).await;
    let user = create_test_user(&state, "calendar_bad_payload", tenant_id).await;
    configure_calendar(&state, tenant_id, user.id, true).await;

    let base = spawn_non_json_google().await;
    let secret_key = state.secret_key.clone();
    let refresh_enc = rustshare_crypto::encrypt_secret("refresh", &secret_key).unwrap();
    let access_enc = rustshare_crypto::encrypt_secret("access", &secret_key).unwrap();
    let source = state
        .metadata_store
        .create_oauth_calendar_source(
            tenant_id,
            user.id,
            "google",
            "Google (bad-payload@test.local)",
            "bad-payload@test.local",
            "primary",
            &refresh_enc,
            &access_enc,
            Utc::now() + chrono::Duration::hours(1),
            "scope",
        )
        .await
        .expect("create source");

    state
        .metadata_store
        .ensure_calendar_sync_state(source.id)
        .await
        .expect("sync state");
    sqlx::query(
        "UPDATE calendar_sync_states SET locked_at = NOW(), locked_by = 'bad-payload' \
         WHERE source_id = $1",
    )
    .bind(source.id)
    .execute(&state.db_pool)
    .await
    .expect("acquire lease");

    let mut client = GoogleCalendarClient::new(
        "id".to_string(),
        "secret".to_string(),
        "http://elembra.test",
    );
    client.api_base = format!("{base}/calendar/v3");
    client.token_url = format!("{base}/token");

    let outcome = rustshare_server::services::google_calendar::sync_source(
        &state.metadata_store,
        &client,
        &secret_key,
        &source,
        &CalendarSyncConfig {
            past_days: 90,
            future_days: 365,
        },
        "bad-payload",
    )
    .await;
    assert!(
        matches!(outcome, SyncOutcome::Failed(_)),
        "non-JSON provider body must fail the run, got {outcome:?}"
    );

    let event_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM calendar_events WHERE source_id = $1")
            .bind(source.id)
            .fetch_one(&state.db_pool)
            .await
            .expect("count events");
    assert_eq!(event_count, 0, "no events may be materialized");

    let reloaded = state
        .metadata_store
        .get_calendar_source(tenant_id, user.id, source.id)
        .await
        .expect("load source")
        .expect("source exists");
    assert_eq!(reloaded.status, "healthy");
    assert!(reloaded.refresh_token_enc.is_some());
    assert!(reloaded.access_token_enc.is_some());

    cleanup_tenant(&state.db_pool, tenant_id).await;
}
