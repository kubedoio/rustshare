//! SQLx persistence adapter for the core SCIM repository contract.

use crate::services::note_service::{
    capture_group_share_targets, dispatch_share_target_acl_refresh,
};
use crate::services::organization_administrators::{
    lock_tenant_admin_grants, removal_would_leave_no_enabled_admin, revoke_for_scim_lifecycle,
};
use crate::user_disable::{set_user_disabled_at, DisableUserTarget};
use chrono::{DateTime, Utc};
use rustshare_core::domain::{DashboardConfig, Theme, User, UserId};
use rustshare_core::services::{GroupRecord, ScimRepository, ScimRepositoryError};
use sqlx::PgPool;
use std::future::Future;
use std::sync::Arc;
use uuid::Uuid;

fn decode_error(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.into(),
    )))
}

/// SQLx row projection for the `users` table in SCIM lookups.
#[derive(Debug, Clone, sqlx::FromRow)]
struct UserRow {
    id: UserId,
    username: String,
    display_name: String,
    password_hash: String,
    email: String,
    is_admin: bool,
    storage_quota: i64,
    theme: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    disabled_at: Option<DateTime<Utc>>,
    name: Option<String>,
    surname: Option<String>,
    avatar_path: Option<String>,
    email_sharing_enabled: bool,
    trash_retention_days: Option<i32>,
    tenant_id: Uuid,
    dashboard_config: sqlx::types::Json<DashboardConfig>,
}

impl UserRow {
    fn into_domain(self) -> sqlx::Result<User> {
        let theme = self
            .theme
            .parse::<Theme>()
            .ok()
            .filter(|theme| theme.to_string() == self.theme)
            .ok_or_else(|| decode_error(format!("invalid theme `{}`", self.theme)))?;
        let dashboard_config = self.dashboard_config.0;

        Ok(User {
            id: self.id,
            username: self.username,
            display_name: self.display_name,
            password_hash: self.password_hash,
            email: self.email,
            is_admin: self.is_admin,
            storage_quota: self.storage_quota,
            theme,
            created_at: self.created_at,
            updated_at: self.updated_at,
            disabled_at: self.disabled_at,
            name: self.name,
            surname: self.surname,
            avatar_path: self.avatar_path,
            email_sharing_enabled: self.email_sharing_enabled,
            trash_retention_days: self.trash_retention_days,
            tenant_id: self.tenant_id,
            dashboard_config,
        })
    }
}

fn repository_error(error: sqlx::Error) -> ScimRepositoryError {
    ScimRepositoryError::Database(error.to_string())
}

fn decode_user_row(row: UserRow) -> Result<User, ScimRepositoryError> {
    row.into_domain().map_err(repository_error)
}

fn write_error(resource: &str, error: sqlx::Error) -> ScimRepositoryError {
    let code = match &error {
        sqlx::Error::Database(db) => db.code(),
        _ => None,
    };
    if let Some(conflict) = unique_conflict(resource, code.as_deref()) {
        return conflict;
    }
    repository_error(error)
}

fn unique_conflict(resource: &str, code: Option<&str>) -> Option<ScimRepositoryError> {
    (code == Some("23505")).then(|| {
        ScimRepositoryError::Conflict(format!(
            "a {resource} with the same identifying value already exists in the directory"
        ))
    })
}

trait ScimSqlxFutureExt<T> {
    async fn into_repository_result(self) -> Result<T, ScimRepositoryError>;

