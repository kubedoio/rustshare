//! Admin user management handlers.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use rustshare_auth::PasswordHasher;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::organization_administrators::{
    lock_tenant_admin_grants, removal_would_leave_no_enabled_admin, revoke_for_lifecycle,
};
use super::{
    admin_bad_request, admin_conflict, admin_internal_error, admin_not_found,
    insert_scoped_admin_action, request_correlation_id, resolve_creation_tenant,
};
use crate::{
    handlers::{AdminUser, AppError},
    services::admin_user_queries::{AdminUserQueries, AdminUserRow},
    user_disable::{set_user_disabled_at, DisableUserTarget},
    AppState,
};

type UserRow = AdminUserRow;

// ---------------------------------------------------------------------------
// Request / response types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct ListUsersQuery {
    pub search: Option<String>,
    pub status: Option<String>, // "active" | "disabled" | None (all)
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AdminUserResponse {
    pub id: String,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub is_admin: bool,
    pub storage_quota_bytes: i64,
    pub disabled_at: Option<chrono::DateTime<chrono::Utc>>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AdminUserDetailResponse {
    #[serde(flatten)]
    pub user: AdminUserResponse,
    pub storage_used_bytes: i64,
}

fn validate_username(username: &str) -> Result<(), validator::ValidationError> {
    if username
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        Ok(())
    } else {
        let mut err = validator::ValidationError::new("username_format");
        err.message =
            Some("Username may only contain letters, numbers, underscores, and hyphens".into());
        Err(err)
    }
}

