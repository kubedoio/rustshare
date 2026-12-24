//! Tenant-scoped organization group queries.

use crate::services::{
    note_service::{capture_group_share_targets, GroupShareTarget},
    organization_administrators::{insert_scoped_admin_action, lock_and_check_active_grant},
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) enum AddMemberOutcome {
    Added,
    GroupNotFound,
    UserNotFound,
    DifferentTenant,
    AlreadyMember,
}

pub(crate) enum RemoveMemberOutcome {
    Removed,
    GroupNotFound,
    UserNotFound,
    DifferentTenant,
    MembershipNotFound,
}

pub(crate) enum OrganizationAdminMemberOutcome {
    Changed,
    AdministratorRevoked,
    NotFound,
    AlreadyMember,
}

pub(crate) async fn add_member_as_organization_admin(
    pool: &PgPool,
    tenant_id: Uuid,
    group_id: Uuid,
    member_id: Uuid,
    actor_id: Uuid,
    correlation_id: Option<&str>,
) -> Result<OrganizationAdminMemberOutcome, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if !lock_and_check_active_grant(&mut tx, tenant_id, actor_id).await? {
        return Ok(OrganizationAdminMemberOutcome::AdministratorRevoked);
    }

    let target = sqlx::query(
        "SELECT g.id FROM user_groups g JOIN users u ON u.tenant_id = g.tenant_id
         WHERE g.id = $1 AND g.tenant_id = $2 AND g.archived_at IS NULL
           AND u.id = $3 FOR UPDATE OF g, u",
    )
    .bind(group_id)
    .bind(tenant_id)
    .bind(member_id)
    .fetch_optional(&mut *tx)
    .await?;
    if target.is_none() {
        return Ok(OrganizationAdminMemberOutcome::NotFound);
    }

    let inserted = sqlx::query(
        "INSERT INTO group_members (group_id, user_id, added_by)
         VALUES ($1, $2, $3) ON CONFLICT (group_id, user_id) DO NOTHING",
    )
    .bind(group_id)
    .bind(member_id)
    .bind(actor_id)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Ok(OrganizationAdminMemberOutcome::AlreadyMember);
    }

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "group.member_added",
        Some("group"),
        Some(group_id),
        json!({"user_id": member_id}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;

    Ok(OrganizationAdminMemberOutcome::Changed)
}

pub(crate) async fn remove_member_as_organization_admin(
    pool: &PgPool,
    tenant_id: Uuid,
    group_id: Uuid,
    member_id: Uuid,
    actor_id: Uuid,
    correlation_id: Option<&str>,
) -> Result<OrganizationAdminMemberOutcome, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if !lock_and_check_active_grant(&mut tx, tenant_id, actor_id).await? {
        return Ok(OrganizationAdminMemberOutcome::AdministratorRevoked);
    }

    let target = sqlx::query(
        "SELECT g.id FROM user_groups g JOIN users u ON u.tenant_id = g.tenant_id
         WHERE g.id = $1 AND g.tenant_id = $2 AND u.id = $3 FOR UPDATE OF g, u",
    )
    .bind(group_id)
    .bind(tenant_id)
    .bind(member_id)
    .fetch_optional(&mut *tx)
    .await?;
    if target.is_none() {
        return Ok(OrganizationAdminMemberOutcome::NotFound);
    }

    let removed = sqlx::query("DELETE FROM group_members WHERE group_id = $1 AND user_id = $2")
        .bind(group_id)
        .bind(member_id)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        return Ok(OrganizationAdminMemberOutcome::NotFound);
    }

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "group.member_removed",
        Some("group"),
        Some(group_id),
        json!({"user_id": member_id}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;

    Ok(OrganizationAdminMemberOutcome::Changed)
}

