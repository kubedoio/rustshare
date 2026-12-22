//! Persistence for installation-admin workflow configuration.
//!
//! Workflow lookups intentionally match by `id` across the installation and are
//! not tenant-scoped, preserving the existing endpoint behavior.

use crate::services::admin_actions::insert_admin_action;
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const INVITE_EMAIL_WORKFLOW_KEY: &str = "invite_email";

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

#[derive(Debug, Default)]
pub struct WorkflowUpdate {
    pub subject: Option<String>,
    pub body: Option<String>,
    pub terms_enabled: Option<bool>,
    pub terms_text: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug)]
pub enum WorkflowError {
    Database(sqlx::Error),
    NotFound,
    EnableRequiresInviteEmail,
    SmtpNotConfigured,
}

impl From<sqlx::Error> for WorkflowError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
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

    /// Fetch one workflow by its installation-wide identifier.
    pub async fn get(pool: &PgPool, id: Uuid) -> Result<WorkflowRow, WorkflowError> {
        sqlx::query_as::<_, WorkflowRow>(
            "SELECT id, key, name, trigger_type, status, subject, body, terms_enabled, terms_text,
                    created_at, updated_at, updated_by
             FROM workflows
             WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(WorkflowError::NotFound)
    }

    /// Update a workflow and record `workflow.updated` in the same transaction.
    pub async fn update(
        pool: &PgPool,
        id: Uuid,
        actor_id: Uuid,
        update: WorkflowUpdate,
    ) -> Result<WorkflowRow, WorkflowError> {
        let mut tx = pool.begin().await?;
        let row = sqlx::query_as::<_, WorkflowRow>(
            "UPDATE workflows
             SET subject = COALESCE($2, subject),
                 body = COALESCE($3, body),
                 terms_enabled = COALESCE($4, terms_enabled),
                 terms_text = COALESCE($5, terms_text),
                 status = COALESCE($6, status),
                 updated_by = $7,
                 updated_at = NOW()
             WHERE id = $1
             RETURNING id, key, name, trigger_type, status, subject, body, terms_enabled, terms_text,
                       created_at, updated_at, updated_by",
        )
        .bind(id)
        .bind(update.subject)
        .bind(update.body)
        .bind(update.terms_enabled)
        .bind(update.terms_text)
        .bind(update.status)
        .bind(actor_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(WorkflowError::NotFound)?;

        insert_admin_action(
            &mut tx,
            actor_id,
            "workflow.updated",
            Some("workflow"),
            Some(id),
            json!({}),
        )
        .await?;
        tx.commit().await?;

        Ok(row)
    }

    /// Activate a workflow after validation and record `workflow.enabled` atomically.
    pub async fn enable(
        pool: &PgPool,
        id: Uuid,
        actor_id: Uuid,
    ) -> Result<WorkflowRow, WorkflowError> {
        // Installation-wide lookup by id (no tenant scope), preserving existing behavior.
        let workflow = sqlx::query_as::<_, WorkflowRow>(
            "SELECT id, key, name, trigger_type, status, subject, body, terms_enabled, terms_text,
                    created_at, updated_at, updated_by
             FROM workflows
             WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(WorkflowError::NotFound)?;

        validate_enable_key(&workflow.key)?;

        let smtp_ok: bool = sqlx::query_scalar(
            "SELECT EXISTS(
            SELECT 1 FROM smtp_config
            WHERE id = '00000000-0000-0000-0000-000000000002'
              AND enabled = true
              AND host IS NOT NULL
              AND port IS NOT NULL
              AND from_address IS NOT NULL
        )",
        )
        .fetch_one(pool)
        .await?;

        validate_smtp_ready(smtp_ok)?;

        let mut tx = pool.begin().await?;
        let row = sqlx::query_as::<_, WorkflowRow>(
            "UPDATE workflows
             SET status = 'active', updated_by = $2, updated_at = NOW()
             WHERE id = $1
             RETURNING id, key, name, trigger_type, status, subject, body, terms_enabled, terms_text,
                       created_at, updated_at, updated_by",
        )
        .bind(id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await?;

        insert_admin_action(
            &mut tx,
            actor_id,
            "workflow.enabled",
            Some("workflow"),
            Some(id),
            json!({}),
        )
        .await?;
        tx.commit().await?;

        Ok(row)
    }

    /// Return a workflow to draft and record `workflow.disabled` in one transaction.
    pub async fn disable(
        pool: &PgPool,
        id: Uuid,
        actor_id: Uuid,
    ) -> Result<WorkflowRow, WorkflowError> {
        let mut tx = pool.begin().await?;
        let row = sqlx::query_as::<_, WorkflowRow>(
            "UPDATE workflows
             SET status = 'draft', updated_by = $2, updated_at = NOW()
             WHERE id = $1
             RETURNING id, key, name, trigger_type, status, subject, body, terms_enabled, terms_text,
                       created_at, updated_at, updated_by",
        )
        .bind(id)
        .bind(actor_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(WorkflowError::NotFound)?;

        insert_admin_action(
            &mut tx,
            actor_id,
            "workflow.disabled",
            Some("workflow"),
            Some(id),
            json!({}),
        )
        .await?;
        tx.commit().await?;

        Ok(row)
    }
}

fn validate_enable_key(key: &str) -> Result<(), WorkflowError> {
    if key == INVITE_EMAIL_WORKFLOW_KEY {
        Ok(())
    } else {
        Err(WorkflowError::EnableRequiresInviteEmail)
    }
}

fn validate_smtp_ready(configured_and_enabled: bool) -> Result<(), WorkflowError> {
    if configured_and_enabled {
        Ok(())
    } else {
        Err(WorkflowError::SmtpNotConfigured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_invite_email_workflow_can_be_enabled() {
        assert!(validate_enable_key("invite_email").is_ok());
        assert!(matches!(
            validate_enable_key("reminder_email"),
            Err(WorkflowError::EnableRequiresInviteEmail)
        ));
    }

    #[test]
    fn smtp_must_be_configured_and_enabled_before_activation() {
        assert!(validate_smtp_ready(true).is_ok());
        assert!(matches!(
            validate_smtp_ready(false),
            Err(WorkflowError::SmtpNotConfigured)
        ));
    }
}
