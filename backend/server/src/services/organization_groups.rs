//! Tenant-scoped organization group queries.

use crate::services::organization_administrators::{
    insert_scoped_admin_action, lock_and_check_active_grant,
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
