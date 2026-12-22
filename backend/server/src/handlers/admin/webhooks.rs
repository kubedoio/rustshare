//! Admin webhook management handlers.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use hmac::{Hmac, KeyInit, Mac};
use rustshare_crypto::{decrypt_secret, encrypt_secret};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use uuid::Uuid;

use super::{admin_bad_request, admin_internal_error, admin_not_found};
use crate::{
    handlers::{AdminUser, AppError},
    services::admin_webhooks::{
        self, DeleteWebhookOutcome, NewWebhook, UpdateWebhookError, WebhookRow, WebhookUpdate,
    },
    AppState,
};

// ---------------------------------------------------------------------------
// Supported event types
// ---------------------------------------------------------------------------

const VALID_EVENTS: &[&str] = &[
    "file.uploaded",
    "file.deleted",
    "file.restored",
    "folder.created",
    "folder.deleted",
    "share.created",
    "share.revoked",
    "user.created",
    "user.disabled",
    "user.deleted",
];

// ---------------------------------------------------------------------------
// Response type
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct WebhookResponse {
    pub id: String,
    pub name: String,
    pub url: String,
    /// `"***"` when a secret is stored; `null` when none is set.
    pub secret: Option<String>,
    pub enabled: bool,
    pub events: Vec<String>,
    pub created_by: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl From<WebhookRow> for WebhookResponse {
    fn from(row: WebhookRow) -> Self {
        WebhookResponse {
            id: row.id.to_string(),
            name: row.name,
            url: row.url,
            secret: row.secret_enc.as_deref().map(|_| "***".to_string()),
            enabled: row.enabled,
            events: row.events,
            created_by: row.created_by.map(|u| u.to_string()),
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

// ---------------------------------------------------------------------------
// Request types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CreateWebhookRequest {
    pub name: String,
    pub url: String,
    /// Optional HMAC signing secret (plain text; will be encrypted before storage).
    pub secret: Option<String>,
    pub enabled: Option<bool>,
    pub events: Vec<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateWebhookRequest {
    pub name: Option<String>,
    pub url: Option<String>,
    /// `Some("")` clears the secret; `None` keeps existing; `Some(non_empty)` replaces.
    pub secret: Option<String>,
    pub enabled: Option<bool>,
    pub events: Option<Vec<String>>,
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// GET /api/v1/admin/integrations/webhooks
#[utoipa::path(
    get,
    path = "/api/v1/admin/integrations/webhooks",
    tag = "Webhooks",
    responses(
        (status = 200, description = "List of configured webhooks", body = Vec<WebhookResponse>),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn list_webhooks(
    State(state): State<AppState>,
    AdminUser { .. }: AdminUser,
) -> Result<Json<Vec<WebhookResponse>>, AppError> {
    let rows = admin_webhooks::list(&state.db_pool)
        .await
        .map_err(db_error)?;

    Ok(Json(rows.into_iter().map(WebhookResponse::from).collect()))
}

/// POST /api/v1/admin/integrations/webhooks
#[utoipa::path(
    post,
    path = "/api/v1/admin/integrations/webhooks",
    tag = "Webhooks",
    request_body = CreateWebhookRequest,
    responses(
        (status = 201, description = "Webhook created", body = WebhookResponse),
        (status = 400, description = "Invalid request", body = crate::handlers::ErrorResponse),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn create_webhook(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    Json(req): Json<CreateWebhookRequest>,
) -> Result<(StatusCode, Json<WebhookResponse>), AppError> {
    // Validate
    if req.name.trim().is_empty() {
        return Err(admin_bad_request("name must not be empty"));
    }
    if req.url.trim().is_empty() {
        return Err(admin_bad_request("url must not be empty"));
    }
    validate_events(&req.events)?;

    let secret_enc = encrypt_optional_secret(req.secret.as_deref(), &state)?;
    let enabled = req.enabled.unwrap_or(true);

    let row = admin_webhooks::create(
        &state.db_pool,
        actor_id,
        NewWebhook {
            name: req.name,
            url: req.url,
            secret_enc,
            enabled,
            events: req.events,
        },
    )
    .await
    .map_err(db_error)?;

    Ok((StatusCode::CREATED, Json(WebhookResponse::from(row))))
}

/// PATCH /api/v1/admin/integrations/webhooks/:id
#[utoipa::path(
    patch,
    path = "/api/v1/admin/integrations/webhooks/{id}",
    tag = "Webhooks",
    params(("id" = Uuid, Path, description = "Webhook ID")),
    request_body = UpdateWebhookRequest,
    responses(
        (status = 200, description = "Webhook updated", body = WebhookResponse),
        (status = 400, description = "Invalid request", body = crate::handlers::ErrorResponse),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::handlers::ErrorResponse),
        (status = 404, description = "Webhook not found", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn update_webhook(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    Path(webhook_id): Path<Uuid>,
    Json(req): Json<UpdateWebhookRequest>,
) -> Result<Json<WebhookResponse>, AppError> {
    let row = admin_webhooks::update(
        &state.db_pool,
        webhook_id,
        actor_id,
        |current| -> Result<WebhookUpdate, AppError> {
            let new_name = req.name.as_deref().unwrap_or(&current.name).to_string();
            let new_url = req.url.as_deref().unwrap_or(&current.url).to_string();
            let new_enabled = req.enabled.unwrap_or(current.enabled);

            let new_events = if let Some(ref evts) = req.events {
                validate_events(evts)?;
                evts.clone()
            } else {
                current.events.clone()
            };

            // Determine new secret
            let new_secret_enc = match parse_secret_change(req.secret.as_deref()) {
                SecretChange::Keep => current.secret_enc.clone(), // absent = keep
                SecretChange::Clear => None,                      // empty string = clear
                SecretChange::Replace(s) => encrypt_optional_secret(Some(s), &state)?,
            };

            Ok(WebhookUpdate {
                name: new_name,
                url: new_url,
                secret_enc: new_secret_enc,
                enabled: new_enabled,
                events: new_events,
            })
        },
    )
    .await
    .map_err(map_update_error)?;

    Ok(Json(WebhookResponse::from(row)))
}

fn map_update_error(error: UpdateWebhookError<AppError>) -> AppError {
    match error {
        UpdateWebhookError::Database(e) => db_error(e),
        UpdateWebhookError::NotFound => admin_not_found("Webhook not found"),
        UpdateWebhookError::Rejected(error) => error,
    }
}

/// DELETE /api/v1/admin/integrations/webhooks/:id
#[utoipa::path(
    delete,
    path = "/api/v1/admin/integrations/webhooks/{id}",
    tag = "Webhooks",
    params(("id" = Uuid, Path, description = "Webhook ID")),
    responses(
        (status = 204, description = "Webhook deleted"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::handlers::ErrorResponse),
        (status = 404, description = "Webhook not found", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn delete_webhook(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    Path(webhook_id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    match admin_webhooks::delete(&state.db_pool, webhook_id, actor_id)
        .await
        .map_err(db_error)?
    {
        DeleteWebhookOutcome::Deleted => Ok(StatusCode::NO_CONTENT),
        DeleteWebhookOutcome::NotFound => Err(admin_not_found("Webhook not found")),
    }
}

/// POST /api/v1/admin/integrations/webhooks/:id/test
///
/// Fires a `ping` event to the webhook URL and returns the result.
#[utoipa::path(
    post,
    path = "/api/v1/admin/integrations/webhooks/{id}/test",
    tag = "Webhooks",
    params(("id" = Uuid, Path, description = "Webhook ID")),
    responses(
        (status = 200, description = "Test result", body = serde_json::Value),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::handlers::ErrorResponse),
        (status = 404, description = "Webhook not found", body = crate::handlers::ErrorResponse),
        (status = 502, description = "Webhook returned non-success", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn test_webhook(
    State(state): State<AppState>,
    AdminUser { .. }: AdminUser,
    Path(webhook_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, AppError> {
    // Fetch webhook
    let webhook = admin_webhooks::get(&state.db_pool, webhook_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("Webhook not found"))?;

    // Build payload
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let payload = json!({"event": "ping", "timestamp": now_secs});
    let body_str = serde_json::to_string(&payload)
        .map_err(|_| admin_internal_error("Failed to serialize payload"))?;

    // Build HTTP client with 10s timeout
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| admin_internal_error(format!("Failed to build HTTP client: {e}")))?;

    let mut request = client
        .post(&webhook.url)
        .header("Content-Type", "application/json")
        .body(body_str.clone());

    // If there is a secret, compute HMAC-SHA256 and add signature header
    if let Some(ref enc) = webhook.secret_enc {
        let plaintext = decrypt_secret(enc, &state.secret_key)
            .map_err(|_| admin_internal_error("Failed to decrypt webhook secret"))?;

        let mut mac = Hmac::<Sha256>::new_from_slice(plaintext.as_bytes())
            .map_err(|_| admin_internal_error("Failed to create HMAC"))?;
        mac.update(body_str.as_bytes());
        let result = mac.finalize();
        let sig_hex = hex::encode(result.into_bytes());
        request = request.header("X-Webhook-Signature", format!("sha256={sig_hex}"));
    }

    match request.send().await {
        Ok(resp) => {
            let http_status = resp.status().as_u16();
            if resp.status().is_success() {
                Ok(Json(json!({"status": "ok", "http_status": http_status})))
            } else {
                Err(AppError::bad_gateway(format!(
                    "Webhook returned HTTP {http_status}"
                )))
            }
        }
        Err(e) => Err(AppError::bad_gateway(e.to_string())),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

enum SecretChange<'a> {
    Keep,
    Clear,
    Replace(&'a str),
}

fn parse_secret_change(secret: Option<&str>) -> SecretChange<'_> {
    match secret {
        None => SecretChange::Keep,
        Some("") => SecretChange::Clear,
        Some(secret) => SecretChange::Replace(secret),
    }
}

#[allow(clippy::result_large_err)]
fn validate_events(events: &[String]) -> Result<(), AppError> {
    if events.is_empty() {
        return Err(admin_bad_request("events array must not be empty"));
    }
    for event in events {
        if !VALID_EVENTS.contains(&event.as_str()) {
            return Err(admin_bad_request(format!("Unknown event type: {event}")));
        }
    }
    Ok(())
}

#[allow(clippy::result_large_err)]
fn encrypt_optional_secret(
    secret: Option<&str>,
    state: &AppState,
) -> Result<Option<String>, AppError> {
    match secret {
        Some(s) if !s.is_empty() => {
            let enc = encrypt_secret(s, &state.secret_key)
                .map_err(|_| admin_internal_error("Failed to encrypt webhook secret"))?;
            Ok(Some(enc))
        }
        _ => Ok(None),
    }
}

fn db_error(e: sqlx::Error) -> AppError {
    tracing::error!("Database error: {:?}", e);
    admin_internal_error("Database error")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn sample_row(secret_enc: Option<&str>, created_by: Option<Uuid>) -> WebhookRow {
        let timestamp = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        WebhookRow {
            id: Uuid::from_u128(1),
            name: "Audit hook".to_string(),
            url: "https://example.test/hook".to_string(),
            secret_enc: secret_enc.map(str::to_string),
            enabled: true,
            events: vec!["file.uploaded".to_string()],
            created_by,
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    #[test]
    fn response_masks_stored_secret_and_maps_identifiers() {
        let creator = Uuid::from_u128(2);
        let response = WebhookResponse::from(sample_row(Some("encrypted"), Some(creator)));

        assert_eq!(response.id, Uuid::from_u128(1).to_string());
        assert_eq!(response.secret.as_deref(), Some("***"));
        assert_eq!(response.created_by, Some(creator.to_string()));
        assert_eq!(response.events, vec!["file.uploaded".to_string()]);
    }

    #[test]
    fn response_leaves_unset_secret_and_creator_null() {
        let response = WebhookResponse::from(sample_row(None, None));

        assert_eq!(response.secret, None);
        assert_eq!(response.created_by, None);
    }

    #[test]
    fn validate_events_accepts_supported_events() {
        let events: Vec<String> = VALID_EVENTS.iter().map(|event| event.to_string()).collect();
        assert!(validate_events(&events).is_ok());
    }

    #[test]
    fn validate_events_rejects_empty_and_unknown_events() {
        match validate_events(&[]) {
            Err(AppError::BadRequest(message)) => {
                assert_eq!(message, "events array must not be empty")
            }
            other => panic!("expected bad request, got {other:?}"),
        }
        match validate_events(&["file.uploaded".to_string(), "unknown.event".to_string()]) {
            Err(AppError::BadRequest(message)) => {
                assert_eq!(message, "Unknown event type: unknown.event")
            }
            other => panic!("expected bad request, got {other:?}"),
        }
    }

    #[test]
    fn parse_secret_change_preserves_patch_semantics() {
        assert!(matches!(parse_secret_change(None), SecretChange::Keep));
        assert!(matches!(parse_secret_change(Some("")), SecretChange::Clear));
        match parse_secret_change(Some("secret")) {
            SecretChange::Replace(secret) => assert_eq!(secret, "secret"),
            _ => panic!("expected replace"),
        }
    }
}