    async fn into_write_result(self, resource: &'static str) -> Result<T, ScimRepositoryError>;
}

impl<F, T> ScimSqlxFutureExt<T> for F
where
    F: Future<Output = Result<T, sqlx::Error>>,
{
    async fn into_repository_result(self) -> Result<T, ScimRepositoryError> {
        self.await.map_err(repository_error)
    }

    async fn into_write_result(self, resource: &'static str) -> Result<T, ScimRepositoryError> {
        self.await.map_err(|error| write_error(resource, error))
    }
}

/// Delete one tenant-scoped SCIM group and refresh affected share ACLs after commit.
pub async fn delete_group_and_refresh(
    pool: &PgPool,
    note_service: Arc<crate::services::note_service::NoteService>,
    tenant_id: Uuid,
    external_id: &str,
) -> Result<bool, (&'static str, sqlx::Error)> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| ("begin transaction", error))?;
    let group_id = sqlx::query_scalar!(
        "SELECT id FROM user_groups WHERE external_id = $1 AND tenant_id = $2 FOR UPDATE",
        external_id,
        tenant_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| ("lock group", error))?;
    let Some(group_id) = group_id else {
        return Ok(false);
    };
    let targets = capture_group_share_targets(&mut tx, group_id)
        .await
        .map_err(|error| ("capture group share targets", error))?;
    sqlx::query!(
        "DELETE FROM user_groups WHERE external_id = $1 AND tenant_id = $2",
        external_id,
        tenant_id
    )
    .execute(&mut *tx)
    .await
    .map_err(|error| ("delete group", error))?;
    tx.commit()
        .await
        .map_err(|error| ("commit group deletion", error))?;

    dispatch_share_target_acl_refresh(note_service, targets);
    Ok(true)
}

// ---------------------------------------------------------------------------
// SCIM Repository Implementation
// ---------------------------------------------------------------------------

/// SQLx-based implementation of SCIM repository.
pub struct ScimRepositoryImpl {
    pool: PgPool,
    correlation_id: Option<String>,
}

impl ScimRepositoryImpl {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            correlation_id: None,
        }
    }

    pub fn with_correlation_id(pool: PgPool, correlation_id: Option<String>) -> Self {
        Self {
            pool,
            correlation_id,
        }
    }
}

