//! Admin webhook configuration persistence and transactional audit handling.

use crate::services::admin_actions::insert_admin_action;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

const COLS: &str = "id, name, url, secret_enc, enabled, events, created_by, created_at, updated_at";

#[derive(sqlx::FromRow)]
pub(crate) struct WebhookRow {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) secret_enc: Option<String>,
    pub(crate) enabled: bool,
    pub(crate) events: Vec<String>,
    pub(crate) created_by: Option<Uuid>,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
    pub(crate) updated_at: chrono::DateTime<chrono::Utc>,
}

pub(crate) struct NewWebhook {
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) secret_enc: Option<String>,
    pub(crate) enabled: bool,
    pub(crate) events: Vec<String>,
}

pub(crate) struct WebhookUpdate {
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) secret_enc: Option<String>,
    pub(crate) enabled: bool,
    pub(crate) events: Vec<String>,
}

pub(crate) enum UpdateWebhookError<E> {
    Database(sqlx::Error),
    NotFound,
    Rejected(E),
}

pub(crate) enum DeleteWebhookOutcome {
    Deleted,
    NotFound,
}

pub(crate) async fn list(pool: &PgPool) -> Result<Vec<WebhookRow>, sqlx::Error> {
    sqlx::query_as::<_, WebhookRow>(&format!(
        "SELECT {COLS} FROM webhook_configs ORDER BY created_at DESC"
    ))
    .fetch_all(pool)
    .await
}

pub(crate) async fn get(
    pool: &PgPool,
    webhook_id: Uuid,
) -> Result<Option<WebhookRow>, sqlx::Error> {
    sqlx::query_as::<_, WebhookRow>(&format!("SELECT {COLS} FROM webhook_configs WHERE id = $1"))
        .bind(webhook_id)
        .fetch_optional(pool)
        .await
}

pub(crate) async fn create(
    pool: &PgPool,
    actor_id: Uuid,
    new: NewWebhook,
) -> Result<WebhookRow, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query_as::<_, WebhookRow>(&format!(
        "INSERT INTO webhook_configs (name, url, secret_enc, enabled, events, created_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING {COLS}"
    ))
    .bind(&new.name)
    .bind(&new.url)
    .bind(&new.secret_enc)
    .bind(new.enabled)
    .bind(&new.events)
    .bind(actor_id)
    .fetch_one(&mut *tx)
    .await?;

    let webhook_id = row.id;
    insert_admin_action(
        &mut tx,
        actor_id,
        "webhook.created",
        Some("webhook"),
        Some(webhook_id),
        json!({"name": new.name}),
    )
    .await?;
    tx.commit().await?;

    Ok(row)
}

pub(crate) async fn update<E, F>(
    pool: &PgPool,
    webhook_id: Uuid,
    actor_id: Uuid,
    resolve: F,
) -> Result<WebhookRow, UpdateWebhookError<E>>
where
    F: FnOnce(&WebhookRow) -> Result<WebhookUpdate, E>,
{
    let mut tx = pool.begin().await.map_err(UpdateWebhookError::Database)?;
    // Fetch current while holding the transaction used for the update and audit.
    let current = load_in_tx(&mut tx, webhook_id)
        .await
        .map_err(UpdateWebhookError::Database)?
        .ok_or(UpdateWebhookError::NotFound)?;

    let update = resolve(&current).map_err(UpdateWebhookError::Rejected)?;

    let row = sqlx::query_as::<_, WebhookRow>(&format!(
        "UPDATE webhook_configs
         SET name       = $2,
             url        = $3,
             secret_enc = $4,
             enabled    = $5,
             events     = $6,
             updated_at = NOW()
         WHERE id = $1
         RETURNING {COLS}"
    ))
    .bind(webhook_id)
    .bind(&update.name)
    .bind(&update.url)
    .bind(&update.secret_enc)
    .bind(update.enabled)
    .bind(&update.events)
    .fetch_optional(&mut *tx)
    .await
    .map_err(UpdateWebhookError::Database)?
    .ok_or(UpdateWebhookError::NotFound)?;

    insert_admin_action(
        &mut tx,
        actor_id,
        "webhook.updated",
        Some("webhook"),
        Some(webhook_id),
        json!({"name": update.name}),
    )
    .await
    .map_err(UpdateWebhookError::Database)?;
    tx.commit().await.map_err(UpdateWebhookError::Database)?;

    Ok(row)
}

pub(crate) async fn delete(
    pool: &PgPool,
    webhook_id: Uuid,
    actor_id: Uuid,
) -> Result<DeleteWebhookOutcome, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let result = sqlx::query!("DELETE FROM webhook_configs WHERE id = $1", webhook_id)
        .execute(&mut *tx)
        .await?;

    if result.rows_affected() == 0 {
        return Ok(DeleteWebhookOutcome::NotFound);
    }

    insert_admin_action(
        &mut tx,
        actor_id,
        "webhook.deleted",
        Some("webhook"),
        Some(webhook_id),
        json!({}),
    )
    .await?;
    tx.commit().await?;

    Ok(DeleteWebhookOutcome::Deleted)
}

async fn load_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    webhook_id: Uuid,
) -> Result<Option<WebhookRow>, sqlx::Error> {
    sqlx::query_as::<_, WebhookRow>(&format!("SELECT {COLS} FROM webhook_configs WHERE id = $1"))
        .bind(webhook_id)
        .fetch_optional(&mut **tx)
        .await
}
