use chrono::{DateTime, Utc};
use rustshare_core::domain::{DashboardConfig, Theme, User, UserId};
use sqlx::PgPool;
use uuid::Uuid;

fn decode_error(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.into(),
    )))
}

/// SQLx row projection for the `users` table.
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

/// Repository for user database operations.
pub struct UserRepository {
    /// The database pool (public for use by other repositories).
    pub pool: PgPool,
}

impl UserRepository {
    /// Create a new UserRepository with the given database pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Find user by email (case-insensitive) within a tenant.
    pub async fn find_by_email(
        &self,
        email: &str,
        tenant_id: Uuid,
    ) -> anyhow::Result<Option<User>> {
        let email_lower = email.trim().to_lowercase();

        let row = sqlx::query_as!(
            UserRow,
            r#"
            SELECT id, username, display_name, password_hash, email, is_admin,
                   storage_quota, theme as "theme: _", created_at, updated_at, disabled_at, name, surname,
                   avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, dashboard_config as "dashboard_config: _"
            FROM users
            WHERE LOWER(email) = $1 AND tenant_id = $2
            "#,
            email_lower,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(anyhow::Error::from)?;

        row.map(UserRow::into_domain)
            .transpose()
            .map_err(Into::into)
    }

    /// Find a user by ID.
    ///
    /// User IDs are globally unique, so a tenant filter is not required for
    /// ID-based lookups. This avoids a circular dependency when resolving the
    /// tenant for an authenticated user.
    pub async fn get_by_id(&self, user_id: UserId) -> anyhow::Result<Option<User>> {
        let row = sqlx::query_as!(
            UserRow,
            r#"
            SELECT id, username, display_name, password_hash, email, is_admin,
                   storage_quota, theme as "theme: _", created_at, updated_at, disabled_at, name, surname,
                   avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, dashboard_config as "dashboard_config: _"
            FROM users
            WHERE id = $1
            "#,
            user_id
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(anyhow::Error::from)?;

        row.map(UserRow::into_domain)
            .transpose()
            .map_err(Into::into)
    }

    /// Get the tenant ID for an enabled user, if present.
    pub async fn get_active_tenant_id_for_user(
        &self,
        user_id: UserId,
    ) -> anyhow::Result<Option<Uuid>> {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT tenant_id FROM users WHERE id = $1 AND disabled_at IS NULL",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Into::into)
    }

    /// Update user's theme preference, scoped to a tenant.
    pub async fn update_theme(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
        theme: Theme,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"
            UPDATE users
            SET theme = $1, updated_at = NOW()
            WHERE id = $2 AND tenant_id = $3
            "#,
            theme.to_string(),
            user_id,
            tenant_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Get tenant ID for a user
    pub async fn get_tenant_id_for_user(&self, user_id: UserId) -> anyhow::Result<Option<Uuid>> {
        let row = sqlx::query!(r#"SELECT tenant_id FROM users WHERE id = $1"#, user_id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|r| r.tenant_id))
    }

    /// List users by tenant ID.
    pub async fn list_by_tenant(&self, tenant_id: Uuid) -> anyhow::Result<Vec<User>> {
        let rows = sqlx::query_as!(
            UserRow,
            r#"
            SELECT id, username, display_name, password_hash, email, is_admin,
                   storage_quota, theme as "theme: _", created_at, updated_at, disabled_at, 
                   trash_retention_days, tenant_id, name, surname, avatar_path,
                   email_sharing_enabled, dashboard_config as "dashboard_config: _"
            FROM users
            WHERE tenant_id = $1
            "#,
            tenant_id
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(UserRow::into_domain)
            .collect::<sqlx::Result<Vec<_>>>()
            .map_err(Into::into)
    }
}

// Implement UserOps trait for UserRepository
impl rustshare_core::services::UserOps for UserRepository {
    async fn find_by_email(
        &self,
        email: &str,
        tenant_id: Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::User>> {
        self.find_by_email(email, tenant_id).await
    }

    async fn get_by_id(
        &self,
        user_id: rustshare_core::domain::UserId,
    ) -> anyhow::Result<Option<rustshare_core::domain::User>> {
        self.get_by_id(user_id).await
    }

    async fn get_tenant_id_for_user(
        &self,
        user_id: rustshare_core::domain::UserId,
    ) -> anyhow::Result<Option<uuid::Uuid>> {
        self.get_tenant_id_for_user(user_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_user_row(theme: &str) -> UserRow {
        let now = Utc::now();
        UserRow {
            id: UserId::new_v4(),
            username: "alice".to_string(),
            display_name: "Alice".to_string(),
            password_hash: "hash".to_string(),
            email: "alice@example.com".to_string(),
            is_admin: false,
            storage_quota: 0,
            theme: theme.to_string(),
            created_at: now,
            updated_at: now,
            disabled_at: None,
            name: None,
            surname: None,
            avatar_path: None,
            email_sharing_enabled: true,
            trash_retention_days: None,
            tenant_id: Uuid::new_v4(),
            dashboard_config: sqlx::types::Json(DashboardConfig::default()),
        }
    }

    #[test]
    fn user_row_maps_canonical_theme_and_dashboard_config() {
        let dashboard_config = DashboardConfig {
            enabled_applications: vec!["io.elembra.notes".to_string()],
            application_order: vec!["io.elembra.notes".to_string()],
            sections: Vec::new(),
        };
        let mut row = test_user_row("dark");
        row.dashboard_config = sqlx::types::Json(dashboard_config.clone());

        let user = row.into_domain().expect("valid user row");

        assert_eq!(user.theme, Theme::Dark);
        assert_eq!(user.dashboard_config, dashboard_config);
    }

    #[test]
    fn user_row_rejects_invalid_and_non_canonical_themes() {
        for invalid in ["sepia", "Dark", "DARK", " dark", ""] {
            let error = test_user_row(invalid)
                .into_domain()
                .expect_err("invalid theme should fail");
            assert!(
                matches!(error, sqlx::Error::Decode(_)),
                "{invalid:?}: {error}"
            );
        }
    }
}