pub(crate) async fn add_member(
    pool: &PgPool,
    group_id: Uuid,
    user_id: Uuid,
    actor_id: Uuid,
    correlation_id: Option<&str>,
) -> Result<AddMemberOutcome, sqlx::Error> {
    let tenant_id: Option<Uuid> =
        sqlx::query_scalar("SELECT tenant_id FROM user_groups WHERE id = $1")
            .bind(group_id)
            .fetch_optional(pool)
            .await?;
    let Some(tenant_id) = tenant_id else {
        return Ok(AddMemberOutcome::GroupNotFound);
    };

    let user_tenant: Option<Uuid> = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
    let Some(user_tenant) = user_tenant else {
        return Ok(AddMemberOutcome::UserNotFound);
    };
    if user_tenant != tenant_id {
        return Ok(AddMemberOutcome::DifferentTenant);
    }

    let mut tx = pool.begin().await?;
    let result = sqlx::query(
        "INSERT INTO group_members (group_id, user_id, added_by)
         VALUES ($1, $2, $3)
         ON CONFLICT (group_id, user_id) DO NOTHING",
    )
    .bind(group_id)
    .bind(user_id)
    .bind(actor_id)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(AddMemberOutcome::AlreadyMember);
    }

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "group.member_added",
        Some("group"),
        Some(group_id),
        json!({"user_id": user_id}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;

    Ok(AddMemberOutcome::Added)
}

pub(crate) async fn remove_member(
    pool: &PgPool,
    group_id: Uuid,
    user_id: Uuid,
    actor_id: Uuid,
    correlation_id: Option<&str>,
) -> Result<RemoveMemberOutcome, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let tenant_id: Option<Uuid> =
        sqlx::query_scalar("SELECT tenant_id FROM user_groups WHERE id = $1 FOR UPDATE")
            .bind(group_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(tenant_id) = tenant_id else {
        return Ok(RemoveMemberOutcome::GroupNotFound);
    };

    let user_tenant: Option<Uuid> =
        sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(user_tenant) = user_tenant else {
        return Ok(RemoveMemberOutcome::UserNotFound);
    };
    if user_tenant != tenant_id {
        return Ok(RemoveMemberOutcome::DifferentTenant);
    }

    let result = sqlx::query("DELETE FROM group_members WHERE group_id = $1 AND user_id = $2")
        .bind(group_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 0 {
        return Ok(RemoveMemberOutcome::MembershipNotFound);
    }

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "group.member_removed",
        Some("group"),
        Some(group_id),
        json!({"user_id": user_id}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;

    Ok(RemoveMemberOutcome::Removed)
}

// ---------------------------------------------------------------------------
// Installation-admin group lifecycle persistence
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
pub(crate) struct AdminGroupRow {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) created_by: Option<Uuid>,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
    pub(crate) updated_at: chrono::DateTime<chrono::Utc>,
    pub(crate) member_count: i64,
}

#[derive(sqlx::FromRow)]
pub(crate) struct AdminGroupDetailRow {
    pub(crate) id: Uuid,
    pub(crate) tenant_id: Uuid,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) created_by: Option<Uuid>,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
    pub(crate) updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(sqlx::FromRow)]
pub(crate) struct AdminGroupMemberRow {
    pub(crate) user_id: Uuid,
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) added_at: chrono::DateTime<chrono::Utc>,
}

pub(crate) enum AdminGroupCreateError {
    Database(sqlx::Error),
    NameConflict,
}

pub(crate) enum AdminGroupUpdateError {
    Database(sqlx::Error),
    NotFound,
    EmptyName,
    NameConflict,
}

pub(crate) enum AdminGroupDeleteOutcome {
    Deleted(Vec<GroupShareTarget>),
    NotFound,
}

fn is_group_name_conflict(error: &sqlx::Error) -> bool {
    matches!(
        error,
        sqlx::Error::Database(db_error) if db_error.constraint() == Some("user_groups_name_key")
    )
}

/// List groups for the installation-admin endpoint. Installation admins may
/// inspect groups across organizations, matching the existing endpoint
/// contract; archived groups are returned as before.
pub(crate) async fn list_admin_groups(pool: &PgPool) -> Result<Vec<AdminGroupRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminGroupRow>(
        r#"
        SELECT
            g.id,
            g.name,
            g.description,
            g.created_by,
            g.created_at,
            g.updated_at,
            COUNT(m.id) AS member_count
        FROM user_groups g
        LEFT JOIN group_members m ON m.group_id = g.id
        GROUP BY g.id
        ORDER BY g.created_at DESC
        "#,
    )
    .fetch_all(pool)
    .await
}

