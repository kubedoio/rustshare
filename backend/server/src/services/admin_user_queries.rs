//! Persistence used by the installation-admin user endpoints.

use crate::{
    handlers::admin::organization_administrators::{
        lock_tenant_admin_grants, removal_would_leave_no_enabled_admin, revoke_for_lifecycle,
    },
    services::organization_administrators::insert_scoped_admin_action,
    user_disable::{set_user_disabled_at, DisableUserTarget},
};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub struct AdminUserRow {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub is_admin: bool,
    pub storage_quota: i64,
    pub disabled_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct AdminUserDetailRow {
    pub user: AdminUserRow,
    pub storage_used_bytes: i64,
}

pub(crate) struct AdminUserCreateParams {
    pub(crate) id: Uuid,
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) password_hash: String,
    pub(crate) display_name: String,
    pub(crate) is_admin: bool,
    pub(crate) storage_quota: i64,
    pub(crate) tenant_id: Uuid,
}

pub(crate) struct AdminUserUpdateParams {
    pub(crate) display_name: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) storage_quota: Option<i64>,
    pub(crate) is_admin: Option<bool>,
    pub(crate) password_hash: Option<String>,
}

pub(crate) enum AdminUserWriteError {
    Database(sqlx::Error),
    PendingInviteConflict,
}

pub(crate) enum AdminUserUpdateOutcome {
    Updated(AdminUserRow),
    NotFound,
}

pub(crate) enum AdminUserDisableOutcome {
    Disabled,
    NotFound,
    LastEnabledAdmin,
}

pub(crate) enum AdminUserEnableOutcome {
    Enabled,
    NotFound,
}

pub(crate) enum AdminUserDeleteOutcome {
    Deleted,
    NotFound,
    LastEnabledAdmin,
    RetainedDependencies,
}

pub(crate) enum AdminUserDeleteError {
    Database(sqlx::Error),
    RetainedDependencies,
}

fn classify_user_write_error(error: sqlx::Error) -> AdminUserWriteError {
    if matches!(&error, sqlx::Error::Database(db) if db.constraint() == Some("users_pending_invite_identifier_conflict"))
    {
        AdminUserWriteError::PendingInviteConflict
    } else {
        AdminUserWriteError::Database(error)
    }
}

fn classify_delete_error(error: sqlx::Error) -> AdminUserDeleteError {
    match error {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            // Reaching this branch means the retained-dependency guard missed a
            // reference (a race or a catalog gap), so record which constraint
            // fired before reporting the documented retention conflict.
            tracing::warn!(
                constraint = db.constraint().unwrap_or("unknown"),
                "Delete-time foreign-key conflict mapped to the retention 409"
            );
            AdminUserDeleteError::RetainedDependencies
        }
        other => AdminUserDeleteError::Database(other),
    }
}

pub struct AdminUserQueries {
    pool: PgPool,
}

impl AdminUserQueries {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(crate) async fn username_exists(&self, username: &str) -> Result<bool, sqlx::Error> {
        let count = sqlx::query_scalar!("SELECT COUNT(*) FROM users WHERE username = $1", username)
            .fetch_one(&self.pool)
            .await?
            .unwrap_or(0);
        Ok(count > 0)
    }

    pub(crate) async fn email_exists(&self, email: &str) -> Result<bool, sqlx::Error> {
        let count = sqlx::query_scalar!("SELECT COUNT(*) FROM users WHERE email = $1", email)
            .fetch_one(&self.pool)
            .await?
            .unwrap_or(0);
        Ok(count > 0)
    }