#[derive(Debug, Deserialize, validator::Validate, utoipa::ToSchema)]
pub struct CreateUserRequest {
    #[validate(length(
        min = 1,
        max = 50,
        message = "Username must be between 1 and 50 characters"
    ))]
    #[validate(custom(
        function = "validate_username",
        message = "Username may only contain letters, numbers, underscores, and hyphens"
    ))]
    pub username: String,
    #[validate(email(message = "Invalid email address"))]
    pub email: String,
    #[validate(length(min = 8, message = "Password must be at least 8 characters"))]
    pub password: String,
    #[validate(length(
        min = 1,
        max = 100,
        message = "Display name must be between 1 and 100 characters"
    ))]
    pub display_name: Option<String>,
    pub is_admin: Option<bool>,
    #[validate(range(min = 0, message = "Storage quota must be non-negative"))]
    pub storage_quota_bytes: Option<i64>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateUserRequest {
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub storage_quota_bytes: Option<i64>,
    pub is_admin: Option<bool>,
    pub password: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PaginatedUsers {
    pub users: Vec<AdminUserResponse>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}

// ---------------------------------------------------------------------------
// Internal row type
// ---------------------------------------------------------------------------

impl From<AdminUserRow> for AdminUserResponse {
    fn from(row: AdminUserRow) -> Self {
        AdminUserResponse {
            id: row.id.to_string(),
            username: row.username,
            email: row.email,
            display_name: row.display_name,
            is_admin: row.is_admin,
            storage_quota_bytes: row.storage_quota,
            disabled_at: row.disabled_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// GET /api/v1/admin/users
#[utoipa::path(
    get,
    path = "/api/v1/admin/users",
    tag = "Users",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn list_admin_users(
    State(state): State<AppState>,
    AdminUser { user_id: _ }: AdminUser,
    Query(query): Query<ListUsersQuery>,
) -> Result<Json<PaginatedUsers>, AppError> {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(20).clamp(1, 100);
    let (rows, total) = AdminUserQueries::new(state.db_pool.clone())
        .list(
            query.search.as_deref(),
            query.status.as_deref(),
            page,
            per_page,
        )
        .await
        .map_err(db_error)?;

    Ok(Json(PaginatedUsers {
        users: rows.into_iter().map(AdminUserResponse::from).collect(),
        total,
        page,
        per_page,
    }))
}

/// POST /api/v1/admin/users
#[utoipa::path(
    post,
    path = "/api/v1/admin/users",
    tag = "Users",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn create_admin_user(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    crate::handlers::ValidatedJson(req): crate::handlers::ValidatedJson<CreateUserRequest>,
) -> Result<(StatusCode, Json<AdminUserResponse>), AppError> {
    // Check username uniqueness
    let username_count = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM users WHERE username = $1",
        &req.username
    )
    .fetch_one(&state.db_pool)
    .await
    .map_err(db_error)?
    .unwrap_or(0);
    if username_count > 0 {
        return Err(admin_conflict("Username already taken"));
    }

    // Check email uniqueness
    let email_count =
        sqlx::query_scalar!("SELECT COUNT(*) FROM users WHERE email = $1", &req.email)
            .fetch_one(&state.db_pool)
            .await
            .map_err(db_error)?
            .unwrap_or(0);
    if email_count > 0 {
        return Err(admin_conflict("Email already registered"));
    }

    if req.password.len() > 128 {
        return Err(admin_bad_request("Password must be at most 128 characters"));
    }

    // Hash password
    let password_hash = PasswordHasher::hash(&req.password)
        .map_err(|_| admin_internal_error("Password hashing failed"))?;

    let new_id = Uuid::new_v4();
    let display_name = req
        .display_name
        .as_deref()
        .unwrap_or(&req.username)
        .to_string();
    let is_admin = req.is_admin.unwrap_or(false);
    let storage_quota = req.storage_quota_bytes.unwrap_or(10_737_418_240_i64);
    // AR-01 (ADR-0040 D4, ADR-0043 D-D2 I1): the organization is resolved
    // explicitly and bound on the INSERT; the nil column default is never the
    // effective source of a new row.
    let tenant_id = resolve_creation_tenant(&state)?;

    let cols = "id, username, email, display_name, is_admin, storage_quota, disabled_at, created_at, updated_at";
    let mut tx = state.db_pool.begin().await.map_err(db_error)?;
    let row = sqlx::query_as::<_, UserRow>(&format!(
        "INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota, tenant_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING {cols}"
    ))
    .bind(new_id)
    .bind(&req.username)
    .bind(&req.email)
    .bind(&password_hash)
    .bind(&display_name)
    .bind(is_admin)
    .bind(storage_quota)
    .bind(tenant_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(user_write_error)?;

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "user.created",
        Some("user"),
        Some(new_id),
        json!({"username": req.username}),
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;

    // Seed default Application preferences for new user
    let pref_repo =
        rustshare_infrastructure::repositories::ApplicationUserPreferenceRepository::new(
            state.db_pool.clone(),
        );
    if let Err(e) = pref_repo.seed_defaults(new_id).await {
        tracing::warn!(
            "Failed to seed default Application preferences for new user: {:?}",
            e
        );
    }

    Ok((StatusCode::CREATED, Json(AdminUserResponse::from(row))))
}

/// GET /api/v1/admin/users/:id
#[utoipa::path(
    get,
    path = "/api/v1/admin/users/{id}",
    tag = "Users",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn get_admin_user(
    State(state): State<AppState>,
    AdminUser { .. }: AdminUser,
    Path(user_id): Path<Uuid>,
) -> Result<Json<AdminUserDetailResponse>, AppError> {
    let detail = AdminUserQueries::new(state.db_pool.clone())
        .get(user_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("User not found"))?;

    Ok(Json(AdminUserDetailResponse {
        user: AdminUserResponse::from(detail.user),
        storage_used_bytes: detail.storage_used_bytes,
    }))
}

/// PATCH /api/v1/admin/users/:id
#[utoipa::path(
    patch,
    path = "/api/v1/admin/users/{id}",
    tag = "Users",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn update_admin_user(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
    Json(req): Json<UpdateUserRequest>,
) -> Result<Json<AdminUserResponse>, AppError> {
    let password_changed = req.password.is_some();
    let password_hash = if let Some(ref pw) = req.password {
        if pw.len() < 8 {
            return Err(admin_bad_request("Password must be at least 8 characters"));
        }
        Some(
            PasswordHasher::hash(pw)
                .map_err(|_| admin_internal_error("Password hashing failed"))?,
        )
    } else {
        None
    };

    let mut tx = state.db_pool.begin().await.map_err(db_error)?;
    let cols = "id, username, email, display_name, is_admin, storage_quota, disabled_at, created_at, updated_at";

    let current = sqlx::query_as::<_, UserRow>(&format!(
        "SELECT {cols} FROM users WHERE id = $1 FOR UPDATE"
    ))
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| admin_not_found("User not found"))?;
    let tenant_id: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;

    let new_display_name = req
        .display_name
        .as_deref()
        .unwrap_or(&current.display_name)
        .to_string();
    let new_email = req.email.as_deref().unwrap_or(&current.email).to_string();
    let new_quota = req.storage_quota_bytes.unwrap_or(current.storage_quota);
    let new_is_admin = req.is_admin.unwrap_or(current.is_admin);

    let quota_changed = new_quota != current.storage_quota;

    // Build dynamic query
    let password_clause = if password_changed {
        ", password_hash = $6"
    } else {
        ""
    };
    let query = format!(
        "UPDATE users
         SET display_name = $2, email = $3, storage_quota = $4, is_admin = $5{}, updated_at = NOW()
         WHERE id = $1
         RETURNING {cols}",
        password_clause
    );

    let mut q = sqlx::query_as::<_, UserRow>(&query)
        .bind(user_id)
        .bind(&new_display_name)
        .bind(&new_email)
        .bind(new_quota)
        .bind(new_is_admin);

    if let Some(ref hash) = password_hash {
        q = q.bind(hash);
    }

    let row = q
        .fetch_optional(&mut *tx)
        .await
        .map_err(user_write_error)?
        .ok_or_else(|| admin_not_found("User not found"))?;

    if password_changed {
        // Invalidate all sessions for the user
        sqlx::query!("DELETE FROM user_sessions WHERE user_id = $1", user_id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;

        // Revoke all device tokens for the user
        sqlx::query!(
            "UPDATE device_tokens SET revoked_at = NOW() WHERE user_id = $1 AND revoked_at IS NULL",
            user_id
        )
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;

        insert_scoped_admin_action(
            &mut tx,
            tenant_id,
            actor_id,
            "user.password_changed",
            Some("user"),
            Some(user_id),
            json!({"username": current.username}),
            request_correlation_id(&headers),
        )
        .await
        .map_err(db_error)?;
    }

    if quota_changed {
        insert_scoped_admin_action(
            &mut tx,
            tenant_id,
            actor_id,
            "user.quota_changed",
            Some("user"),
            Some(user_id),
            json!({
                "old_quota": current.storage_quota,
                "new_quota": new_quota,
            }),
            request_correlation_id(&headers),
        )
        .await
        .map_err(db_error)?;
    }

    if new_is_admin != current.is_admin {
        insert_scoped_admin_action(
            &mut tx,
            tenant_id,
            actor_id,
            "user.admin_status_changed",
            Some("user"),
            Some(user_id),
            json!({
                "old_is_admin": current.is_admin,
                "new_is_admin": new_is_admin,
            }),
            request_correlation_id(&headers),
        )
        .await
        .map_err(db_error)?;
    }

    tx.commit().await.map_err(db_error)?;

    Ok(Json(AdminUserResponse::from(row)))
}

/// POST /api/v1/admin/users/:id/disable
#[utoipa::path(
    post,
    path = "/api/v1/admin/users/{id}/disable",
    tag = "Users",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn disable_admin_user(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    if user_id == actor_id {
        return Err(admin_bad_request("Cannot disable your own account"));
    }

    let mut tx = state.db_pool.begin().await.map_err(db_error)?;
    let tenant_id: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("User not found"))?;
    lock_tenant_admin_grants(&mut tx, tenant_id)
        .await
        .map_err(db_error)?;
    sqlx::query("SELECT id FROM users WHERE id = $1 AND tenant_id = $2 FOR UPDATE")
        .bind(user_id)
        .bind(tenant_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("User not found"))?;

    if removal_would_leave_no_enabled_admin(&mut tx, tenant_id, user_id)
        .await
        .map_err(db_error)?
    {
        return Err(admin_conflict(
            "Grant a replacement enabled administrator before disabling the last one",
        ));
    }
    revoke_for_lifecycle(
        &mut tx,
        tenant_id,
        Some(actor_id),
        user_id,
        "operator",
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?;

    // Shared write (AR-01 disable parity). Session deletion and device-token
    // revocation for this and every other writer are guaranteed by the
    // `users_disable_revokes_credentials` trigger, so no explicit cleanup
    // happens here.
    let updated = set_user_disabled_at(
        &mut *tx,
        DisableUserTarget::Id(user_id),
        None,
        Some(chrono::Utc::now()),
    )
    .await
    .map_err(db_error)?;
    if updated == 0 {
        return Err(admin_not_found("User not found"));
    }

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "user.disabled",
        Some("user"),
        Some(user_id),
        json!({}),
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?;

    tx.commit().await.map_err(db_error)?;

    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/v1/admin/users/:id/enable
#[utoipa::path(
    post,
    path = "/api/v1/admin/users/{id}/enable",
    tag = "Users",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn enable_admin_user(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let mut tx = state.db_pool.begin().await.map_err(db_error)?;
    let tenant_id: Uuid =
        sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?
            .ok_or_else(|| admin_not_found("User not found"))?;
    let updated = set_user_disabled_at(&mut *tx, DisableUserTarget::Id(user_id), None, None)
        .await
        .map_err(db_error)?;
    if updated == 0 {
        return Err(admin_not_found("User not found"));
    }

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "user.enabled",
        Some("user"),
        Some(user_id),
        json!({}),
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?;

    tx.commit().await.map_err(db_error)?;

    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /api/v1/admin/users/:id
#[utoipa::path(
    delete,
    path = "/api/v1/admin/users/{id}",
    tag = "Users",
    responses(
        (status = 204, description = "Deleted unreferenced account"),
        (status = 409, description = "Retained data or access records; use disable for offboarding"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn delete_admin_user(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    if user_id == actor_id {
        return Err(admin_bad_request("Cannot delete your own account"));
    }

    let mut tx = state.db_pool.begin().await.map_err(db_error)?;
    let tenant_id: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("User not found"))?;
    lock_tenant_admin_grants(&mut tx, tenant_id)
        .await
        .map_err(db_error)?;
    sqlx::query("SELECT id FROM users WHERE id = $1 AND tenant_id = $2 FOR UPDATE")
        .bind(user_id)
        .bind(tenant_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("User not found"))?;
    if removal_would_leave_no_enabled_admin(&mut tx, tenant_id, user_id)
        .await
        .map_err(db_error)?
    {
        return Err(admin_conflict(
            "Grant a replacement enabled administrator before deleting the last one",
        ));
    }
    // Refuse destructive cascades and retained actor references; disablement is
    // the supported offboarding path until resource retention is explicitly resolved.
    if AdminUserQueries::has_retained_dependencies(&mut tx, user_id)
        .await
        .map_err(db_error)?
    {
        return Err(admin_conflict(RETAINED_DEPENDENCIES_CONFLICT));
    }
    revoke_for_lifecycle(
        &mut tx,
        tenant_id,
        Some(actor_id),
        user_id,
        "operator",
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?;
    // Only unreferenced accounts reach physical deletion.
    let deleted = sqlx::query!("DELETE FROM users WHERE id = $1", user_id)
        .execute(&mut *tx)
        .await
        .map_err(delete_user_error)?;
    if deleted.rows_affected() == 0 {
        return Err(admin_not_found("User not found"));
    }

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "user.deleted",
        Some("user"),
        Some(user_id),
        json!({"storage_keys_count": 0}),
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;

    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const RETAINED_DEPENDENCIES_CONFLICT: &str =
    "Account has retained data or access records, or retention cannot be verified; disable it to revoke access. Hard deletion is not personal-data erasure";

fn user_write_error(error: sqlx::Error) -> AppError {
    if matches!(&error, sqlx::Error::Database(db) if db.constraint() == Some("users_pending_invite_identifier_conflict"))
    {
        admin_conflict("Identifier is reserved by a pending invitation")
    } else {
        db_error(error)
    }
}

fn db_error(e: sqlx::Error) -> AppError {
    tracing::error!("Database error: {:?}", e);
    admin_internal_error("Database error")
}

fn delete_user_error(error: sqlx::Error) -> AppError {
    match error {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            // Reaching this branch means the retained-dependency guard missed a
            // reference (a race or a catalog gap), so record which constraint
            // fired before reporting the documented retention conflict.
            tracing::warn!(
                constraint = db.constraint().unwrap_or("unknown"),
                "Delete-time foreign-key conflict mapped to the retention 409"
            );
            admin_conflict(RETAINED_DEPENDENCIES_CONFLICT)
        }
        other => db_error(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    #[derive(Debug)]
    struct StubDatabaseError {
        foreign_key: bool,
    }

    impl std::fmt::Display for StubDatabaseError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("stub database error")
        }
    }

    impl std::error::Error for StubDatabaseError {}

    impl sqlx::error::DatabaseError for StubDatabaseError {
        fn message(&self) -> &str {
            "stub database error"
        }

        fn kind(&self) -> sqlx::error::ErrorKind {
            if self.foreign_key {
                sqlx::error::ErrorKind::ForeignKeyViolation
            } else {
                sqlx::error::ErrorKind::Other
            }
        }

        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
    }

    fn stub_error(foreign_key: bool) -> sqlx::Error {
        sqlx::Error::Database(Box::new(StubDatabaseError { foreign_key }))
    }

    #[test]
    fn delete_user_error_maps_foreign_key_violation_to_conflict() {
        match delete_user_error(stub_error(true)) {
            AppError::Conflict(message) => {
                assert!(message.contains("retained data or access records"));
            }
            other => panic!("expected the retention conflict, got {other:?}"),
        }
    }

    #[test]
    fn delete_user_error_maps_other_errors_to_internal_error() {
        let status = delete_user_error(stub_error(false))
            .into_response()
            .status();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}