/// Create a group in the explicitly resolved organization and record the audit
/// event in the same transaction. Audit failures roll the insert back.
pub(crate) async fn create_admin_group(
    pool: &PgPool,
    tenant_id: Uuid,
    actor_id: Uuid,
    name: &str,
    description: Option<&str>,
    correlation_id: Option<&str>,
) -> Result<AdminGroupDetailRow, AdminGroupCreateError> {
    let new_id = Uuid::new_v4();
    // AR-01 (ADR-0040 D4, ADR-0043 D-D2 I1): the caller resolves the
    // organization explicitly and it is bound on the INSERT; the nil column
    // default is never the effective source of a new row.
    let mut tx = pool
        .begin()
        .await
        .map_err(AdminGroupCreateError::Database)?;
    let row = sqlx::query_as::<_, AdminGroupDetailRow>(
        r#"
        INSERT INTO user_groups (id, name, description, created_by, tenant_id)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id, tenant_id, name, description, created_by, created_at, updated_at
        "#,
    )
    .bind(new_id)
    .bind(name)
    .bind(description)
    .bind(actor_id)
    .bind(tenant_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| {
        if is_group_name_conflict(&error) {
            AdminGroupCreateError::NameConflict
        } else {
            AdminGroupCreateError::Database(error)
        }
    })?;

    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "group.created",
        Some("group"),
        Some(new_id),
        json!({"name": name}),
        correlation_id,
    )
    .await
    .map_err(AdminGroupCreateError::Database)?;
    tx.commit().await.map_err(AdminGroupCreateError::Database)?;
    Ok(row)
}

/// Fetch one group and its roster for the installation-admin endpoint. The
/// legacy endpoint does not filter archived groups and does not tenant-filter
/// the roster beyond the stored group id.
pub(crate) async fn get_admin_group_detail(
    pool: &PgPool,
    group_id: Uuid,
) -> Result<Option<(AdminGroupDetailRow, Vec<AdminGroupMemberRow>)>, sqlx::Error> {
    let row = sqlx::query_as::<_, AdminGroupDetailRow>(
        "SELECT id, tenant_id, name, description, created_by, created_at, updated_at
         FROM user_groups WHERE id = $1",
    )
    .bind(group_id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };

    let members = sqlx::query_as::<_, AdminGroupMemberRow>(
        r#"
        SELECT u.id AS user_id, u.username, u.email, m.added_at
        FROM group_members m
        JOIN users u ON u.id = m.user_id
        WHERE m.group_id = $1
        ORDER BY m.added_at ASC
        "#,
    )
    .bind(group_id)
    .fetch_all(pool)
    .await?;
    Ok(Some((row, members)))
}