    /// Create a user and record its audit event in one transaction.
    pub(crate) async fn create(
        &self,
        params: AdminUserCreateParams,
        actor_id: Uuid,
        correlation_id: Option<&str>,
    ) -> Result<AdminUserRow, AdminUserWriteError> {
        let cols = "id, username, email, display_name, is_admin, storage_quota, disabled_at, created_at, updated_at";
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(AdminUserWriteError::Database)?;
        let row = sqlx::query_as::<_, AdminUserRow>(&format!(
            "INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota, tenant_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             RETURNING {cols}"
        ))
        .bind(params.id)
        .bind(&params.username)
        .bind(&params.email)
        .bind(&params.password_hash)
        .bind(&params.display_name)
        .bind(params.is_admin)
        .bind(params.storage_quota)
        .bind(params.tenant_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(classify_user_write_error)?;

        insert_scoped_admin_action(
            &mut tx,
            params.tenant_id,
            actor_id,
            "user.created",
            Some("user"),
            Some(params.id),
            json!({"username": params.username}),
            correlation_id,
        )
        .await
        .map_err(AdminUserWriteError::Database)?;
        tx.commit().await.map_err(AdminUserWriteError::Database)?;
        Ok(row)
    }

    /// Update a user, revoke credentials after password changes, and write all
    /// applicable audit events in the same transaction.
    pub(crate) async fn update(
        &self,
        user_id: Uuid,
        actor_id: Uuid,
        params: AdminUserUpdateParams,
        correlation_id: Option<&str>,
    ) -> Result<AdminUserUpdateOutcome, AdminUserWriteError> {
        let password_changed = params.password_hash.is_some();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(AdminUserWriteError::Database)?;
        let cols = "id, username, email, display_name, is_admin, storage_quota, disabled_at, created_at, updated_at";

        let current = sqlx::query_as::<_, AdminUserRow>(&format!(
            "SELECT {cols} FROM users WHERE id = $1 FOR UPDATE"
        ))
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(AdminUserWriteError::Database)?;
        let Some(current) = current else {
            return Ok(AdminUserUpdateOutcome::NotFound);
        };
        let tenant_id: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(AdminUserWriteError::Database)?;

        let new_display_name = params
            .display_name
            .as_deref()
            .unwrap_or(&current.display_name)
            .to_string();
        let new_email = params
            .email
            .as_deref()
            .unwrap_or(&current.email)
            .to_string();
        let new_quota = params.storage_quota.unwrap_or(current.storage_quota);
        let new_is_admin = params.is_admin.unwrap_or(current.is_admin);
        let quota_changed = new_quota != current.storage_quota;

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
        let mut q = sqlx::query_as::<_, AdminUserRow>(&query)
            .bind(user_id)
            .bind(&new_display_name)
            .bind(&new_email)
            .bind(new_quota)
            .bind(new_is_admin);
        if let Some(ref hash) = params.password_hash {
            q = q.bind(hash);
        }
        let row = q
            .fetch_optional(&mut *tx)
            .await
            .map_err(classify_user_write_error)?;
        let Some(row) = row else {
            return Ok(AdminUserUpdateOutcome::NotFound);
        };

        if password_changed {
            sqlx::query!("DELETE FROM user_sessions WHERE user_id = $1", user_id)
                .execute(&mut *tx)
                .await
                .map_err(AdminUserWriteError::Database)?;
            sqlx::query!(
                "UPDATE device_tokens SET revoked_at = NOW() WHERE user_id = $1 AND revoked_at IS NULL",
                user_id
            )
            .execute(&mut *tx)
            .await
            .map_err(AdminUserWriteError::Database)?;
            insert_scoped_admin_action(
                &mut tx,
                tenant_id,
                actor_id,
                "user.password_changed",
                Some("user"),
                Some(user_id),
                json!({"username": current.username}),
                correlation_id,
            )
            .await
            .map_err(AdminUserWriteError::Database)?;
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
                correlation_id,
            )
            .await
            .map_err(AdminUserWriteError::Database)?;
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
                correlation_id,
            )
            .await
            .map_err(AdminUserWriteError::Database)?;
        }

