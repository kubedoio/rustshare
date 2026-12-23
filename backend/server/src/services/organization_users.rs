//! Tenant-scoped organization user listing, read, and offboarding persistence.

use crate::{
    services::{
        note_service::{dispatch_group_index_acl_refresh, NoteService},
        organization_administrators::{
            insert_scoped_admin_action, lock_tenant_admin_grants,
            removal_would_leave_no_enabled_admin, revoke_for_lifecycle,
        },
    },
    user_disable::{set_user_disabled_at, DisableUserTarget},
};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(crate) struct OrganizationUserRow {
    pub(crate) id: Uuid,
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) display_name: String,
    pub(crate) disabled_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OrganizationUserStatus {
    All,
    Active,
    Disabled,
}

impl OrganizationUserStatus {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "active" => Some(Self::Active),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Active => "active",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OffboardOutcome {
    Duplicate,
    SelfOffboardingRejected,
    NotFound,
    AlreadyDisabled,
    LastEnabledAdmin,
    Ready,
    Disabled,
    ApplyFailed,
}

impl OffboardOutcome {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::SelfOffboardingRejected => "self_offboarding_rejected",
            Self::NotFound => "not_found",
            Self::AlreadyDisabled => "already_disabled",
            Self::LastEnabledAdmin => "last_enabled_admin",
            Self::Ready => "ready",
            Self::Disabled => "disabled",
            Self::ApplyFailed => "apply_failed",
        }
    }
}

pub(crate) struct OffboardUserRow {
    pub(crate) user_id: Uuid,
    pub(crate) outcome: OffboardOutcome,
    pub(crate) shares_revoked: u64,
    pub(crate) group_memberships_removed: u64,
}

struct AppliedOffboarding {
    outcome: OffboardOutcome,
    shares_revoked: u64,
    group_memberships_removed: u64,
}

fn search_pattern(search: Option<&str>) -> Option<String> {
    search.map(|value| format!("%{value}%"))
}

pub(crate) async fn list(
    pool: &PgPool,
    tenant_id: Uuid,
    search: Option<&str>,
    status: OrganizationUserStatus,
    limit: i64,
    offset: i64,
) -> Result<(i64, Vec<OrganizationUserRow>), sqlx::Error> {
    let pattern = search_pattern(search);
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE tenant_id=$1 AND ($2::text IS NULL OR username ILIKE $2 OR email ILIKE $2 OR display_name ILIKE $2) AND ($3='all' OR ($3='active' AND disabled_at IS NULL) OR ($3='disabled' AND disabled_at IS NOT NULL))").bind(tenant_id).bind(&pattern).bind(status.as_str()).fetch_one(pool).await?;
    let rows = if offset >= total {
        Vec::new()
    } else {
        sqlx::query_as::<_, OrganizationUserRow>("SELECT id,username,email,display_name,disabled_at FROM users WHERE tenant_id=$1 AND ($2::text IS NULL OR username ILIKE $2 OR email ILIKE $2 OR display_name ILIKE $2) AND ($3='all' OR ($3='active' AND disabled_at IS NULL) OR ($3='disabled' AND disabled_at IS NOT NULL)) ORDER BY created_at DESC,id LIMIT $4 OFFSET $5").bind(tenant_id).bind(&pattern).bind(status.as_str()).bind(limit).bind(offset).fetch_all(pool).await?
    };
    Ok((total, rows))
}

