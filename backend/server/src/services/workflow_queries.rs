//! Read-only queries for installation-admin workflow configuration.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub struct WorkflowRow {
    pub id: Uuid,
    pub key: String,
    pub name: String,
    pub trigger_type: String,
    pub status: String,
    pub subject: Option<String>,
    pub body: Option<String>,
    pub terms_enabled: bool,
    pub terms_text: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

pub struct WorkflowQueries;

impl WorkflowQueries {
    pub async fn list(pool: &PgPool) -> Result<Vec<WorkflowRow>, sqlx::Error> {
        sqlx::query_as::<_, WorkflowRow>(
            "SELECT id, key, name, trigger_type, status, subject, body, terms_enabled, terms_text,
                    created_at, updated_at, updated_by
             FROM workflows
             ORDER BY created_at ASC",
        )
        .fetch_all(pool)
        .await
    }
}