        tx.commit().await.map_err(AdminUserWriteError::Database)?;
        Ok(AdminUserUpdateOutcome::Updated(row))
    }

    /// Check retained user-ID dependencies within the caller's deletion transaction.
    /// The caller must lock the user FOR UPDATE first to serialize FK creation.
    pub async fn has_retained_dependencies(
        connection: &mut PgConnection,
        user_id: Uuid,
    ) -> Result<bool, sqlx::Error> {
        // User-only Application preferences retain their approved CASCADE lifecycle.
        let references: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT ns.nspname::text, rel.relname::text, att.attname::text, row_security_active(rel.oid)
         FROM pg_constraint fk
         JOIN pg_class rel ON rel.oid = fk.conrelid
         JOIN pg_namespace ns ON ns.oid = rel.relnamespace
         JOIN LATERAL unnest(fk.conkey, fk.confkey) AS keys(local_key, foreign_key) ON true
         JOIN pg_attribute target ON target.attrelid = fk.confrelid AND target.attnum = keys.foreign_key
         JOIN pg_attribute att ON att.attrelid = fk.conrelid AND att.attnum = keys.local_key
         WHERE fk.contype = 'f' AND fk.confrelid = 'users'::regclass
           AND target.attname = 'id' AND fk.confdeltype <> 'n'
           AND NOT (fk.conrelid = 'public.application_user_preferences'::regclass
                    AND att.attname = 'user_id' AND fk.confdeltype = 'c')",
    )
    .fetch_all(&mut *connection)
    .await?;
        // An RLS-filtered read cannot establish that destructive dependencies are absent.
        if references.iter().any(|reference| reference.3) {
            return Ok(true);
        }
        for (schema, table, column, _) in references {
            let quote = |value: &str| format!("\"{}\"", value.replace('"', "\"\""));
            let query = format!(
                "SELECT EXISTS(SELECT 1 FROM {}.{} WHERE {} = $1)",
                quote(&schema),
                quote(&table),
                quote(&column),
            );
            let retained: bool = sqlx::query_scalar(&query)
                .bind(user_id)
                .fetch_one(&mut *connection)
                .await?;
            if retained {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub async fn list(
        &self,
        search: Option<&str>,
        status: Option<&str>,
        page: i64,
        per_page: i64,
    ) -> Result<(Vec<AdminUserRow>, i64), sqlx::Error> {
        let offset = (page - 1) * per_page;

        let cols = "id, username, email, display_name, is_admin, storage_quota, disabled_at, created_at, updated_at";
        let order = "ORDER BY created_at DESC";

        let (rows, total): (Vec<AdminUserRow>, i64) = match (search, status) {
            (None, None) | (None, Some("all")) => {
                let total = sqlx::query_scalar!("SELECT COUNT(*) FROM users")
                    .fetch_one(&self.pool)
                    .await?
                    .unwrap_or(0);
                let rows = sqlx::query_as::<_, AdminUserRow>(&format!(
                    "SELECT {cols} FROM users {order} LIMIT $1 OFFSET $2"
                ))
                .bind(per_page)
                .bind(offset)
                .fetch_all(&self.pool)
                .await?;
                (rows, total)
            }
            (None, Some("active")) => {
                let total =
                    sqlx::query_scalar!("SELECT COUNT(*) FROM users WHERE disabled_at IS NULL")
                        .fetch_one(&self.pool)
                        .await?
                        .unwrap_or(0);
                let rows = sqlx::query_as::<_, AdminUserRow>(&format!(
                    "SELECT {cols} FROM users WHERE disabled_at IS NULL {order} LIMIT $1 OFFSET $2"
                ))
                .bind(per_page)
                .bind(offset)
                .fetch_all(&self.pool)
                .await?;
                (rows, total)
            }
            (None, Some("disabled")) => {
                let total =
                    sqlx::query_scalar!("SELECT COUNT(*) FROM users WHERE disabled_at IS NOT NULL")
                        .fetch_one(&self.pool)
                        .await?
                        .unwrap_or(0);
                let rows = sqlx::query_as::<_, AdminUserRow>(&format!(
                "SELECT {cols} FROM users WHERE disabled_at IS NOT NULL {order} LIMIT $1 OFFSET $2"
            ))
                .bind(per_page)
                .bind(offset)
                .fetch_all(&self.pool)
                .await?;
                (rows, total)
            }
            (Some(search), None) | (Some(search), Some("all")) => {
                let pattern = format!("%{}%", search);
                let total = sqlx::query_scalar!(
                    "SELECT COUNT(*) FROM users WHERE username ILIKE $1 OR email ILIKE $1",
                    &pattern
                )
                .fetch_one(&self.pool)
                .await?
                .unwrap_or(0);
                let rows = sqlx::query_as::<_, AdminUserRow>(&format!(
                    "SELECT {cols} FROM users WHERE username ILIKE $1 OR email ILIKE $1 {order} LIMIT $2 OFFSET $3"
                ))
                .bind(&pattern)
                .bind(per_page)
                .bind(offset)
                .fetch_all(&self.pool)
                .await
                ?;
                (rows, total)
            }
            (Some(search), Some("active")) => {
                let pattern = format!("%{}%", search);
                let total = sqlx::query_scalar!(
                    "SELECT COUNT(*) FROM users WHERE (username ILIKE $1 OR email ILIKE $1) AND disabled_at IS NULL",
                    &pattern
                )
                .fetch_one(&self.pool)
                .await
                ?
                .unwrap_or(0);
                let rows = sqlx::query_as::<_, AdminUserRow>(&format!(
                    "SELECT {cols} FROM users WHERE (username ILIKE $1 OR email ILIKE $1) AND disabled_at IS NULL {order} LIMIT $2 OFFSET $3"
                ))
                .bind(&pattern)
                .bind(per_page)
                .bind(offset)
                .fetch_all(&self.pool)
                .await
                ?;
                (rows, total)
            }
            (Some(search), Some("disabled")) => {
                let pattern = format!("%{}%", search);
                let total = sqlx::query_scalar!(
                    "SELECT COUNT(*) FROM users WHERE (username ILIKE $1 OR email ILIKE $1) AND disabled_at IS NOT NULL",
                    &pattern
                )
                .fetch_one(&self.pool)
                .await
                ?
                .unwrap_or(0);
                let rows = sqlx::query_as::<_, AdminUserRow>(&format!(
                    "SELECT {cols} FROM users WHERE (username ILIKE $1 OR email ILIKE $1) AND disabled_at IS NOT NULL {order} LIMIT $2 OFFSET $3"
                ))
                .bind(&pattern)
                .bind(per_page)
                .bind(offset)
                .fetch_all(&self.pool)
                .await
                ?;
                (rows, total)
            }
            _ => {
                // Fallback: all users
                let total = sqlx::query_scalar!("SELECT COUNT(*) FROM users")
                    .fetch_one(&self.pool)
                    .await?
                    .unwrap_or(0);
                let rows = sqlx::query_as::<_, AdminUserRow>(&format!(
                    "SELECT {cols} FROM users {order} LIMIT $1 OFFSET $2"
                ))
                .bind(per_page)
                .bind(offset)
                .fetch_all(&self.pool)
                .await?;
                (rows, total)
            }
        };

        Ok((rows, total))
    }

    pub async fn get(&self, user_id: Uuid) -> Result<Option<AdminUserDetailRow>, sqlx::Error> {
        // User IDs are globally unique; installation admins may inspect users
        // across organizations, matching the existing endpoint contract.
        let user = sqlx::query_as::<_, AdminUserRow>(
            "SELECT id, username, email, display_name, is_admin, storage_quota, disabled_at, created_at, updated_at FROM users WHERE id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(user) = user else {
            return Ok(None);
        };

        let storage_used_bytes = sqlx::query_scalar!(
            "SELECT COALESCE(SUM(size), 0)::BIGINT FROM (
             SELECT DISTINCT ON (fv.storage_key) fv.size
             FROM file_versions fv
             JOIN files f ON f.id = fv.file_id
             WHERE f.owner_id = $1
         ) sub",
            user_id
        )
        .fetch_one(&self.pool)
        .await?
        .unwrap_or(0);

        Ok(Some(AdminUserDetailRow {
            user,
            storage_used_bytes,
        }))
    }

    /// Disable a user after preserving the installation-admin lifecycle guards.
    /// Credential revocation is performed by the shared database trigger, and
    /// the audit event commits atomically with the user update.
    pub(crate) async fn disable(
        &self,
        user_id: Uuid,
        actor_id: Uuid,
        correlation_id: Option<&str>,
    ) -> Result<AdminUserDisableOutcome, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let tenant_id = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(tenant_id) = tenant_id else {
            return Ok(AdminUserDisableOutcome::NotFound);
        };
        lock_tenant_admin_grants(&mut tx, tenant_id).await?;
        let target =
            sqlx::query("SELECT id FROM users WHERE id = $1 AND tenant_id = $2 FOR UPDATE")
                .bind(user_id)
                .bind(tenant_id)
                .fetch_optional(&mut *tx)
                .await?;
        if target.is_none() {
            return Ok(AdminUserDisableOutcome::NotFound);
        }

        if removal_would_leave_no_enabled_admin(&mut tx, tenant_id, user_id).await? {
            return Ok(AdminUserDisableOutcome::LastEnabledAdmin);
        }
        revoke_for_lifecycle(
            &mut tx,
            tenant_id,
            Some(actor_id),
            user_id,
            "operator",
            correlation_id,
        )
        .await?;

        // Session deletion and device-token revocation are guaranteed by the
        // users_disable_revokes_credentials trigger.
        let updated = set_user_disabled_at(
            &mut *tx,
            DisableUserTarget::Id(user_id),
            None,
            Some(chrono::Utc::now()),
        )
        .await?;
        if updated == 0 {
            return Ok(AdminUserDisableOutcome::NotFound);
        }

        insert_scoped_admin_action(
            &mut tx,
            tenant_id,
            actor_id,
            "user.disabled",
            Some("user"),
            Some(user_id),
            json!({}),
            correlation_id,
        )
        .await?;
        tx.commit().await?;
        Ok(AdminUserDisableOutcome::Disabled)
    }

    /// Enable a user and record the audit event in one transaction.
    pub(crate) async fn enable(
        &self,
        user_id: Uuid,
        actor_id: Uuid,
        correlation_id: Option<&str>,
    ) -> Result<AdminUserEnableOutcome, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let tenant_id = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(tenant_id) = tenant_id else {
            return Ok(AdminUserEnableOutcome::NotFound);
        };
        let updated =
            set_user_disabled_at(&mut *tx, DisableUserTarget::Id(user_id), None, None).await?;
        if updated == 0 {
            return Ok(AdminUserEnableOutcome::NotFound);
        }

        insert_scoped_admin_action(
            &mut tx,
            tenant_id,
            actor_id,
            "user.enabled",
            Some("user"),
            Some(user_id),
            json!({}),
            correlation_id,
        )
        .await?;
        tx.commit().await?;
        Ok(AdminUserEnableOutcome::Enabled)
    }

    /// Delete an unreferenced user after lifecycle, retention, and revocation
    /// checks, with the audit event in the same transaction.
    pub(crate) async fn delete(
        &self,
        user_id: Uuid,
        actor_id: Uuid,
        correlation_id: Option<&str>,
    ) -> Result<AdminUserDeleteOutcome, AdminUserDeleteError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(AdminUserDeleteError::Database)?;
        let tenant_id = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(AdminUserDeleteError::Database)?;
        let Some(tenant_id) = tenant_id else {
            return Ok(AdminUserDeleteOutcome::NotFound);
        };
        lock_tenant_admin_grants(&mut tx, tenant_id)
            .await
            .map_err(AdminUserDeleteError::Database)?;
        let target =
            sqlx::query("SELECT id FROM users WHERE id = $1 AND tenant_id = $2 FOR UPDATE")
                .bind(user_id)
                .bind(tenant_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(AdminUserDeleteError::Database)?;
        if target.is_none() {
            return Ok(AdminUserDeleteOutcome::NotFound);
        }
        if removal_would_leave_no_enabled_admin(&mut tx, tenant_id, user_id)
            .await
            .map_err(AdminUserDeleteError::Database)?
        {
            return Ok(AdminUserDeleteOutcome::LastEnabledAdmin);
        }
        if Self::has_retained_dependencies(&mut tx, user_id)
            .await
            .map_err(AdminUserDeleteError::Database)?
        {
            return Ok(AdminUserDeleteOutcome::RetainedDependencies);
        }
        revoke_for_lifecycle(
            &mut tx,
            tenant_id,
            Some(actor_id),
            user_id,
            "operator",
            correlation_id,
        )
        .await
        .map_err(AdminUserDeleteError::Database)?;
        let deleted = sqlx::query!("DELETE FROM users WHERE id = $1", user_id)
            .execute(&mut *tx)
            .await
            .map_err(classify_delete_error)?;
        if deleted.rows_affected() == 0 {
            return Ok(AdminUserDeleteOutcome::NotFound);
        }

        insert_scoped_admin_action(
            &mut tx,
            tenant_id,
            actor_id,
            "user.deleted",
            Some("user"),
            Some(user_id),
            json!({"storage_keys_count": 0}),
            correlation_id,
        )
        .await
        .map_err(AdminUserDeleteError::Database)?;
        tx.commit().await.map_err(AdminUserDeleteError::Database)?;
        Ok(AdminUserDeleteOutcome::Deleted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct StubDatabaseError {
        foreign_key: bool,
        constraint: Option<&'static str>,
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
            } else if self.constraint.is_some() {
                sqlx::error::ErrorKind::UniqueViolation
            } else {
                sqlx::error::ErrorKind::Other
            }
        }

        fn constraint(&self) -> Option<&str> {
            self.constraint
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

    fn stub_error(foreign_key: bool, constraint: Option<&'static str>) -> sqlx::Error {
        sqlx::Error::Database(Box::new(StubDatabaseError {
            foreign_key,
            constraint,
        }))
    }

    #[test]
    fn pending_invite_constraint_is_a_write_conflict() {
        let error = stub_error(false, Some("users_pending_invite_identifier_conflict"));
        assert!(matches!(
            classify_user_write_error(error),
            AdminUserWriteError::PendingInviteConflict
        ));
    }

    #[test]
    fn other_write_errors_remain_database_errors() {
        let error = stub_error(false, Some("users_email_key"));
        assert!(matches!(
            classify_user_write_error(error),
            AdminUserWriteError::Database(_)
        ));
    }

    #[test]
    fn delete_foreign_key_violation_is_retained_dependencies() {
        let error = stub_error(true, Some("files_owner"));
        assert!(matches!(
            classify_delete_error(error),
            AdminUserDeleteError::RetainedDependencies
        ));
    }

    #[test]
    fn other_delete_errors_remain_database_errors() {
        let error = stub_error(false, None);
        assert!(matches!(
            classify_delete_error(error),
            AdminUserDeleteError::Database(_)
        ));
    }
}