/// Update a group and write its audit event in one transaction, binding the
/// audit to the group's stored organization. `archived_at` is intentionally
/// left untouched, preserving archived groups for this endpoint.
pub(crate) async fn update_admin_group(
    pool: &PgPool,
    group_id: Uuid,
    actor_id: Uuid,
    name: Option<String>,
    description: Option<String>,
    correlation_id: Option<&str>,
) -> Result<(AdminGroupDetailRow, i64), AdminGroupUpdateError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(AdminGroupUpdateError::Database)?;
    // Fetch current group.
    let current = sqlx::query_as::<_, AdminGroupDetailRow>(
        "SELECT id, tenant_id, name, description, created_by, created_at, updated_at
         FROM user_groups WHERE id = $1",
    )
    .bind(group_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(AdminGroupUpdateError::Database)?
    .ok_or(AdminGroupUpdateError::NotFound)?;

    let new_name = name.as_deref().unwrap_or(&current.name).to_string();
    if new_name.trim().is_empty() {
        return Err(AdminGroupUpdateError::EmptyName);
    }
    // description: None means "keep current"; Some(None) not possible with this type,
    // so we use Option<String>: None = keep, Some(v) = set (including clearing to empty).
    let new_description = match &description {
        Some(value) => Some(value.clone()),
        None => current.description.clone(),
    };

    let updated = sqlx::query_as::<_, AdminGroupDetailRow>(
        r#"
        UPDATE user_groups
        SET name = $2, description = $3, updated_at = NOW()
        WHERE id = $1
        RETURNING id, tenant_id, name, description, created_by, created_at, updated_at
        "#,
    )
    .bind(group_id)
    .bind(&new_name)
    .bind(&new_description)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| {
        if is_group_name_conflict(&error) {
            AdminGroupUpdateError::NameConflict
        } else {
            AdminGroupUpdateError::Database(error)
        }
    })?
    .ok_or(AdminGroupUpdateError::NotFound)?;

    insert_scoped_admin_action(
        &mut tx,
        current.tenant_id,
        actor_id,
        "group.updated",
        Some("group"),
        Some(group_id),
        json!({"name": updated.name}),
        correlation_id,
    )
    .await
    .map_err(AdminGroupUpdateError::Database)?;
    tx.commit().await.map_err(AdminGroupUpdateError::Database)?;

    let member_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM group_members WHERE group_id = $1")
            .bind(group_id)
            .fetch_one(pool)
            .await
            .map_err(AdminGroupUpdateError::Database)?;
    Ok((updated, member_count))
}

/// Lock and delete a group, capture its share targets for a post-commit ACL
/// refresh, and record the audit event in the same transaction. The audit is
/// bound to the group's stored organization.
pub(crate) async fn delete_admin_group(
    pool: &PgPool,
    group_id: Uuid,
    actor_id: Uuid,
    correlation_id: Option<&str>,
) -> Result<AdminGroupDeleteOutcome, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Lock the row so the audit event and deletion describe the same group.
    let row = sqlx::query_as::<_, AdminGroupDetailRow>(
        "SELECT id, tenant_id, name, description, created_by, created_at, updated_at
         FROM user_groups WHERE id = $1 FOR UPDATE",
    )
    .bind(group_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(AdminGroupDeleteOutcome::NotFound);
    };

    // AR-04: capture the refresh targets while the group row lock is held, so
    // a concurrent share creation cannot commit a grant the capture misses.
    // The shares themselves cascade away on the delete below.
    let targets = capture_group_share_targets(&mut tx, group_id).await?;

    // CASCADE on group_members handles membership rows.
    sqlx::query!("DELETE FROM user_groups WHERE id = $1", group_id)
        .execute(&mut *tx)
        .await?;

    insert_scoped_admin_action(
        &mut tx,
        row.tenant_id,
        actor_id,
        "group.deleted",
        Some("group"),
        Some(group_id),
        json!({"name": row.name}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;
    Ok(AdminGroupDeleteOutcome::Deleted(targets))
}

#[derive(sqlx::FromRow)]
pub(crate) struct UserGroupSummary {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
    pub(crate) member_count: i64,
}

#[derive(sqlx::FromRow)]
pub(crate) struct UserGroupMember {
    pub(crate) user_id: Uuid,
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) added_at: chrono::DateTime<chrono::Utc>,
}

pub(crate) struct UserGroupDetail {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
}

pub(crate) enum UserGroupDetailOutcome {
    Found {
        group: UserGroupDetail,
        members: Vec<UserGroupMember>,
    },
    NotFound,
    NotMember,
}

