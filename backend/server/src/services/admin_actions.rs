//! Shared admin action audit persistence.

use crate::services::admin_audit_projection::project_audit_detail;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// Insert an admin action in the same transaction as its corresponding mutation.
pub async fn insert_admin_action(
    tx: &mut Transaction<'_, Postgres>,
    actor_id: Uuid,
    action_type: &str,
    target_type: Option<&str>,
    target_id: Option<Uuid>,
    detail: serde_json::Value,
) -> Result<(), sqlx::Error> {
    let detail = project_audit_detail("admin_action", action_type, &detail);
    sqlx::query(
        r#"
        INSERT INTO admin_actions
            (actor_id, actor_principal_id, tenant_id, action_type, target_type, target_id, detail)
        VALUES ($1, $1, (SELECT tenant_id FROM users WHERE id = $1), $2, $3, $4, $5)
        "#,
    )
    .bind(actor_id)
    .bind(action_type)
    .bind(target_type)
    .bind(target_id)
    .bind(detail)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

/// Insert an admin action without joining a caller-owned transaction.
pub async fn insert_standalone_admin_action(
    pool: &PgPool,
    actor_id: Uuid,
    action_type: &str,
    target_type: Option<&str>,
    target_id: Option<Uuid>,
    detail: serde_json::Value,
) -> Result<(), sqlx::Error> {
    let detail = project_audit_detail("admin_action", action_type, &detail);
    sqlx::query(
        r#"
        INSERT INTO admin_actions
            (actor_id, actor_principal_id, tenant_id, action_type, target_type, target_id, detail)
        VALUES ($1, $1, (SELECT tenant_id FROM users WHERE id = $1), $2, $3, $4, $5)
        "#,
    )
    .bind(actor_id)
    .bind(action_type)
    .bind(target_type)
    .bind(target_id)
    .bind(detail)
    .execute(pool)
    .await?;

    Ok(())
}
