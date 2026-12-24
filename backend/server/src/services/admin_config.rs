//! Persistence for installation-admin OIDC, SMTP, and security configuration.

use crate::{oidc_runtime::OIDC_CONFIG_ID, services::admin_actions::insert_admin_action};
use rustshare_storage::{MetadataStore, SecurityConfig};
use sqlx::PgPool;
use uuid::{uuid, Uuid};

const SMTP_CONFIG_ID: Uuid = uuid!("00000000-0000-0000-0000-000000000002");

pub enum ConfigUpdateError<E> {
    Database(sqlx::Error),
    Prepare(E),
}

impl<E> From<sqlx::Error> for ConfigUpdateError<E> {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(sqlx::FromRow)]
pub struct OidcConfigRow {
    pub id: Uuid,
    pub enabled: bool,
    pub provider_name: Option<String>,
    pub client_id: Option<String>,
    pub client_secret_enc: Option<String>,
    pub issuer_url: Option<String>,
    pub redirect_url: Option<String>,
    pub login_label: Option<String>,
    pub scopes: Option<Vec<String>>,
    pub auto_provision_users: bool,
    pub device_pair_code_ttl_seconds: Option<i32>,
    pub updated_by: Option<Uuid>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

pub struct OidcConfigValues {
    pub enabled: bool,
    pub provider_name: Option<String>,
    pub client_id: Option<String>,
    pub client_secret_enc: Option<String>,
    pub issuer_url: Option<String>,
    pub redirect_url: Option<String>,
    pub login_label: Option<String>,
    pub scopes: Option<Vec<String>>,
    pub auto_provision_users: bool,
    pub device_pair_code_ttl_seconds: Option<i32>,
}

#[derive(sqlx::FromRow)]
pub struct SmtpConfigRow {
    pub id: Uuid,
    pub enabled: bool,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub username: Option<String>,
    pub password_enc: Option<String>,
    pub from_address: Option<String>,
    pub from_name: Option<String>,
    pub tls_mode: Option<String>,
    pub updated_by: Option<Uuid>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

pub struct SmtpConfigValues {
    pub enabled: bool,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub username: Option<String>,
    pub password_enc: Option<String>,
    pub from_address: Option<String>,
    pub from_name: Option<String>,
    pub tls_mode: Option<String>,
}

pub async fn get_oidc_config(pool: &PgPool) -> Result<Option<OidcConfigRow>, sqlx::Error> {
    sqlx::query_as::<_, OidcConfigRow>(
        "SELECT id, enabled, provider_name, client_id, client_secret_enc,
                issuer_url, redirect_url, login_label, scopes, auto_provision_users, device_pair_code_ttl_seconds,
                updated_by, updated_at
         FROM oidc_config
         WHERE id = $1",
    )
    .bind(OIDC_CONFIG_ID)
    .fetch_optional(pool)
    .await
}

pub async fn update_oidc_config<E>(
    pool: &PgPool,
    actor_id: Uuid,
    prepare: impl FnOnce(OidcConfigRow) -> Result<OidcConfigValues, E>,
) -> Result<Option<OidcConfigRow>, ConfigUpdateError<E>> {
    let mut tx = pool.begin().await?;
    let Some(current) = sqlx::query_as::<_, OidcConfigRow>(
        "SELECT id, enabled, provider_name, client_id, client_secret_enc,
                issuer_url, redirect_url, login_label, scopes, auto_provision_users, device_pair_code_ttl_seconds,
                updated_by, updated_at
         FROM oidc_config
         WHERE id = $1
         FOR UPDATE",
    )
    .bind(OIDC_CONFIG_ID)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };
    let values = prepare(current).map_err(ConfigUpdateError::Prepare)?;

