use chrono::{DateTime, Utc};
use rustshare_core::domain::{ApplicationUserPreference, UserId};
use sqlx::PgPool;

#[derive(Debug, sqlx::FromRow)]
struct ApplicationUserPreferenceRow {
    user_id: UserId,
    application_id: String,
    enabled: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl ApplicationUserPreferenceRow {
    fn into_domain(self) -> ApplicationUserPreference {
        ApplicationUserPreference {
            user_id: self.user_id,
            application_id: self.application_id,
            enabled: self.enabled,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

pub struct ApplicationUserPreferenceRepository {
    pool: PgPool,
}

impl ApplicationUserPreferenceRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn get_for_user(
        &self,
        user_id: UserId,
    ) -> anyhow::Result<Vec<ApplicationUserPreference>> {
        let rows = sqlx::query_as::<_, ApplicationUserPreferenceRow>(
            r#"
            SELECT user_id, application_id, enabled, created_at, updated_at
            FROM application_user_preferences
            WHERE user_id = $1
            ORDER BY application_id
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(ApplicationUserPreferenceRow::into_domain)
            .collect())
    }

    pub async fn get_for_user_and_application(
        &self,
        user_id: UserId,
        application_id: &str,
    ) -> anyhow::Result<Option<ApplicationUserPreference>> {
        let row = sqlx::query_as::<_, ApplicationUserPreferenceRow>(
            r#"
            SELECT user_id, application_id, enabled, created_at, updated_at
            FROM application_user_preferences
            WHERE user_id = $1 AND application_id = $2
            "#,
        )
        .bind(user_id)
        .bind(application_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(ApplicationUserPreferenceRow::into_domain))
    }

    pub async fn set_enabled(
        &self,
        user_id: UserId,
        application_id: &str,
        enabled: bool,
    ) -> anyhow::Result<ApplicationUserPreference> {
        let row = sqlx::query_as::<_, ApplicationUserPreferenceRow>(
            r#"
            INSERT INTO application_user_preferences (user_id, application_id, enabled)
            VALUES ($1, $2, $3)
            ON CONFLICT (user_id, application_id)
            DO UPDATE SET enabled = $3, updated_at = NOW()
            RETURNING user_id, application_id, enabled, created_at, updated_at
            "#,
        )
        .bind(user_id)
        .bind(application_id)
        .bind(enabled)
        .fetch_one(&self.pool)
        .await?;

        Ok(row.into_domain())
    }

    pub async fn seed_defaults(&self, user_id: UserId) -> anyhow::Result<()> {
        let defaults = [
            ("io.elembra.notes", true),
            ("io.elembra.kanban", true),
            ("io.elembra.brainstorming", true),
        ];

        for (key, enabled) in defaults {
            sqlx::query(
                r#"
                INSERT INTO application_user_preferences (user_id, application_id, enabled)
                VALUES ($1, $2, $3)
                ON CONFLICT (user_id, application_id) DO NOTHING
                "#,
            )
            .bind(user_id)
            .bind(key)
            .bind(enabled)
            .execute(&self.pool)
            .await?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_maps_to_domain_preference() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(5);
        let row = ApplicationUserPreferenceRow {
            user_id: UserId::nil(),
            application_id: "io.elembra.notes".to_string(),
            enabled: true,
            created_at,
            updated_at,
        };

        let preference = row.into_domain();

        assert_eq!(preference.user_id, UserId::nil());
        assert_eq!(preference.application_id, "io.elembra.notes");
        assert!(preference.enabled);
        assert_eq!(preference.created_at, created_at);
        assert_eq!(preference.updated_at, updated_at);
    }
}