pub(crate) async fn get(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<OrganizationUserRow>, sqlx::Error> {
    sqlx::query_as::<_, OrganizationUserRow>(
        "SELECT id,username,email,display_name,disabled_at FROM users WHERE id=$1 AND tenant_id=$2",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
}

const MAX_OFFBOARD_USERS: usize = 100;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn offboard(
    pool: &PgPool,
    note_service: &Arc<NoteService>,
    tenant_id: Uuid,
    actor_id: Uuid,
    user_ids: Vec<Uuid>,
    dry_run: bool,
    correlation_id: Option<&str>,
) -> Result<Vec<OffboardUserRow>, sqlx::Error> {
    if user_ids.len() > MAX_OFFBOARD_USERS {
        return Err(sqlx::Error::Protocol(
            "offboard request exceeds maximum allowed users".into(),
        ));
    }

    let mut rows = Vec::with_capacity(user_ids.len());
    let mut seen = std::collections::HashSet::new();
    let mut active_admins: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM organization_administrators oa JOIN users u ON u.id=oa.user_id AND u.tenant_id=oa.tenant_id WHERE oa.tenant_id=$1 AND oa.revoked_at IS NULL AND u.disabled_at IS NULL",
    )
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;

    for user_id in user_ids {
        let (outcome, shares_revoked, group_memberships_removed) = if !seen.insert(user_id) {
            (OffboardOutcome::Duplicate, 0, 0)
        } else if user_id == actor_id {
            (OffboardOutcome::SelfOffboardingRejected, 0, 0)
        } else {
            let target = sqlx::query_as::<_, (bool, bool)>(
                "SELECT u.disabled_at IS NOT NULL, EXISTS(SELECT 1 FROM organization_administrators oa WHERE oa.tenant_id=u.tenant_id AND oa.user_id=u.id AND oa.revoked_at IS NULL) FROM users u WHERE u.id=$1 AND u.tenant_id=$2",
            )
            .bind(user_id)
            .bind(tenant_id)
            .fetch_optional(pool)
            .await?;
            match target {
                None => (OffboardOutcome::NotFound, 0, 0),
                Some((true, _)) => {
                    let outcome = if dry_run {
                        OffboardOutcome::AlreadyDisabled
                    } else {
                        match apply_offboarding(
                            pool,
                            note_service,
                            tenant_id,
                            actor_id,
                            user_id,
                            correlation_id,
                        )
                        .await
                        {
                            Ok(applied) => applied.outcome,
                            Err(_) => OffboardOutcome::ApplyFailed,
                        }
                    };
                    (outcome, 0, 0)
                }
                Some((false, is_admin)) if is_admin && active_admins <= 1 => {
                    (OffboardOutcome::LastEnabledAdmin, 0, 0)
                }
                Some((false, is_admin)) => {
                    if dry_run {
                        if is_admin {
                            active_admins -= 1;
                        }
                        (OffboardOutcome::Ready, 0, 0)
                    } else {
                        match apply_offboarding(
                            pool,
                            note_service,
                            tenant_id,
                            actor_id,
                            user_id,
                            correlation_id,
                        )
                        .await
                        {
                            Ok(applied) => {
                                if is_admin && applied.outcome == OffboardOutcome::Disabled {
                                    active_admins -= 1;
                                }
                                (
                                    applied.outcome,
                                    applied.shares_revoked,
                                    applied.group_memberships_removed,
                                )
                            }
                            Err(_) => (OffboardOutcome::ApplyFailed, 0, 0),
                        }
                    }
                }
            }
        };
        rows.push(OffboardUserRow {
            user_id,
            outcome,
            shares_revoked,
            group_memberships_removed,
        });
    }

    Ok(rows)
}

async fn apply_offboarding(
    pool: &PgPool,
    note_service: &Arc<NoteService>,
    tenant_id: Uuid,
    actor_id: Uuid,
    user_id: Uuid,
    correlation_id: Option<&str>,
) -> Result<AppliedOffboarding, sqlx::Error> {
    let mut tx = pool.begin().await?;
    lock_tenant_admin_grants(&mut tx, tenant_id).await?;
    let target = sqlx::query_as::<_, (Option<DateTime<Utc>>, bool)>(
        "SELECT u.disabled_at, EXISTS(SELECT 1 FROM organization_administrators oa WHERE oa.tenant_id=u.tenant_id AND oa.user_id=u.id AND oa.revoked_at IS NULL) FROM users u WHERE u.id=$1 AND u.tenant_id=$2 FOR UPDATE",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((disabled_at, is_admin)) = target else {
        tx.rollback().await?;
        return Ok(AppliedOffboarding {
            outcome: OffboardOutcome::NotFound,
            shares_revoked: 0,
            group_memberships_removed: 0,
        });
    };
    if disabled_at.is_some() {
        insert_scoped_admin_action(
            &mut tx,
            tenant_id,
            actor_id,
            "organization_admin.user_offboard_retry",
            Some("user"),
            Some(user_id),
            json!({"outcome":"already_disabled"}),
            correlation_id,
        )
        .await?;
        tx.commit().await?;
        return Ok(AppliedOffboarding {
            outcome: OffboardOutcome::AlreadyDisabled,
            shares_revoked: 0,
            group_memberships_removed: 0,
        });
    }
    if is_admin && removal_would_leave_no_enabled_admin(&mut tx, tenant_id, user_id).await? {
        tx.rollback().await?;
        return Ok(AppliedOffboarding {
            outcome: OffboardOutcome::LastEnabledAdmin,
            shares_revoked: 0,
            group_memberships_removed: 0,
        });
    }
    revoke_for_lifecycle(
        &mut tx,
        tenant_id,
        Some(actor_id),
        user_id,
        "organization_admin",
        correlation_id,
    )
    .await?;
    let shares = sqlx::query(
        "UPDATE shares SET revoked_at=COALESCE(revoked_at,NOW()) WHERE tenant_id=$1 AND revoked_at IS NULL AND (created_by=$2 OR recipient_user_id=$2)",
    ).bind(tenant_id).bind(user_id).execute(&mut *tx).await?.rows_affected();
    let removed_memberships = sqlx::query_as::<
        _,
        (Uuid, Option<Uuid>, DateTime<Utc>),
    >(
        "DELETE FROM group_members gm USING user_groups g WHERE gm.group_id=g.id AND g.tenant_id=$1 AND gm.user_id=$2 RETURNING gm.group_id,gm.added_by,gm.added_at",
    )
    .bind(tenant_id)
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    let memberships = removed_memberships.len() as u64;
    let affected_groups = removed_memberships
        .iter()
        .map(|(group_id, _, _)| *group_id)
        .collect::<Vec<_>>();
    set_user_disabled_at(
        &mut *tx,
        DisableUserTarget::Id(user_id),
        None,
        Some(Utc::now()),
    )
    .await?;
    insert_scoped_admin_action(
        &mut tx,
        tenant_id,
        actor_id,
        "organization_admin.user_offboarded",
        Some("user"),
        Some(user_id),
        json!({
            "shares_revoked":shares,
            "group_memberships_removed":memberships,
            "group_memberships":removed_memberships.iter().map(|(group_id, added_by, added_at)| {
                json!({"group_id":group_id,"added_by":added_by,"added_at":added_at})
            }).collect::<Vec<_>>(),
        }),
        correlation_id,
    )
    .await?;
    tx.commit().await?;
    for group_id in affected_groups {
        dispatch_group_index_acl_refresh(Arc::clone(note_service), group_id);
    }
    Ok(AppliedOffboarding {
        outcome: OffboardOutcome::Disabled,
        shares_revoked: shares,
        group_memberships_removed: memberships,
    })
}

#[cfg(test)]
mod tests {
    use super::{search_pattern, OffboardOutcome, OrganizationUserStatus};

    #[test]
    fn user_status_accepts_only_supported_filters() {
        assert_eq!(
            OrganizationUserStatus::parse("all"),
            Some(OrganizationUserStatus::All)
        );
        assert_eq!(
            OrganizationUserStatus::parse("active"),
            Some(OrganizationUserStatus::Active)
        );
        assert_eq!(
            OrganizationUserStatus::parse("disabled"),
            Some(OrganizationUserStatus::Disabled)
        );
        assert_eq!(OrganizationUserStatus::parse("pending"), None);
        assert_eq!(OrganizationUserStatus::parse("ALL"), None);
    }

    #[test]
    fn search_pattern_preserves_raw_query_wildcards() {
        assert_eq!(search_pattern(None), None);
        assert_eq!(search_pattern(Some("")), Some("%%".to_string()));
        assert_eq!(search_pattern(Some(" a+b% ")), Some("% a+b% %".to_string()));
    }

    #[test]
    fn offboard_outcomes_keep_wire_names() {
        assert_eq!(OffboardOutcome::Duplicate.as_str(), "duplicate");
        assert_eq!(
            OffboardOutcome::SelfOffboardingRejected.as_str(),
            "self_offboarding_rejected"
        );
        assert_eq!(OffboardOutcome::NotFound.as_str(), "not_found");
        assert_eq!(
            OffboardOutcome::AlreadyDisabled.as_str(),
            "already_disabled"
        );
        assert_eq!(
            OffboardOutcome::LastEnabledAdmin.as_str(),
            "last_enabled_admin"
        );
        assert_eq!(OffboardOutcome::Ready.as_str(), "ready");
        assert_eq!(OffboardOutcome::Disabled.as_str(), "disabled");
        assert_eq!(OffboardOutcome::ApplyFailed.as_str(), "apply_failed");
    }
}