pub(crate) async fn list_my_groups(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    limit: i64,
    offset: i64,
) -> Result<Vec<UserGroupSummary>, sqlx::Error> {
    sqlx::query_as::<_, UserGroupSummary>(
        r#"
        SELECT
            g.id,
            g.name,
            g.description,
            g.created_at,
            COUNT(u2.id) AS member_count
        FROM user_groups g
        JOIN group_members m ON m.group_id = g.id
        LEFT JOIN group_members m2 ON m2.group_id = g.id
        LEFT JOIN users u2 ON u2.id = m2.user_id AND u2.tenant_id = g.tenant_id
        WHERE m.user_id = $1
          AND g.tenant_id = $2
          AND g.archived_at IS NULL
        GROUP BY g.id
        ORDER BY g.name ASC
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(user_id)
    .bind(tenant_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub(crate) async fn get_my_group(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    group_id: Uuid,
) -> Result<UserGroupDetailOutcome, sqlx::Error> {
    // Get group details, scoped to the requester's organization. A group from
    // another organization must be indistinguishable from a missing one
    // (fail-closed), so both return NotFound here.
    let group = sqlx::query_as::<_, (Uuid, String, Option<String>, chrono::DateTime<chrono::Utc>)>(
        "SELECT id, name, description, created_at FROM user_groups WHERE id = $1 AND tenant_id = $2 AND archived_at IS NULL",
    )
    .bind(group_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    let Some((id, name, description, created_at)) = group else {
        return Ok(UserGroupDetailOutcome::NotFound);
    };

    // Verify the user is a member of this (same-organization) group.
    let is_member = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_id = $1 AND user_id = $2)",
    )
    .bind(group_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    if !is_member {
        return Ok(UserGroupDetailOutcome::NotMember);
    }

    // Get members, scoped to the requester's organization: a legacy
    // mismatched membership row must not leak a foreign user into the roster.
    let members = sqlx::query_as::<_, UserGroupMember>(
        r#"
        SELECT u.id AS user_id, u.username, u.email, m.added_at
        FROM group_members m
        JOIN users u ON u.id = m.user_id
        WHERE m.group_id = $1
          AND u.tenant_id = $2
        ORDER BY m.added_at ASC
        "#,
    )
    .bind(group_id)
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    Ok(UserGroupDetailOutcome::Found {
        group: UserGroupDetail {
            id,
            name,
            description,
            created_at,
        },
        members,
    })
}

pub(crate) async fn group_name(
    pool: &PgPool,
    tenant_id: Uuid,
    group_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>("SELECT name FROM user_groups WHERE id = $1 AND tenant_id = $2")
        .bind(group_id)
        .bind(tenant_id)
        .fetch_optional(pool)
        .await
}

#[derive(sqlx::FromRow)]
pub(crate) struct GroupShareSummary {
    pub(crate) share_id: Uuid,
    pub(crate) group_id: Uuid,
    pub(crate) group_name: String,
    pub(crate) permission: String,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
}

pub(crate) enum GroupShareListOutcome {
    Forbidden,
    Shares(Vec<GroupShareSummary>),
}

pub(crate) async fn list_file_group_shares(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    file_id: Uuid,
) -> Result<GroupShareListOutcome, sqlx::Error> {
    let has_permission = sqlx::query_scalar::<_, bool>(
        r#"
        SELECT
            EXISTS(SELECT 1 FROM files WHERE id = $1 AND tenant_id = $3)
            AND EXISTS(
                SELECT 1 FROM files WHERE id = $1 AND owner_id = $2
                UNION
                SELECT 1 FROM shares
                WHERE file_id = $1
                  AND recipient_user_id = $2
                  AND permissions = 'Admin'
                  AND revoked_at IS NULL
                  AND tenant_id = $3
                UNION
                SELECT 1 FROM shares s
                JOIN user_groups g ON g.id = s.recipient_group_id AND g.tenant_id = $3
                JOIN group_members ugm ON ugm.group_id = s.recipient_group_id
                WHERE s.file_id = $1
                  AND ugm.user_id = $2
                  AND s.permissions = 'Admin'
                  AND s.revoked_at IS NULL
                  AND s.tenant_id = $3
            )
        "#,
    )
    .bind(file_id)
    .bind(user_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    if !has_permission {
        return Ok(GroupShareListOutcome::Forbidden);
    }

    let shares = sqlx::query_as::<_, GroupShareSummary>(
        r#"
        SELECT s.id AS share_id, g.id AS group_id, g.name AS group_name,
               s.permissions AS permission, s.created_at
        FROM shares s
        JOIN user_groups g ON g.id = s.recipient_group_id AND g.tenant_id = $2
        WHERE s.file_id = $1
          AND s.recipient_group_id IS NOT NULL
          AND s.revoked_at IS NULL
          AND s.tenant_id = $2
        ORDER BY s.created_at ASC
        "#,
    )
    .bind(file_id)
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    Ok(GroupShareListOutcome::Shares(shares))
}

pub(crate) async fn list_folder_group_shares(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    folder_id: Uuid,
) -> Result<GroupShareListOutcome, sqlx::Error> {
    let has_permission = sqlx::query_scalar::<_, bool>(
        r#"
        SELECT
            EXISTS(SELECT 1 FROM folders WHERE id = $1 AND tenant_id = $3)
            AND EXISTS(
                SELECT 1 FROM folders WHERE id = $1 AND owner_id = $2
                UNION
                SELECT 1 FROM shares
                WHERE folder_id = $1
                  AND recipient_user_id = $2
                  AND permissions = 'Admin'
                  AND revoked_at IS NULL
                  AND tenant_id = $3
                UNION
                SELECT 1 FROM shares s
                JOIN user_groups g ON g.id = s.recipient_group_id AND g.tenant_id = $3
                JOIN group_members ugm ON ugm.group_id = s.recipient_group_id
                WHERE s.folder_id = $1
                  AND ugm.user_id = $2
                  AND s.permissions = 'Admin'
                  AND s.revoked_at IS NULL
                  AND s.tenant_id = $3
            )
        "#,
    )
    .bind(folder_id)
    .bind(user_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    if !has_permission {
        return Ok(GroupShareListOutcome::Forbidden);
    }

    let shares = sqlx::query_as::<_, GroupShareSummary>(
        r#"
        SELECT s.id AS share_id, g.id AS group_id, g.name AS group_name,
               s.permissions AS permission, s.created_at
        FROM shares s
        JOIN user_groups g ON g.id = s.recipient_group_id AND g.tenant_id = $2
        WHERE s.folder_id = $1
          AND s.recipient_group_id IS NOT NULL
          AND s.revoked_at IS NULL
          AND s.tenant_id = $2
        ORDER BY s.created_at ASC
        "#,
    )
    .bind(folder_id)
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    Ok(GroupShareListOutcome::Shares(shares))
}

#[derive(sqlx::FromRow)]
pub(crate) struct OrganizationGroupSummary {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
    pub(crate) updated_at: chrono::DateTime<chrono::Utc>,
    pub(crate) archived_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(crate) member_count: i64,
}

pub(crate) async fn list_groups(
    pool: &PgPool,
    tenant_id: Uuid,
    limit: i64,
    offset: i64,
) -> Result<(i64, Vec<OrganizationGroupSummary>), sqlx::Error> {
    let total = sqlx::query_scalar("SELECT COUNT(*) FROM user_groups WHERE tenant_id = $1")
        .bind(tenant_id)
        .fetch_one(pool)
        .await?;
    let groups = if offset >= total {
        Vec::new()
    } else {
        sqlx::query_as::<_, OrganizationGroupSummary>(
            "SELECT g.id, g.name, g.description, g.created_at, g.updated_at, g.archived_at,
                    count(u.id) AS member_count
             FROM user_groups g
             LEFT JOIN group_members m ON m.group_id = g.id
             LEFT JOIN users u ON u.id = m.user_id AND u.tenant_id = g.tenant_id
             WHERE g.tenant_id = $1
             GROUP BY g.id
             ORDER BY g.created_at DESC
             LIMIT $2 OFFSET $3",
        )
        .bind(tenant_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?
    };
    Ok((total, groups))
}

pub(crate) type OrganizationAdminGroupDetailRow = (
    Uuid,
    String,
    Option<String>,
    Option<chrono::DateTime<chrono::Utc>>,
);
pub(crate) type OrganizationAdminMemberRow = (Uuid, String, String, chrono::DateTime<chrono::Utc>);
pub(crate) type OrganizationAdminGroupInsertRow = (
    Uuid,
    String,
    Option<String>,
    chrono::DateTime<chrono::Utc>,
    chrono::DateTime<chrono::Utc>,
);
pub(crate) type OrganizationAdminGroupUpdateRow = (
    Uuid,
    String,
    Option<String>,
    chrono::DateTime<chrono::Utc>,
    chrono::DateTime<chrono::Utc>,
    Option<chrono::DateTime<chrono::Utc>>,
    i64,
);

pub(crate) enum OrganizationAdminGroupWriteError {
    Database(sqlx::Error),
    NameConflict,
}

impl From<sqlx::Error> for OrganizationAdminGroupWriteError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

fn organization_admin_group_write_error(error: sqlx::Error) -> OrganizationAdminGroupWriteError {
    if is_group_name_conflict(&error) {
        OrganizationAdminGroupWriteError::NameConflict
    } else {
        OrganizationAdminGroupWriteError::Database(error)
    }
}

pub(crate) enum OrganizationAdminGroupUpdateOutcome {
    Updated {
        row: OrganizationAdminGroupUpdateRow,
        archive_changed: bool,
        targets: Vec<GroupShareTarget>,
    },
    NotFound,
    EmptyName,
}

pub(crate) enum OrganizationAdminGroupDeleteOutcome {
    Deleted(Vec<GroupShareTarget>),
    NotFound,
}

pub(crate) async fn get_organization_admin_group(
    pool: &PgPool,
    tenant_id: Uuid,
    group_id: Uuid,
    search: &Option<String>,
    limit: i64,
    offset: i64,
) -> Result<
    Option<(
        OrganizationAdminGroupDetailRow,
        i64,
        Vec<OrganizationAdminMemberRow>,
    )>,
    sqlx::Error,
> {
    let row = sqlx::query_as::<_, OrganizationAdminGroupDetailRow>(
        "SELECT id,name,description,archived_at FROM user_groups WHERE id=$1 AND tenant_id=$2",
    )
    .bind(group_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let (total, members) =
        organization_admin_members(pool, tenant_id, group_id, search, limit, offset).await?;
    Ok(Some((row, total, members)))
}

async fn organization_admin_members(
    pool: &PgPool,
    tenant_id: Uuid,
    group_id: Uuid,
    search: &Option<String>,
    limit: i64,
    offset: i64,
) -> Result<(i64, Vec<OrganizationAdminMemberRow>), sqlx::Error> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM group_members m JOIN users u ON u.id=m.user_id WHERE m.group_id=$1 AND u.tenant_id=$2 AND ($3::text IS NULL OR u.username ILIKE $3 OR u.email ILIKE $3)")
        .bind(group_id).bind(tenant_id).bind(search).fetch_one(pool).await?;
    let members = if offset >= total {
        Vec::new()
    } else {
        sqlx::query_as::<_, OrganizationAdminMemberRow>("SELECT u.id,u.username,u.email,m.added_at FROM group_members m JOIN users u ON u.id=m.user_id WHERE m.group_id=$1 AND u.tenant_id=$2 AND ($3::text IS NULL OR u.username ILIKE $3 OR u.email ILIKE $3) ORDER BY m.added_at,u.id LIMIT $4 OFFSET $5")
            .bind(group_id).bind(tenant_id).bind(search).bind(limit).bind(offset).fetch_all(pool).await?
    };
    Ok((total, members))
}

pub(crate) async fn list_organization_admin_group_members(
    pool: &PgPool,
    tenant_id: Uuid,
    group_id: Uuid,
    search: &Option<String>,
    limit: i64,
    offset: i64,
) -> Result<Option<(i64, Vec<OrganizationAdminMemberRow>)>, sqlx::Error> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_groups WHERE id=$1 AND tenant_id=$2)")
            .bind(group_id)
            .bind(tenant_id)
            .fetch_one(pool)
            .await?;
    if !exists {
        return Ok(None);
    }
    organization_admin_members(pool, tenant_id, group_id, search, limit, offset)
        .await
        .map(Some)
}

pub(crate) async fn create_organization_admin_group(
    pool: &PgPool,
    tenant_id: Uuid,
    actor_id: Uuid,
    name: &str,
    description: &Option<String>,
    correlation_id: Option<&str>,
) -> Result<OrganizationAdminGroupInsertRow, OrganizationAdminGroupWriteError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query_as::<_, OrganizationAdminGroupInsertRow>("INSERT INTO user_groups(id,name,description,created_by,tenant_id) VALUES(gen_random_uuid(),$1,$2,$3,$4) RETURNING id,name,description,created_at,updated_at").bind(name).bind(description).bind(actor_id).bind(tenant_id).fetch_one(&mut *tx).await.map_err(organization_admin_group_write_error)?;
    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "group.created",
        Some("group"),
        Some(row.0),
        json!({"name":row.1}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;
    Ok(row)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn update_organization_admin_group(
    pool: &PgPool,
    tenant_id: Uuid,
    actor_id: Uuid,
    group_id: Uuid,
    name: Option<String>,
    description: Option<Option<String>>,
    archived: Option<bool>,
    correlation_id: Option<&str>,
) -> Result<OrganizationAdminGroupUpdateOutcome, OrganizationAdminGroupWriteError> {
    let mut tx = pool.begin().await?;
    let current = sqlx::query_as::<_, (String, Option<String>, Option<chrono::DateTime<chrono::Utc>>)>(
        "SELECT name,description,archived_at FROM user_groups WHERE id=$1 AND tenant_id=$2 FOR UPDATE",
    )
    .bind(group_id)
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(current) = current else {
        return Ok(OrganizationAdminGroupUpdateOutcome::NotFound);
    };
    let name = name.unwrap_or(current.0);
    if name.trim().is_empty() {
        return Ok(OrganizationAdminGroupUpdateOutcome::EmptyName);
    }
    let description = description.unwrap_or(current.1);
    let archive_changed = archived.is_some_and(|archived| archived != current.2.is_some());
    let targets = if archive_changed {
        capture_group_share_targets(&mut tx, group_id).await?
    } else {
        Vec::new()
    };
    let row = sqlx::query_as::<_, OrganizationAdminGroupUpdateRow>("UPDATE user_groups g SET name=$3,description=$4,archived_at=CASE WHEN $5::boolean IS NULL THEN g.archived_at WHEN $5 THEN now() ELSE NULL END,updated_at=now() WHERE g.id=$1 AND g.tenant_id=$2 RETURNING g.id,g.name,g.description,g.created_at,g.updated_at,g.archived_at,(SELECT count(*) FROM group_members m JOIN users u ON u.id=m.user_id AND u.tenant_id=$2 WHERE m.group_id=g.id)").bind(group_id).bind(tenant_id).bind(name).bind(description).bind(archived).fetch_one(&mut *tx).await.map_err(organization_admin_group_write_error)?;
    let action = if archive_changed {
        if archived == Some(true) {
            "group.archived"
        } else {
            "group.restored"
        }
    } else {
        "group.updated"
    };
    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        action,
        Some("group"),
        Some(group_id),
        json!({"name":row.1,"archived":row.5.is_some()}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;
    Ok(OrganizationAdminGroupUpdateOutcome::Updated {
        row,
        archive_changed,
        targets,
    })
}

pub(crate) async fn delete_organization_admin_group(
    pool: &PgPool,
    tenant_id: Uuid,
    actor_id: Uuid,
    group_id: Uuid,
    correlation_id: Option<&str>,
) -> Result<OrganizationAdminGroupDeleteOutcome, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let name: Option<String> =
        sqlx::query_scalar("SELECT name FROM user_groups WHERE id=$1 AND tenant_id=$2 FOR UPDATE")
            .bind(group_id)
            .bind(tenant_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(name) = name else {
        return Ok(OrganizationAdminGroupDeleteOutcome::NotFound);
    };
    let targets = capture_group_share_targets(&mut tx, group_id).await?;
    sqlx::query("DELETE FROM user_groups WHERE id=$1 AND tenant_id=$2")
        .bind(group_id)
        .bind(tenant_id)
        .execute(&mut *tx)
        .await?;
    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "group.deleted",
        Some("group"),
        Some(group_id),
        json!({"name":name}),
        correlation_id,
    )
    .await?;
    tx.commit().await?;
    Ok(OrganizationAdminGroupDeleteOutcome::Deleted(targets))
}
