//! Admin unified audit log handler.

use axum::{
    extract::{Query, State},
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{admin_bad_request, admin_internal_error};
pub(crate) use crate::services::admin_audit_projection::project_audit_detail;

use crate::{
    handlers::{AdminUser, AppError},
    services::admin_audit_queries::{self, AuditLogFilters},
    AppState,
};

// ---------------------------------------------------------------------------
// Request / response types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AuditLogQuery {
    /// Filter by event type: `share_access | security_event | admin_action | all`
    #[serde(rename = "type")]
    pub event_type: Option<String>,
    /// Filter by actor user UUID
    pub user_id: Option<Uuid>,
    /// ISO timestamp lower bound (inclusive)
    pub from: Option<chrono::DateTime<chrono::Utc>>,
    /// ISO timestamp upper bound (inclusive)
    pub to: Option<chrono::DateTime<chrono::Utc>>,
    /// Restrict an installation operator's view to one organization.
    pub tenant_id: Option<Uuid>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AuditEntry {
    pub id: String,
    pub tenant_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
    pub occurred_at: chrono::DateTime<chrono::Utc>,
    #[serde(rename = "type")]
    pub event_type: String,
    pub actor_label: String,
    pub action_type: String,
    pub target_type: Option<String>,
    pub target_label: Option<String>,
    pub correlation_id: Option<String>,
    pub outcome: String,
    pub detail: serde_json::Value,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PaginatedAuditLog {
    pub entries: Vec<AuditEntry>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}

// ---------------------------------------------------------------------------
// Handler
// ---------------------------------------------------------------------------

/// GET /api/v1/admin/audit
#[utoipa::path(
    get,
    path = "/api/v1/admin/audit",
    tag = "Admin",
    responses(
        (status = 200, description = "Success"),
        (status = 400, description = "Invalid audit query parameters", body = crate::handlers::ErrorResponse),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn list_audit_log(
    State(state): State<AppState>,
    AdminUser { user_id: _ }: AdminUser,
    Query(query): Query<AuditLogQuery>,
) -> Result<Json<PaginatedAuditLog>, AppError> {
    let (page, per_page, offset) = audit_pagination_parameters(query.page, query.per_page)
        .ok_or_else(|| admin_bad_request("page produces an offset outside the supported range"))?;

    let event_type_filter = query.event_type.as_deref().unwrap_or("all");

    // Fix 1: Validate the type parameter — reject unknown values immediately.
    if !matches!(
        event_type_filter,
        "all" | "share_access" | "security_event" | "admin_action"
    ) {
        return Err(admin_bad_request(
            "Invalid type filter. Must be one of: share_access, security_event, admin_action, all",
        ));
    }

    // Fix 2: Reject the combination of type=share_access with user_id filter,
    // since share_access_log has no user UUID column.
    if event_type_filter == "share_access" && query.user_id.is_some() {
        return Err(admin_bad_request(
            "user_id filter cannot be combined with type=share_access",
        ));
    }

    let result = admin_audit_queries::list_audit_log(
        &state.db_pool,
        AuditLogFilters {
            event_type: event_type_filter.to_string(),
            tenant_id: query.tenant_id,
            user_id: query.user_id,
            from: query.from,
            to: query.to,
        },
        per_page,
        offset,
    )
    .await
    .map_err(db_error)?;
    let total = result.total;
    let rows = result.rows;

    let entries = rows
        .into_iter()
        .map(|row| {
            let detail = project_audit_detail(&row.event_type, &row.action_type, &row.detail);
            AuditEntry {
                id: row.id.to_string(),
                tenant_id: row.tenant_id,
                actor_id: row.actor_id,
                occurred_at: row.occurred_at,
                event_type: row.event_type,
                actor_label: row.actor_label,
                action_type: row.action_type,
                target_type: row.target_type,
                target_label: row.target_label,
                correlation_id: row.correlation_id,
                outcome: row.outcome,
                detail,
            }
        })
        .collect();

    Ok(Json(PaginatedAuditLog {
        entries,
        total,
        page,
        per_page,
    }))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn audit_pagination_parameters(
    page: Option<i64>,
    per_page: Option<i64>,
) -> Option<(i64, i64, i64)> {
    let page = page.unwrap_or(1).max(1);
    let per_page = per_page.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1).checked_mul(per_page)?;
    Some((page, per_page, offset))
}

fn db_error(e: sqlx::Error) -> AppError {
    tracing::error!("Database error: {:?}", e);
    admin_internal_error("Database error")
}

#[cfg(test)]
mod tests {
    use super::{audit_pagination_parameters, project_audit_detail};
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn audit_pagination_parameters_default_and_clamp_inputs() {
        assert_eq!(audit_pagination_parameters(None, None), Some((1, 20, 0)));
        assert_eq!(
            audit_pagination_parameters(Some(0), Some(0)),
            Some((1, 1, 0))
        );
        assert_eq!(
            audit_pagination_parameters(Some(2), Some(1000)),
            Some((2, 100, 100))
        );
    }

    #[test]
    fn audit_pagination_parameters_reject_offset_overflow() {
        assert_eq!(audit_pagination_parameters(Some(i64::MAX), Some(100)), None);
    }

    #[test]
    fn admin_action_detail_keeps_only_typed_allowlisted_fields() {
        let member_id = Uuid::new_v4();
        let detail = json!({
            "user_id": member_id,
            "access_token": "do-not-return",
            "note_body": "private content"
        });

        assert_eq!(
            project_audit_detail("admin_action", "group.member_added", &detail),
            json!({ "user_id": member_id.to_string() })
        );
    }

    #[test]
    fn security_event_detail_omits_free_form_description() {
        let detail = json!({ "description": "secret text", "ip_address": "192.0.2.1" });

        assert_eq!(
            project_audit_detail("security_event", "login.failed", &detail),
            json!({})
        );
    }

    #[test]
    fn share_access_detail_keeps_success_but_omits_network_metadata() {
        let detail = json!({
            "success": true,
            "ip_address": "192.0.2.1",
            "user_agent": "private-agent"
        });

        assert_eq!(
            project_audit_detail("share_access", "download", &detail),
            json!({ "success": true })
        );
    }

    #[test]
    fn object_creation_detail_never_returns_user_path() {
        let object_id = Uuid::new_v4();
        let detail = json!({
            "template_key": "template_default",
            "object_id": object_id,
            "path": "/Workspace/private/notes.md"
        });

        assert_eq!(
            project_audit_detail("admin_action", "object.created.from_template", &detail),
            json!({
                "template_key": "template_default",
                "object_id": object_id.to_string()
            })
        );
    }

    #[test]
    fn unknown_admin_action_detail_fails_closed() {
        let detail = json!({ "arbitrary": "private", "secret": "do-not-return" });

        assert_eq!(
            project_audit_detail("admin_action", "future.action", &detail),
            json!({})
        );
    }

    #[test]
    fn scim_administrator_revocation_detail_exposes_only_actor_kind() {
        assert_eq!(
            project_audit_detail(
                "admin_action",
                "organization_admin.revoked",
                &json!({ "actor_kind": "scim", "token": "secret" })
            ),
            json!({ "actor_kind": "scim" })
        );
        assert_eq!(
            project_audit_detail(
                "admin_action",
                "organization_admin.revoked",
                &json!({ "actor_kind": "other", "token": "secret" })
            ),
            json!({})
        );
    }

    #[test]
    fn organization_administrator_recovery_detail_exposes_only_allowlisted_reason() {
        assert_eq!(
            project_audit_detail(
                "admin_action",
                "organization_admin.recovered",
                &json!({
                    "grant_id": "972894ac-15f2-4a83-91b5-6425a4a0c440",
                    "recovery_reason": "security_incident",
                    "secret": "must not be returned"
                })
            ),
            json!({
                "grant_id": "972894ac-15f2-4a83-91b5-6425a4a0c440",
                "recovery_reason": "security_incident"
            })
        );
        assert_eq!(
            project_audit_detail(
                "admin_action",
                "organization_admin.recovered",
                &json!({ "recovery_reason": "unreviewed text" })
            ),
            json!({})
        );
    }

    #[test]
    fn group_lifecycle_detail_keeps_only_bounded_display_name() {
        for action in ["group.created", "group.updated", "group.deleted"] {
            assert_eq!(
                project_audit_detail(
                    "admin_action",
                    action,
                    &json!({
                        "name": "FWS Pilot Team",
                        "extra": "unapproved detail"
                    })
                ),
                json!({ "name": "FWS Pilot Team" })
            );
        }

        assert_eq!(
            project_audit_detail(
                "admin_action",
                "group.deleted",
                &json!({ "name": "unsafe\nname" })
            ),
            json!({})
        );
    }

    #[test]
    fn mismatched_event_type_does_not_expose_admin_action_metadata() {
        assert_eq!(
            project_audit_detail(
                "security_event",
                "group.deleted",
                &json!({ "name": "FWS Pilot Team" })
            ),
            json!({})
        );
    }

    #[test]
    fn unknown_event_type_and_malformed_detail_fail_closed() {
        assert_eq!(
            project_audit_detail(
                "future_event",
                "group.deleted",
                &json!({ "name": "FWS Pilot Team", "secret": "do-not-return" })
            ),
            json!({})
        );
        assert_eq!(
            project_audit_detail("admin_action", "group.deleted", &json!("not an object")),
            json!({})
        );
    }
}
