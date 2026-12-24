//! Bounded tenant administration for explicitly granted organization admins.
pub mod invitations;

use crate::{
    handlers::{
        admin::{
            admin_bad_request, admin_conflict, admin_internal_error, admin_not_found,
            request_correlation_id,
        },
        AppError, OrganizationAdmin,
    },
    services::{
        organization_administrators,
        organization_groups::{self, list_groups},
        organization_invitations::{self, BulkInviteInput},
        organization_users::{self, OrganizationUserStatus},
    },
    AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Deserialize, utoipa::ToSchema, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageQuery {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub search: Option<String>,
    pub status: Option<String>,
}
#[derive(Debug, Deserialize, utoipa::ToSchema, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PaginationQuery {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}
#[derive(Debug, Deserialize, utoipa::ToSchema, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct GroupMemberQuery {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub search: Option<String>,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OrgUser {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub disabled_at: Option<chrono::DateTime<chrono::Utc>>,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Member {
    pub user_id: Uuid,
    pub username: String,
    pub email: String,
    pub added_at: chrono::DateTime<chrono::Utc>,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OrgUsers {
    pub users: Vec<OrgUser>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OrgGroups {
    pub groups: Vec<Group>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OrgMembers {
    pub members: Vec<Member>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct GroupInput {
    pub name: String,
    pub description: Option<String>,
}
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct MemberInput {
    pub user_id: Uuid,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub archived_at: Option<chrono::DateTime<chrono::Utc>>,
    pub member_count: i64,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct GroupDetail {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub archived_at: Option<chrono::DateTime<chrono::Utc>>,
    pub members: Vec<Member>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateGroupInput {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_nullable_string")]
    pub description: Option<Option<String>>,
    pub archived: Option<bool>,
}

pub(crate) fn deserialize_present_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

fn pagination(page: Option<i64>, per_page: Option<i64>) -> Result<(i64, i64, i64), AppError> {
    let page = page.unwrap_or(1).max(1);
    let per_page = per_page.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1)
        .checked_mul(per_page)
        .filter(|offset| *offset <= 100_000)
        .ok_or_else(|| admin_bad_request("Page exceeds the supported range"))?;
    Ok((page, per_page, offset))
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AuditEvent {
    pub id: Uuid,
    pub actor_id: Option<Uuid>,
    pub occurred_at: chrono::DateTime<chrono::Utc>,
    pub action_type: String,
    pub target_type: Option<String>,
    pub target_id: Option<Uuid>,
    pub detail: serde_json::Value,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AuditPage {
    pub entries: Vec<AuditEvent>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OrganizationAdminCapability {
    pub allowed: bool,
}

/// Live authorization probe for the organization-administration shell.
/// The extractor resolves the active tenant grant from PostgreSQL on each request.
#[utoipa::path(
    get,
    path = "/api/v1/organization-admin/capability",
    tag = "Organization Admin",
    responses(
        (status = 200, body = OrganizationAdminCapability),
        (status = 403, body = crate::handlers::ErrorResponse)
    )
)]
pub async fn capability(
    OrganizationAdmin { .. }: OrganizationAdmin,
) -> Json<OrganizationAdminCapability> {
    Json(OrganizationAdminCapability { allowed: true })
}

const MAX_BULK_INVITES: usize = 100;
const MAX_BULK_INVITE_DELIVERY_CONCURRENCY: usize = 10;
// shortcut: this cap is per process; use a shared queue for fleet-wide delivery coordination.
static BULK_INVITE_DELIVERY_SEMAPHORE: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(MAX_BULK_INVITE_DELIVERY_CONCURRENCY);

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct BulkInviteRequest {
    pub dry_run: bool,
    pub users: Vec<BulkInviteUser>,
}

#[derive(Debug, Deserialize, validator::Validate, utoipa::ToSchema)]
pub struct BulkInviteUser {
    #[validate(email)]
    pub email: String,
    pub display_name: String,
    #[serde(default)]
    pub group_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct BulkInviteRow {
    pub row: usize,
    pub outcome: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct BulkInviteResponse {
    pub dry_run: bool,
    pub rows: Vec<BulkInviteRow>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct OffboardUsersRequest {
    pub dry_run: bool,
    pub user_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OffboardUserRow {
    pub user_id: Uuid,
    pub outcome: String,
    pub shares_revoked: u64,
    pub group_memberships_removed: u64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OffboardUsersResponse {
    pub dry_run: bool,
    pub rows: Vec<OffboardUserRow>,
}

#[utoipa::path(get, path="/api/v1/organization-admin/users", params(PageQuery), responses((status=200, body=OrgUsers)))]
pub async fn users(
    State(s): State<AppState>,
    OrganizationAdmin { tenant_id, .. }: OrganizationAdmin,
    Query(q): Query<PageQuery>,
) -> Result<Json<OrgUsers>, AppError> {
    let (page, per, off) = pagination(q.page, q.per_page)?;
    let status = OrganizationUserStatus::parse(q.status.as_deref().unwrap_or("all"))
        .ok_or_else(|| admin_bad_request("Invalid status"))?;
    let (total, rows) =
        organization_users::list(&s.db_pool, tenant_id, q.search.as_deref(), status, per, off)
            .await
            .map_err(db_error)?;
    Ok(Json(OrgUsers {
        users: rows
            .into_iter()
            .map(|r| OrgUser {
                id: r.id,
                username: r.username,
                email: r.email,
                display_name: r.display_name,
                disabled_at: r.disabled_at,
            })
            .collect(),
        total,
        page,
        per_page: per,
    }))
}
#[utoipa::path(get, path="/api/v1/organization-admin/users/{id}", params(("id"=Uuid,Path)), responses((status=200,body=OrgUser),(status=404)))]
pub async fn user(
    State(s): State<AppState>,
    OrganizationAdmin { tenant_id, .. }: OrganizationAdmin,
    Path(id): Path<Uuid>,
) -> Result<Json<OrgUser>, AppError> {
    let r = organization_users::get(&s.db_pool, tenant_id, id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_not_found("User not found"))?;
    Ok(Json(OrgUser {
        id: r.id,
        username: r.username,
        email: r.email,
        display_name: r.display_name,
        disabled_at: r.disabled_at,
    }))
}

/// Disable up to 100 tenant users. Active shares issued by or directly granted
/// to each user are revoked, and the user's group memberships are removed.
/// Group shares issued by others remain available to remaining group members.
#[utoipa::path(post, path="/api/v1/organization-admin/users/offboard", request_body=OffboardUsersRequest, responses((status=200, body=OffboardUsersResponse),(status=400),(status=403)))]
pub async fn offboard_users(
    State(state): State<AppState>,
    OrganizationAdmin {
        user_id: actor_id,
        tenant_id,
    }: OrganizationAdmin,
    headers: HeaderMap,
    Json(request): Json<OffboardUsersRequest>,
) -> Result<Json<OffboardUsersResponse>, AppError> {
    if request.user_ids.is_empty() || request.user_ids.len() > MAX_BULK_INVITES {
        return Err(admin_bad_request("Provide between 1 and 100 user IDs"));
    }
    let dry_run = request.dry_run;
    let rows = organization_users::offboard(
        &state.db_pool,
        &state.note_service,
        tenant_id,
        actor_id,
        request.user_ids,
        dry_run,
        request_correlation_id(&headers),
    )
    .await
    .map_err(db_error)?;

    Ok(Json(OffboardUsersResponse {
        dry_run,
        rows: rows
            .into_iter()
            .map(|row| OffboardUserRow {
                user_id: row.user_id,
                outcome: row.outcome.as_str().to_string(),
                shares_revoked: row.shares_revoked,
                group_memberships_removed: row.group_memberships_removed,
            })
            .collect(),
    }))
}

#[utoipa::path(get,path="/api/v1/organization-admin/groups",params(PaginationQuery),responses((status=200,body=OrgGroups)))]
pub async fn groups(
    State(s): State<AppState>,
    OrganizationAdmin { tenant_id, .. }: OrganizationAdmin,
    Query(q): Query<PaginationQuery>,
) -> Result<Json<OrgGroups>, AppError> {
    let (page, per_page, offset) = pagination(q.page, q.per_page)?;
    let (total, groups) = list_groups(&s.db_pool, tenant_id, per_page, offset)
        .await
        .map_err(db_error)?;
    Ok(Json(OrgGroups {
        groups: groups
            .into_iter()
            .map(|x| Group {
                id: x.id,
                name: x.name,
                description: x.description,
                created_at: x.created_at,
                updated_at: x.updated_at,
                archived_at: x.archived_at,
                member_count: x.member_count,
            })
            .collect(),
        total,
        page,
        per_page,
    }))
}
#[utoipa::path(get,path="/api/v1/organization-admin/groups/{id}",params(("id"=Uuid,Path),GroupMemberQuery),responses((status=200,body=GroupDetail),(status=404)))]
pub async fn group(
    State(s): State<AppState>,
    OrganizationAdmin { tenant_id, .. }: OrganizationAdmin,
    Path(id): Path<Uuid>,
    Query(q): Query<GroupMemberQuery>,
) -> Result<Json<GroupDetail>, AppError> {
    let (page, per_page, offset) = pagination(q.page, q.per_page)?;
    let search = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|search| !search.is_empty())
        .map(|search| format!("%{search}%"));
    let (row, total, members) = organization_groups::get_organization_admin_group(
        &s.db_pool, tenant_id, id, &search, per_page, offset,
    )
    .await
    .map_err(db_error)?
    .ok_or_else(|| admin_not_found("Group not found"))?;
    Ok(Json(GroupDetail {
        id: row.0,
        name: row.1,
        description: row.2,
        archived_at: row.3,
        members: members
            .into_iter()
            .map(|m| Member {
                user_id: m.0,
                username: m.1,
                email: m.2,
                added_at: m.3,
            })
            .collect(),
        total,
        page,
        per_page,
    }))
}
#[utoipa::path(post,path="/api/v1/organization-admin/groups",request_body=GroupInput,responses((status=201,body=Group),(status=409)))]
pub async fn create_group(
    State(s): State<AppState>,
    OrganizationAdmin { user_id, tenant_id }: OrganizationAdmin,
    h: HeaderMap,
    Json(input): Json<GroupInput>,
) -> Result<(StatusCode, Json<Group>), AppError> {
    if input.name.trim().is_empty() {
        return Err(admin_bad_request("Group name must not be empty"));
    }
    let r = organization_groups::create_organization_admin_group(
        &s.db_pool,
        tenant_id,
        user_id,
        &input.name,
        &input.description,
        request_correlation_id(&h),
    )
    .await
    .map_err(group_db_error)?;
    Ok((
        StatusCode::CREATED,
        Json(Group {
            id: r.0,
            name: r.1,
            description: r.2,
            created_at: r.3,
            updated_at: r.4,
            archived_at: None,
            member_count: 0,
        }),
    ))
}
#[utoipa::path(patch,path="/api/v1/organization-admin/groups/{id}",params(("id"=Uuid,Path)),request_body=UpdateGroupInput,responses((status=200,body=Group),(status=404),(status=409)))]
pub async fn update_group(
    State(s): State<AppState>,
    OrganizationAdmin { user_id, tenant_id }: OrganizationAdmin,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<UpdateGroupInput>,
) -> Result<Json<Group>, AppError> {
    let (r, archive_changed, targets) = match organization_groups::update_organization_admin_group(
        &s.db_pool,
        tenant_id,
        user_id,
        id,
        input.name,
        input.description,
        input.archived,
        request_correlation_id(&h),
    )
    .await
    .map_err(group_db_error)?
    {
        organization_groups::OrganizationAdminGroupUpdateOutcome::Updated {
            row,
            archive_changed,
            targets,
        } => (row, archive_changed, targets),
        organization_groups::OrganizationAdminGroupUpdateOutcome::NotFound => {
            return Err(admin_not_found("Group not found"));
        }
        organization_groups::OrganizationAdminGroupUpdateOutcome::EmptyName => {
            return Err(admin_bad_request("Group name must not be empty"));
        }
    };
    let group = Group {
        id: r.0,
        name: r.1,
        description: r.2,
        created_at: r.3,
        updated_at: r.4,
        archived_at: r.5,
        member_count: r.6,
    };
    if archive_changed {
        crate::services::note_service::dispatch_share_target_acl_refresh(
            Arc::clone(&s.note_service),
            targets,
        );
    }
    Ok(Json(group))
}
#[utoipa::path(delete,path="/api/v1/organization-admin/groups/{id}",params(("id"=Uuid,Path)),responses((status=204),(status=404)))]
pub async fn delete_group(
    State(s): State<AppState>,
    OrganizationAdmin { user_id, tenant_id }: OrganizationAdmin,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let targets = match organization_groups::delete_organization_admin_group(
        &s.db_pool,
        tenant_id,
        user_id,
        id,
        request_correlation_id(&h),
    )
    .await
    .map_err(db_error)?
    {
        organization_groups::OrganizationAdminGroupDeleteOutcome::Deleted(targets) => targets,
        organization_groups::OrganizationAdminGroupDeleteOutcome::NotFound => {
            return Err(admin_not_found("Group not found"));
        }
    };
    crate::services::note_service::dispatch_share_target_acl_refresh(
        Arc::clone(&s.note_service),
        targets,
    );
    Ok(StatusCode::NO_CONTENT)
}
#[utoipa::path(get,path="/api/v1/organization-admin/groups/{id}/members",params(("id"=Uuid,Path),GroupMemberQuery),responses((status=200,body=OrgMembers)))]
pub async fn members(
    State(s): State<AppState>,
    OrganizationAdmin { tenant_id, .. }: OrganizationAdmin,
    Path(id): Path<Uuid>,
    Query(q): Query<GroupMemberQuery>,
) -> Result<Json<OrgMembers>, AppError> {
    let (page, per_page, offset) = pagination(q.page, q.per_page)?;
    let search = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|search| !search.is_empty())
        .map(|search| format!("%{search}%"));
    let (total, rows) = organization_groups::list_organization_admin_group_members(
        &s.db_pool, tenant_id, id, &search, per_page, offset,
    )
    .await
    .map_err(db_error)?
    .ok_or_else(|| admin_not_found("Group not found"))?;
    Ok(Json(OrgMembers {
        members: rows
            .into_iter()
            .map(|r| Member {
                user_id: r.0,
                username: r.1,
                email: r.2,
                added_at: r.3,
            })
            .collect(),
        total,
        page,
        per_page,
    }))
}
#[utoipa::path(post,path="/api/v1/organization-admin/groups/{id}/members",params(("id"=Uuid,Path)),request_body=MemberInput,responses((status=204),(status=404)))]
pub async fn add_member(
    State(s): State<AppState>,
    OrganizationAdmin { user_id, tenant_id }: OrganizationAdmin,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<MemberInput>,
) -> Result<StatusCode, AppError> {
    if input.user_id == user_id {
        return Err(AppError::forbidden(
            "Organization administrators cannot add themselves to groups",
        ));
    }
    match organization_groups::add_member_as_organization_admin(
        &s.db_pool,
        tenant_id,
        id,
        input.user_id,
        user_id,
        request_correlation_id(&h),
    )
    .await
    .map_err(db_error)?
    {
        organization_groups::OrganizationAdminMemberOutcome::Changed => {
            crate::services::note_service::dispatch_group_index_acl_refresh(
                Arc::clone(&s.note_service),
                id,
            );
            Ok(StatusCode::NO_CONTENT)
        }
        organization_groups::OrganizationAdminMemberOutcome::AdministratorRevoked => Err(
            AppError::forbidden("Organization administrator access required"),
        ),
        organization_groups::OrganizationAdminMemberOutcome::NotFound => {
            Err(admin_not_found("Group or user not found"))
        }
        organization_groups::OrganizationAdminMemberOutcome::AlreadyMember => {
            Err(admin_conflict("User is already a member of this group"))
        }
    }
}
#[utoipa::path(delete,path="/api/v1/organization-admin/groups/{id}/members/{user_id}",params(("id"=Uuid,Path),("user_id"=Uuid,Path)),responses((status=204),(status=404)))]
pub async fn remove_member(
    State(s): State<AppState>,
    OrganizationAdmin {
        user_id: actor,
        tenant_id,
    }: OrganizationAdmin,
    h: HeaderMap,
    Path((id, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, AppError> {
    match organization_groups::remove_member_as_organization_admin(
        &s.db_pool,
        tenant_id,
        id,
        user,
        actor,
        request_correlation_id(&h),
    )
    .await
    .map_err(db_error)?
    {
        organization_groups::OrganizationAdminMemberOutcome::Changed => {
            crate::services::note_service::dispatch_group_index_acl_refresh(
                Arc::clone(&s.note_service),
                id,
            );
            Ok(StatusCode::NO_CONTENT)
        }
        organization_groups::OrganizationAdminMemberOutcome::AdministratorRevoked => Err(
            AppError::forbidden("Organization administrator access required"),
        ),
        organization_groups::OrganizationAdminMemberOutcome::NotFound => {
            Err(admin_not_found("Group, user, or membership not found"))
        }
        organization_groups::OrganizationAdminMemberOutcome::AlreadyMember => {
            Err(admin_conflict("User is already a member of this group"))
        }
    }
}

#[utoipa::path(get,path="/api/v1/organization-admin/audit",params(PaginationQuery),responses((status=200,body=AuditPage)))]
pub async fn audit(
    State(s): State<AppState>,
    OrganizationAdmin { tenant_id, .. }: OrganizationAdmin,
    Query(q): Query<PaginationQuery>,
) -> Result<Json<AuditPage>, AppError> {
    let (page, per, off) = pagination(q.page, q.per_page)?;
    let (total, rows) =
        organization_administrators::list_organization_admin_audit(&s.db_pool, tenant_id, per, off)
            .await
            .map_err(db_error)?;
    Ok(Json(AuditPage {
        entries: rows
            .into_iter()
            .map(|r| AuditEvent {
                id: r.0,
                actor_id: r.1,
                occurred_at: r.2,
                action_type: r.3.clone(),
                target_type: r.4,
                target_id: r.5,
                detail: super::admin::audit::project_audit_detail(
                    "admin_action",
                    &r.3,
                    &r.6.unwrap_or_else(|| json!({})),
                ),
            })
            .collect(),
        total,
        page,
        per_page: per,
    }))
}

fn db_error(e: sqlx::Error) -> AppError {
    tracing::error!("Organization admin database error: {e:?}");
    admin_internal_error("Database error")
}

fn group_db_error(error: organization_groups::OrganizationAdminGroupWriteError) -> AppError {
    match error {
        organization_groups::OrganizationAdminGroupWriteError::NameConflict => {
            admin_conflict("Group name is unavailable")
        }
        organization_groups::OrganizationAdminGroupWriteError::Database(error) => db_error(error),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/organization-admin/users/bulk",
    request_body = BulkInviteRequest,
    responses((status = 200, body = BulkInviteResponse), (status = 400), (status = 403))
)]
pub async fn bulk_invite_users(
    State(s): State<AppState>,
    OrganizationAdmin { user_id, tenant_id }: OrganizationAdmin,
    h: HeaderMap,
    Json(request): Json<BulkInviteRequest>,
) -> Result<Json<BulkInviteResponse>, AppError> {
    if request.users.is_empty() || request.users.len() > MAX_BULK_INVITES {
        return Err(admin_bad_request(
            "Batch must contain between 1 and 100 users",
        ));
    }

    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for (index, row) in request.users.iter().enumerate() {
        let email = row.email.trim().to_ascii_lowercase();
        let outcome = if !seen.insert(email) {
            "duplicate_in_request"
        } else {
            let mut conn = s.db_pool.acquire().await.map_err(db_error)?;
            bulk_invite_validation(&mut conn, tenant_id, row).await?
        };
        rows.push(BulkInviteRow {
            row: index + 1,
            outcome: outcome.to_string(),
        });
    }

    if request.dry_run {
        return Ok(Json(BulkInviteResponse {
            dry_run: true,
            rows,
        }));
    }

    let workflow = organization_invitations::active_bulk_invite_workflow(&s.db_pool)
        .await
        .map_err(db_error)?
        .ok_or_else(|| admin_bad_request("Invite workflow is not active"))?;
    let sender_name =
        organization_invitations::bulk_invite_sender_name(&s.db_pool, tenant_id, user_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| admin_not_found("Organization administrator not found"))?;

    let email_service = Arc::new(crate::services::EmailService::new(
        s.db_pool.clone(),
        s.secret_key.clone(),
    ));
    let correlation_id = request_correlation_id(&h);
    let delivery_results = run_bounded(
        request.users.into_iter().enumerate().collect(),
        MAX_BULK_INVITE_DELIVERY_CONCURRENCY,
        |(index, row)| {
            let initial_outcome = rows[index].outcome.clone();
            let email_service = Arc::clone(&email_service);
            let db_pool = s.db_pool.clone();
            let sender_name = sender_name.clone();
            let public_base_url = s.public_base_url.clone();
            let workflow = workflow.clone();
            async move {
                if !matches!(initial_outcome.as_str(), "ready" | "delivery_retry") {
                    return (index, initial_outcome);
                }
                let Ok(_permit) = BULK_INVITE_DELIVERY_SEMAPHORE.acquire().await else {
                    return (index, "apply_failed".to_string());
                };
                let email = row.email.trim().to_ascii_lowercase();
                let prepared = organization_invitations::prepare_bulk_invite(
                    &db_pool,
                    tenant_id,
                    user_id,
                    BulkInviteInput {
                        email: &row.email,
                        display_name: &row.display_name,
                        group_ids: &row.group_ids,
                    },
                    workflow.0,
                    index,
                    correlation_id,
                )
                .await;
                let (invite_id, token, is_new) = match prepared {
                    Ok(Ok(prepared)) => (prepared.invite_id, prepared.token, prepared.is_new),
                    Ok(Err(outcome)) => return (index, outcome.to_string()),
                    Err(error) => {
                        let commit_attempted = error.commit_attempted();
                        match &error {
                            organization_invitations::BulkInviteApplyError::Database(source)
                            | organization_invitations::BulkInviteApplyError::Commit(source) => {
                                tracing::error!(
                                    row = index + 1,
                                    ?source,
                                    "bulk invitation apply transaction failed"
                                );
                            }
                            _ => {
                                tracing::error!(
                                    row = index + 1,
                                    "bulk invitation apply transaction failed"
                                );
                            }
                        }
                        return (
                            index,
                            if commit_attempted {
                                "apply_pending"
                            } else {
                                "apply_failed"
                            }
                            .to_string(),
                        );
                    }
                };

                let invite_link =
                    format!("{}/invite/{token}", public_base_url.trim_end_matches('/'));
                let sent = email_service
                    .send_invite_email(
                        &sender_name,
                        row.display_name.trim(),
                        &email,
                        &invite_link,
                        workflow
                            .1
                            .as_deref()
                            .unwrap_or("You've been invited to RustShare"),
                        workflow.2.as_deref().unwrap_or(""),
                    )
                    .await
                    .is_ok();

                let delivery_recorded = organization_invitations::record_bulk_invite_delivery(
                    &db_pool,
                    tenant_id,
                    user_id,
                    invite_id,
                    sent,
                    correlation_id,
                )
                .await;
                let outcome = if delivery_recorded.is_err() {
                    tracing::error!(
                        row = index + 1,
                        "bulk invitation delivery status transaction failed"
                    );
                    "delivery_pending"
                } else if sent && is_new {
                    "invited"
                } else if sent {
                    "delivery_retried"
                } else {
                    "delivery_failed"
                };
                (index, outcome.to_string())
            }
        },
    )
    .await;

    for (index, outcome) in delivery_results {
        rows[index].outcome = outcome;
    }

    Ok(Json(BulkInviteResponse {
        dry_run: false,
        rows,
    }))
}

async fn run_bounded<T, F, Fut, R>(items: Vec<T>, limit: usize, f: F) -> Vec<R>
where
    F: FnMut(T) -> Fut,
    Fut: std::future::Future<Output = R>,
{
    use futures_util::StreamExt;

    futures_util::stream::iter(items.into_iter().map(f))
        .buffer_unordered(limit)
        .collect()
        .await
}

async fn bulk_invite_validation(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    row: &BulkInviteUser,
) -> Result<&'static str, AppError> {
    let input = BulkInviteInput {
        email: &row.email,
        display_name: &row.display_name,
        group_ids: &row.group_ids,
    };
    if let Some(outcome) = organization_invitations::bulk_invite_input_error(
        input.email,
        input.display_name,
        input.group_ids,
    ) {
        return Ok(outcome);
    }
    organization_invitations::validate_bulk_invite_persistence(conn, tenant_id, input)
        .await
        .map_err(db_error)
}

#[cfg(test)]
mod bulk_invite_delivery_tests {
    use super::{
        run_bounded, BULK_INVITE_DELIVERY_SEMAPHORE, MAX_BULK_INVITE_DELIVERY_CONCURRENCY,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn concurrent_batches_keep_bulk_invite_deliveries_globally_bounded() {
        let active = Arc::new(AtomicUsize::new(0));
        let maximum = Arc::new(AtomicUsize::new(0));
        let run_batch = |start| {
            let active = Arc::clone(&active);
            let maximum = Arc::clone(&maximum);
            run_bounded(
                (start..start + 100).collect(),
                MAX_BULK_INVITE_DELIVERY_CONCURRENCY,
                move |item| {
                    let active = Arc::clone(&active);
                    let maximum = Arc::clone(&maximum);
                    async move {
                        let _permit = BULK_INVITE_DELIVERY_SEMAPHORE.acquire().await.unwrap();
                        let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                        maximum.fetch_max(current, Ordering::SeqCst);
                        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                        active.fetch_sub(1, Ordering::SeqCst);
                        item
                    }
                },
            )
        };
        let (first, second) = tokio::join!(run_batch(0), run_batch(100));

        assert_eq!(first.len(), 100);
        assert_eq!(second.len(), 100);
        assert!(maximum.load(Ordering::SeqCst) > 1);
        assert!(maximum.load(Ordering::SeqCst) <= MAX_BULK_INVITE_DELIVERY_CONCURRENCY);
    }
}
