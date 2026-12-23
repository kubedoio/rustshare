//! Admin group management handlers.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use super::{
    admin_bad_request, admin_conflict, admin_internal_error, admin_not_found,
    request_correlation_id, resolve_creation_tenant,
};
use crate::{
    handlers::{AdminUser, AppError},
    services::{
        note_service,
        organization_groups::{
            self, AdminGroupCreateError, AdminGroupDeleteOutcome, AdminGroupDetailRow,
            AdminGroupMemberRow, AdminGroupUpdateError,
        },
    },
    AppState,
};

// ---------------------------------------------------------------------------
// Request / response types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CreateGroupRequest {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateGroupRequest {
    pub name: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AddMemberRequest {
    pub user_id: Uuid,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct GroupResponse {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub created_by: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub member_count: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct GroupDetailResponse {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub created_by: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub members: Vec<GroupMemberResponse>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct GroupMemberResponse {
    pub user_id: String,
    pub username: String,
    pub email: String,
    pub added_at: chrono::DateTime<chrono::Utc>,
}

fn group_response(row: AdminGroupDetailRow, member_count: i64) -> GroupResponse {
    GroupResponse {
        id: row.id.to_string(),
        name: row.name,
        description: row.description,
        created_by: row.created_by.map(|u| u.to_string()),
        created_at: row.created_at,
        updated_at: row.updated_at,
        member_count,
    }
}

fn group_detail_response(
    row: AdminGroupDetailRow,
    members: Vec<AdminGroupMemberRow>,
) -> GroupDetailResponse {
    GroupDetailResponse {
        id: row.id.to_string(),
        name: row.name,
        description: row.description,
        created_by: row.created_by.map(|u| u.to_string()),
        created_at: row.created_at,
        updated_at: row.updated_at,
        members: members
            .into_iter()
            .map(|m| GroupMemberResponse {
                user_id: m.user_id.to_string(),
                username: m.username,
                email: m.email,
                added_at: m.added_at,
            })
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// GET /api/v1/admin/groups
#[utoipa::path(
    get,
    path = "/scim/v2/Groups",
    tag = "Groups",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn list_groups(
    State(state): State<AppState>,
    AdminUser { .. }: AdminUser,
) -> Result<Json<Vec<GroupResponse>>, AppError> {
    let rows = organization_groups::list_admin_groups(&state.db_pool)
        .await
        .map_err(db_error)?;

    let groups = rows
        .into_iter()
        .map(|r| GroupResponse {
            id: r.id.to_string(),
            name: r.name,
            description: r.description,
            created_by: r.created_by.map(|u| u.to_string()),
            created_at: r.created_at,
            updated_at: r.updated_at,
            member_count: r.member_count,
        })
        .collect();

    Ok(Json(groups))
}

/// POST /api/v1/admin/groups
#[utoipa::path(
    post,
    path = "/scim/v2/Groups",
    tag = "Groups",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn create_group(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Json(req): Json<CreateGroupRequest>,
) -> Result<(StatusCode, Json<GroupResponse>), AppError> {
    if req.name.trim().is_empty() {
        return Err(admin_bad_request("Group name must not be empty"));
    }

    // AR-01 (ADR-0040 D4, ADR-0043 D-D2 I1): the organization is resolved
    // explicitly and bound on the INSERT; the nil column default is never the
    // effective source of a new row.
    let tenant_id = resolve_creation_tenant(&state)?;

    let row = organization_groups::create_admin_group(
        &state.db_pool,
        tenant_id,
        actor_id,
        &req.name,
        req.description.as_deref(),
        request_correlation_id(&headers),
    )
    .await
    .map_err(create_group_error)?;

    Ok((StatusCode::CREATED, Json(group_response(row, 0))))
}

/// GET /api/v1/admin/groups/:id
#[utoipa::path(
    get,
    path = "/scim/v2/Groups/{id}",
    tag = "Groups",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn get_group(
    State(state): State<AppState>,
    AdminUser { .. }: AdminUser,
    Path(group_id): Path<Uuid>,
) -> Result<Json<GroupDetailResponse>, AppError> {
    let (row, members) = organization_groups::get_admin_group_detail(&state.db_pool, group_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("Group not found"))?;

    Ok(Json(group_detail_response(row, members)))
}

/// PATCH /api/v1/admin/groups/:id
#[utoipa::path(
    put,
    path = "/scim/v2/Groups/{id}",
    tag = "Groups",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn update_group(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path(group_id): Path<Uuid>,
    Json(req): Json<UpdateGroupRequest>,
) -> Result<Json<GroupResponse>, AppError> {
    let (updated, member_count) = organization_groups::update_admin_group(
        &state.db_pool,
        group_id,
        actor_id,
        req.name,
        req.description,
        request_correlation_id(&headers),
    )
    .await
    .map_err(update_group_error)?;

    Ok(Json(group_response(updated, member_count)))
}

/// DELETE /api/v1/admin/groups/:id
#[utoipa::path(
    delete,
    path = "/scim/v2/Groups/{id}",
    tag = "Groups",
    responses(
        (status = 204, description = "Deleted"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn delete_group(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path(group_id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    match organization_groups::delete_admin_group(
        &state.db_pool,
        group_id,
        actor_id,
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?
    {
        AdminGroupDeleteOutcome::Deleted(targets) => {
            // Best-effort refresh of the captured targets, now that the deletion
            // has committed and the group principal is gone from the rebuilt
            // projection.
            note_service::dispatch_share_target_acl_refresh(
                Arc::clone(&state.note_service),
                targets,
            );
            Ok(StatusCode::NO_CONTENT)
        }
        AdminGroupDeleteOutcome::NotFound => Err(admin_not_found("Group not found")),
    }
}

/// POST /api/v1/admin/groups/:id/members
#[utoipa::path(
    post,
    path = "/api/v1/admin/groups/{id}/members",
    tag = "Groups",
    responses(
        (status = 204, description = "Success"),
        (status = 400, description = "User and group belong to different organizations", body = crate::handlers::ErrorResponse),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 404, description = "Group or user not found", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn add_member(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path(group_id): Path<Uuid>,
    Json(req): Json<AddMemberRequest>,
) -> Result<StatusCode, AppError> {
    match organization_groups::add_member(
        &state.db_pool,
        group_id,
        req.user_id,
        actor_id,
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?
    {
        organization_groups::AddMemberOutcome::Added => {
            // Refresh only after the membership and audit transaction commits.
            note_service::dispatch_group_index_acl_refresh(
                Arc::clone(&state.note_service),
                group_id,
            );
            Ok(StatusCode::NO_CONTENT)
        }
        organization_groups::AddMemberOutcome::GroupNotFound => {
            Err(admin_not_found("Group not found"))
        }
        organization_groups::AddMemberOutcome::UserNotFound => {
            Err(admin_not_found("User not found"))
        }
        organization_groups::AddMemberOutcome::DifferentTenant => Err(admin_bad_request(
            "User belongs to a different organization than the group",
        )),
        organization_groups::AddMemberOutcome::AlreadyMember => {
            Err(admin_conflict("User is already a member of this group"))
        }
    }
}

/// DELETE /api/v1/admin/groups/:id/members/:user_id
#[utoipa::path(
    delete,
    path = "/api/v1/admin/groups/{id}/members/{user_id}",
    tag = "Groups",
    responses(
        (status = 204, description = "Deleted"),
        (status = 400, description = "User and group belong to different organizations", body = crate::handlers::ErrorResponse),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 404, description = "Group, user, or membership not found", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn remove_member(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    headers: HeaderMap,
    Path((group_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, AppError> {
    match organization_groups::remove_member(
        &state.db_pool,
        group_id,
        user_id,
        actor_id,
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?
    {
        organization_groups::RemoveMemberOutcome::Removed => {
            // Refresh only after the membership and mandatory audit commit.
            note_service::dispatch_group_index_acl_refresh(
                Arc::clone(&state.note_service),
                group_id,
            );
            Ok(StatusCode::NO_CONTENT)
        }
        organization_groups::RemoveMemberOutcome::GroupNotFound => {
            Err(admin_not_found("Group not found"))
        }
        organization_groups::RemoveMemberOutcome::UserNotFound => {
            Err(admin_not_found("User not found"))
        }
        organization_groups::RemoveMemberOutcome::DifferentTenant => Err(admin_bad_request(
            "User belongs to a different organization than the group",
        )),
        organization_groups::RemoveMemberOutcome::MembershipNotFound => {
            Err(admin_not_found("Membership not found"))
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn create_group_error(error: AdminGroupCreateError) -> AppError {
    match error {
        AdminGroupCreateError::Database(error) => db_error(error),
        AdminGroupCreateError::NameConflict => {
            admin_conflict("A group with that name already exists")
        }
    }
}

fn update_group_error(error: AdminGroupUpdateError) -> AppError {
    match error {
        AdminGroupUpdateError::Database(error) => db_error(error),
        AdminGroupUpdateError::NotFound => admin_not_found("Group not found"),
        AdminGroupUpdateError::EmptyName => admin_bad_request("Group name must not be empty"),
        AdminGroupUpdateError::NameConflict => {
            admin_conflict("A group with that name already exists")
        }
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

    fn sample_group_row() -> AdminGroupDetailRow {
        let timestamp = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        AdminGroupDetailRow {
            id: Uuid::from_u128(1),
            tenant_id: Uuid::from_u128(9),
            name: "Group".to_string(),
            description: Some("Description".to_string()),
            created_by: Some(Uuid::from_u128(2)),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    #[test]
    fn group_response_maps_identifiers_and_member_count() {
        let response = group_response(sample_group_row(), 3);

        assert_eq!(response.id, Uuid::from_u128(1).to_string());
        assert_eq!(response.name, "Group");
        assert_eq!(response.description.as_deref(), Some("Description"));
        assert_eq!(response.created_by, Some(Uuid::from_u128(2).to_string()));
        assert_eq!(response.member_count, 3);
    }

    #[test]
    fn group_detail_response_maps_members() {
        let timestamp = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        let members = vec![AdminGroupMemberRow {
            user_id: Uuid::from_u128(3),
            username: "member".to_string(),
            email: "member@example.test".to_string(),
            added_at: timestamp,
        }];

        let response = group_detail_response(sample_group_row(), members);

        assert_eq!(response.id, Uuid::from_u128(1).to_string());
        assert_eq!(response.members.len(), 1);
        assert_eq!(response.members[0].user_id, Uuid::from_u128(3).to_string());
        assert_eq!(response.members[0].username, "member");
        assert_eq!(response.members[0].email, "member@example.test");
        assert_eq!(response.members[0].added_at, timestamp);
    }

    #[test]
    fn group_errors_map_to_expected_api_errors() {
        match create_group_error(AdminGroupCreateError::NameConflict) {
            AppError::Conflict(message) => {
                assert_eq!(message, "A group with that name already exists")
            }
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match update_group_error(AdminGroupUpdateError::NotFound) {
            AppError::NotFound(message) => assert_eq!(message, "Group not found"),
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match update_group_error(AdminGroupUpdateError::EmptyName) {
            AppError::BadRequest(message) => {
                assert_eq!(message, "Group name must not be empty")
            }
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match update_group_error(AdminGroupUpdateError::NameConflict) {
            AppError::Conflict(message) => {
                assert_eq!(message, "A group with that name already exists")
            }
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match create_group_error(AdminGroupCreateError::Database(sqlx::Error::RowNotFound)) {
            AppError::Internal(_) => {}
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match update_group_error(AdminGroupUpdateError::Database(sqlx::Error::RowNotFound)) {
            AppError::Internal(_) => {}
            other => panic!("unexpected error mapping: {other:?}"),
        }
    }
}