impl ScimRepository for ScimRepositoryImpl {
    async fn find_user_by_external_id(
        &self,
        tenant_id: Uuid,
        external_id: &str,
    ) -> Result<Option<User>, ScimRepositoryError> {
        let row = sqlx::query_as!(
            UserRow,
            r#"
            SELECT id, username, display_name, password_hash, email, is_admin,
                   storage_quota, theme as "theme: _", created_at, updated_at, disabled_at,
                   name, surname, avatar_path, email_sharing_enabled, trash_retention_days, tenant_id,
                   dashboard_config as "dashboard_config: _"
            FROM users
            WHERE external_id = $1 AND tenant_id = $2
            "#,
            external_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .into_repository_result()
        .await?;

        row.map(decode_user_row).transpose()
    }

    async fn create_user(&self, user: &User, external_id: &str) -> Result<(), ScimRepositoryError> {
        sqlx::query!(
            r#"
            INSERT INTO users (
                id, username, display_name, password_hash, email, is_admin,
                storage_quota, theme, created_at, updated_at, disabled_at,
                name, surname, avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, external_id
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
            "#,
            user.id,
            user.username,
            user.display_name,
            user.password_hash,
            user.email,
            user.is_admin,
            user.storage_quota,
            user.theme.to_string(),
            user.created_at,
            user.updated_at,
            user.disabled_at,
            user.name,
            user.surname,
            user.avatar_path,
            user.email_sharing_enabled,
            user.trash_retention_days,
            user.tenant_id,
            external_id
        )
        .execute(&self.pool)
        .into_write_result("user")
        .await?;

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn update_user(
        &self,
        tenant_id: Uuid,
        user_id: uuid::Uuid,
        display_name: &str,
        email: &str,
        name: Option<&str>,
        surname: Option<&str>,
        disabled_at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<(), ScimRepositoryError> {
        let mut tx = self.pool.begin().into_repository_result().await?;
        lock_tenant_admin_grants(&mut tx, tenant_id)
            .into_repository_result()
            .await?;
        let was_disabled = sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT disabled_at FROM users WHERE id = $1 AND tenant_id = $2 FOR UPDATE",
        )
        .bind(user_id)
        .bind(tenant_id)
        .fetch_optional(&mut *tx)
        .into_repository_result()
        .await?;
        if disabled_at.is_some()
            && matches!(was_disabled.as_ref(), Some(None))
            && removal_would_leave_no_enabled_admin(&mut tx, tenant_id, user_id)
                .into_repository_result()
                .await?
        {
            return Err(ScimRepositoryError::Conflict(
                "Cannot disable the last enabled organization administrator".into(),
            ));
        }
        sqlx::query!(
            r#"
            UPDATE users
            SET display_name = $2,
                email = $3,
                name = $4,
                surname = $5,
                disabled_at = $6,
                updated_at = NOW()
            WHERE id = $1 AND tenant_id = $7
            "#,
            user_id,
            display_name,
            email,
            name,
            surname,
            disabled_at,
            tenant_id
        )
        .execute(&mut *tx)
        .into_write_result("user")
        .await?;

        if was_disabled.flatten().is_some() || disabled_at.is_some() {
            revoke_for_scim_lifecycle(&mut tx, tenant_id, user_id, self.correlation_id.as_deref())
                .into_repository_result()
                .await?;
        }
        tx.commit().into_repository_result().await?;

        Ok(())
    }

    async fn set_user_disabled(
        &self,
        tenant_id: Uuid,
        external_id: &str,
        disabled: bool,
    ) -> Result<(), ScimRepositoryError> {
        let mut tx = self.pool.begin().into_repository_result().await?;
        lock_tenant_admin_grants(&mut tx, tenant_id)
            .into_repository_result()
            .await?;
        let target = sqlx::query_as::<_, (Uuid, Option<chrono::DateTime<chrono::Utc>>)>(
            "SELECT id, disabled_at FROM users WHERE external_id = $1 AND tenant_id = $2 FOR UPDATE",
        )
        .bind(external_id)
        .bind(tenant_id)
        .fetch_optional(&mut *tx)
        .into_repository_result()
        .await?;
        if disabled {
            if let Some((user_id, None)) = target.as_ref() {
                if removal_would_leave_no_enabled_admin(&mut tx, tenant_id, *user_id)
                    .into_repository_result()
                    .await?
                {
                    return Err(ScimRepositoryError::Conflict(
                        "Cannot disable the last enabled organization administrator".into(),
                    ));
                }
            }
        }
        set_user_disabled_at(
            &mut *tx,
            DisableUserTarget::ExternalId {
                external_id,
                tenant_id,
            },
            None,
            if disabled {
                Some(chrono::Utc::now())
            } else {
                None
            },
        )
        .into_repository_result()
        .await?;
        if let Some((user_id, was_disabled_at)) = target {
            if disabled || was_disabled_at.is_some() {
                revoke_for_scim_lifecycle(
                    &mut tx,
                    tenant_id,
                    user_id,
                    self.correlation_id.as_deref(),
                )
                .into_repository_result()
                .await?;
            }
        }
        tx.commit().into_repository_result().await?;

        Ok(())
    }

    async fn find_group_by_external_id(
        &self,
        tenant_id: Uuid,
        external_id: &str,
    ) -> Result<Option<GroupRecord>, ScimRepositoryError> {
        let row = sqlx::query_as!(
            GroupRecordRow,
            r#"
            SELECT id, external_id, name
            FROM user_groups
            WHERE external_id = $1 AND tenant_id = $2
            "#,
            external_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .into_repository_result()
        .await?;

        Ok(row.map(|r| GroupRecord {
            id: r.id,
            external_id: r.external_id.unwrap_or_default(),
            name: r.name,
        }))
    }

    async fn create_group(
        &self,
        tenant_id: Uuid,
        external_id: &str,
        display_name: &str,
    ) -> Result<uuid::Uuid, ScimRepositoryError> {
        let id = uuid::Uuid::new_v4();

        sqlx::query!(
            r#"
            INSERT INTO user_groups (id, name, external_id, created_by, tenant_id)
            VALUES ($1, $2, $3, NULL, $4)
            "#,
            id,
            display_name,
            external_id,
            tenant_id
        )
        .execute(&self.pool)
        .into_write_result("group")
        .await?;

        Ok(id)
    }

    async fn update_group(
        &self,
        tenant_id: Uuid,
        external_id: &str,
        display_name: &str,
    ) -> Result<(), ScimRepositoryError> {
        sqlx::query!(
            r#"
            UPDATE user_groups
            SET name = $2,
                updated_at = NOW()
            WHERE external_id = $1 AND tenant_id = $3
            "#,
            external_id,
            display_name,
            tenant_id
        )
        .execute(&self.pool)
        .into_repository_result()
        .await?;

        Ok(())
    }

    async fn delete_group(
        &self,
        tenant_id: Uuid,
        external_id: &str,
    ) -> Result<(), ScimRepositoryError> {
        sqlx::query!(
            "DELETE FROM user_groups WHERE external_id = $1 AND tenant_id = $2",
            external_id,
            tenant_id
        )
        .execute(&self.pool)
        .into_repository_result()
        .await?;

        Ok(())
    }

    async fn find_user_id_by_external_id(
        &self,
        tenant_id: Uuid,
        external_id: &str,
    ) -> Result<Option<uuid::Uuid>, ScimRepositoryError> {
        let id: Option<uuid::Uuid> = sqlx::query_scalar!(
            "SELECT id FROM users WHERE external_id = $1 AND tenant_id = $2",
            external_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .into_repository_result()
        .await?;

        Ok(id)
    }

    async fn get_group_members(
        &self,
        tenant_id: Uuid,
        group_id: uuid::Uuid,
    ) -> Result<Vec<uuid::Uuid>, ScimRepositoryError> {
        // Both legs of the membership must belong to the organization: the
        // group (defense in depth) and the member user.
        let members: Vec<uuid::Uuid> = sqlx::query_scalar!(
            "SELECT gm.user_id FROM group_members gm WHERE gm.group_id = $1 \
                AND EXISTS (SELECT 1 FROM user_groups g WHERE g.id = gm.group_id AND g.tenant_id = $2) \
                AND EXISTS (SELECT 1 FROM users u WHERE u.id = gm.user_id AND u.tenant_id = $2)",
            group_id,
            tenant_id
        )
        .fetch_all(&self.pool)
        .into_repository_result()
        .await?;

        Ok(members)
    }

    async fn add_group_member(
        &self,
        tenant_id: Uuid,
        group_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), ScimRepositoryError> {
        // The membership is written only when both the group and the user
        // belong to the configured organization.
        sqlx::query!(
            r#"
            INSERT INTO group_members (group_id, user_id, added_by)
            SELECT $1, $2, NULL
            WHERE EXISTS (
                SELECT 1
                FROM user_groups g
                JOIN users u ON u.id = $2
                WHERE g.id = $1 AND g.tenant_id = $3 AND u.tenant_id = $3
            )
            ON CONFLICT (group_id, user_id) DO NOTHING
            "#,
            group_id,
            user_id,
            tenant_id
        )
        .execute(&self.pool)
        .into_repository_result()
        .await?;

        Ok(())
    }

    async fn remove_group_member(
        &self,
        tenant_id: Uuid,
        group_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), ScimRepositoryError> {
        sqlx::query!(
            "DELETE FROM group_members gm WHERE gm.group_id = $1 AND gm.user_id = $2 \
                AND EXISTS (SELECT 1 FROM user_groups g WHERE g.id = gm.group_id AND g.tenant_id = $3) \
                AND EXISTS (SELECT 1 FROM users u WHERE u.id = gm.user_id AND u.tenant_id = $3)",
            group_id,
            user_id,
            tenant_id
        )
        .execute(&self.pool)
        .into_repository_result()
        .await?;

        Ok(())
    }

    async fn clear_group_members(
        &self,
        tenant_id: Uuid,
        group_id: Uuid,
    ) -> Result<(), ScimRepositoryError> {
        // Per-row user leg: in-scope memberships are cleared, cross-tenant
        // member rows survive.
        sqlx::query!(
            "DELETE FROM group_members gm WHERE gm.group_id = $1 \
                AND EXISTS (SELECT 1 FROM user_groups g WHERE g.id = gm.group_id AND g.tenant_id = $2) \
                AND EXISTS (SELECT 1 FROM users u WHERE u.id = gm.user_id AND u.tenant_id = $2)",
            group_id,
            tenant_id
        )
        .execute(&self.pool)
        .into_repository_result()
        .await?;

        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct GroupRecordRow {
    id: uuid::Uuid,
    external_id: Option<String>,
    name: String,
}

#[cfg(test)]
mod tests {
    use super::{decode_user_row, repository_error, unique_conflict, UserRow};
    use chrono::Utc;
    use rustshare_core::domain::{DashboardConfig, UserId};
    use rustshare_core::services::ScimRepositoryError;

    #[test]
    fn unique_directory_conflict_is_generic() {
        assert!(matches!(
            unique_conflict("user", Some("23505")),
            Some(ScimRepositoryError::Conflict(detail))
                if detail == "a user with the same identifying value already exists in the directory"
        ));
        assert!(unique_conflict("user", Some("23503")).is_none());
    }

    #[test]
    fn database_failure_stays_a_database_error() {
        assert!(matches!(
            repository_error(sqlx::Error::RowNotFound),
            ScimRepositoryError::Database(_)
        ));
    }

    #[test]
    fn invalid_user_theme_maps_to_database_error() {
        let now = Utc::now();
        let row = UserRow {
            id: UserId::new_v4(),
            username: "alice".to_string(),
            display_name: "Alice".to_string(),
            password_hash: "hash".to_string(),
            email: "alice@example.com".to_string(),
            is_admin: false,
            storage_quota: 0,
            theme: "Dark".to_string(),
            created_at: now,
            updated_at: now,
            disabled_at: None,
            name: None,
            surname: None,
            avatar_path: None,
            email_sharing_enabled: true,
            trash_retention_days: None,
            tenant_id: uuid::Uuid::new_v4(),
            dashboard_config: sqlx::types::Json(DashboardConfig::default()),
        };

        assert!(matches!(
            decode_user_row(row),
            Err(ScimRepositoryError::Database(_))
        ));
    }
}