    let row = sqlx::query_as::<_, OidcConfigRow>(
        "UPDATE oidc_config
         SET enabled                       = $2,
             provider_name                 = $3,
             client_id                     = $4,
             client_secret_enc             = $5,
             issuer_url                    = $6,
             redirect_url                  = $7,
             login_label                   = $8,
             scopes                        = $9,
             auto_provision_users          = $10,
             device_pair_code_ttl_seconds  = $11,
             updated_by                    = $12,
             updated_at                    = NOW()
         WHERE id = $1
         RETURNING id, enabled, provider_name, client_id, client_secret_enc,
                   issuer_url, redirect_url, login_label, scopes, auto_provision_users, device_pair_code_ttl_seconds,
                   updated_by, updated_at",
    )
    .bind(OIDC_CONFIG_ID)
    .bind(values.enabled)
    .bind(values.provider_name)
    .bind(values.client_id)
    .bind(values.client_secret_enc)
    .bind(values.issuer_url)
    .bind(values.redirect_url)
    .bind(values.login_label)
    .bind(values.scopes)
    .bind(values.auto_provision_users)
    .bind(values.device_pair_code_ttl_seconds)
    .bind(actor_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };

    insert_admin_action(
        &mut tx,
        actor_id,
        "config.oidc_updated",
        None,
        None,
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(row))
}

pub async fn get_smtp_config(pool: &PgPool) -> Result<Option<SmtpConfigRow>, sqlx::Error> {
    sqlx::query_as::<_, SmtpConfigRow>(
        "SELECT id, enabled, host, port, username, password_enc,
                from_address, from_name, tls_mode, updated_by, updated_at
         FROM smtp_config
         WHERE id = $1",
    )
    .bind(SMTP_CONFIG_ID)
    .fetch_optional(pool)
    .await
}

pub async fn update_smtp_config<E>(
    pool: &PgPool,
    actor_id: Uuid,
    prepare: impl FnOnce(SmtpConfigRow) -> Result<SmtpConfigValues, E>,
) -> Result<Option<SmtpConfigRow>, ConfigUpdateError<E>> {
    let mut tx = pool.begin().await?;
    let Some(current) = sqlx::query_as::<_, SmtpConfigRow>(
        "SELECT id, enabled, host, port, username, password_enc,
                from_address, from_name, tls_mode, updated_by, updated_at
         FROM smtp_config
         WHERE id = $1
         FOR UPDATE",
    )
    .bind(SMTP_CONFIG_ID)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };
    let values = prepare(current).map_err(ConfigUpdateError::Prepare)?;

    let row = sqlx::query_as::<_, SmtpConfigRow>(
        "UPDATE smtp_config
         SET enabled      = $2,
             host         = $3,
             port         = $4,
             username     = $5,
             password_enc = $6,
             from_address = $7,
             from_name    = $8,
             tls_mode     = $9,
             updated_by   = $10,
             updated_at   = NOW()
         WHERE id = $1
         RETURNING id, enabled, host, port, username, password_enc,
                   from_address, from_name, tls_mode, updated_by, updated_at",
    )
    .bind(SMTP_CONFIG_ID)
    .bind(values.enabled)
    .bind(values.host)
    .bind(values.port)
    .bind(values.username)
    .bind(values.password_enc)
    .bind(values.from_address)
    .bind(values.from_name)
    .bind(values.tls_mode)
    .bind(actor_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };

    insert_admin_action(
        &mut tx,
        actor_id,
        "config.smtp_updated",
        None,
        None,
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(row))
}

pub async fn get_admin_email(pool: &PgPool, actor_id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>("SELECT email FROM users WHERE id = $1")
        .bind(actor_id)
        .fetch_optional(pool)
        .await
}

pub async fn get_security_config(
    metadata_store: &MetadataStore,
) -> Result<Option<SecurityConfig>, anyhow::Error> {
    metadata_store.get_security_config().await
}

pub async fn update_security_config(
    pool: &PgPool,
    metadata_store: &MetadataStore,
    actor_id: Uuid,
    login_protection_enabled: Option<bool>,
    max_login_attempts: Option<i32>,
    login_block_duration_minutes: Option<i32>,
) -> Result<SecurityConfig, ConfigUpdateError<anyhow::Error>> {
    let mut tx = pool.begin().await?;
    let config = metadata_store
        .update_security_config_in_tx(
            &mut tx,
            login_protection_enabled,
            max_login_attempts,
            login_block_duration_minutes,
        )
        .await
        .map_err(ConfigUpdateError::Prepare)?;
    insert_admin_action(
        &mut tx,
        actor_id,
        "config.security_updated",
        None,
        None,
        serde_json::json!({
            "login_protection_enabled": config.login_protection_enabled,
            "max_login_attempts": config.max_login_attempts,
            "login_block_duration_minutes": config.login_block_duration_minutes,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(config)
}
