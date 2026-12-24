//! Bounded persistence lookups for HTTP and WebSocket authentication.
//!
//! Handlers map these outcomes to their existing HTTP status and error
//! messages. Database errors are returned as `sqlx::Error` so callers keep
//! their generic authentication failure responses.

use rustshare_core::domain::{ShareId, UserId};
use sqlx::PgPool;
use uuid::Uuid;

/// Whether a share still exists, is unrevoked/unexpired, and the presented
/// share-session expiry is still in the future.
pub(crate) async fn share_is_active(
    pool: &PgPool,
    share_id: ShareId,
    session_expires_at: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM shares WHERE id=$1 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > NOW()) AND to_timestamp($2) > NOW())")
        .bind(share_id)
        .bind(session_expires_at)
        .fetch_one(pool)
        .await
}

/// Principal state returned by a WebSocket user-JWT lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WsUserAuthOutcome {
    Active {
        tenant_id: Uuid,
        credential_version: i64,
    },
    /// Disabled account, revoked credential generation, or stale token.
    Disabled,
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WsUserAuthRow {
    disabled: bool,
    tenant_id: Uuid,
    credential_rejected: bool,
    credential_version: i64,
}

fn classify_ws_user_auth(row: Option<WsUserAuthRow>) -> WsUserAuthOutcome {
    match row {
        Some(WsUserAuthRow { disabled: true, .. })
        | Some(WsUserAuthRow {
            disabled: false,
            credential_rejected: true,
            ..
        }) => WsUserAuthOutcome::Disabled,
        Some(WsUserAuthRow {
            disabled: false,
            tenant_id,
            credential_rejected: false,
            credential_version,
        }) => WsUserAuthOutcome::Active {
            tenant_id,
            credential_version,
        },
        None => WsUserAuthOutcome::NotFound,
    }
}

/// Load and evaluate the principal behind a WebSocket user JWT from the
/// authoritative `users` row (ADR-0040 D3, invariant A7).
pub(crate) async fn lookup_ws_user_auth(
    pool: &PgPool,
    user_id: UserId,
    token_iat: Option<i64>,
    token_credential_version: Option<i64>,
) -> Result<WsUserAuthOutcome, sqlx::Error> {
    let row: Option<(bool, Uuid, bool, i64)> = sqlx::query_as(
        "SELECT disabled_at IS NOT NULL, tenant_id, $2::bigint IS NOT NULL AND (credential_version <> $3 OR (credentials_revoked_at IS NOT NULL AND to_timestamp($2) <= credentials_revoked_at)), credential_version FROM users WHERE id = $1",
    )
    .bind(user_id)
    .bind(token_iat)
    .bind(token_credential_version)
    .fetch_optional(pool)
    .await?;

    Ok(classify_ws_user_auth(row.map(
        |(disabled, tenant_id, credential_rejected, credential_version)| WsUserAuthRow {
            disabled,
            tenant_id,
            credential_rejected,
            credential_version,
        },
    )))
}

/// Recheck a live user socket against the credential generation and tenant
/// captured at authentication time.
pub(crate) async fn user_credential_is_current(
    pool: &PgPool,
    user_id: UserId,
    tenant_id: Uuid,
    credential_version: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id=$1 AND tenant_id=$2 AND disabled_at IS NULL AND credential_version=$3)",
    )
    .bind(user_id)
    .bind(tenant_id)
    .bind(credential_version)
    .fetch_one(pool)
    .await
}

/// Principal resolved from a live WebSocket browser session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WsSessionPrincipal {
    pub(crate) user_id: UserId,
    pub(crate) tenant_id: Uuid,
    pub(crate) credential_version: i64,
}

/// Resolve a WebSocket session cookie token under the same user-row lock and
/// tenant-drift fail-closed checks as authentication-time resolution. A valid
/// session updates `last_seen_at` in the same transaction.
pub(crate) async fn resolve_ws_user_session(
    pool: &PgPool,
    session_token: &str,
) -> Result<Option<WsSessionPrincipal>, sqlx::Error> {
    let session_hash = rustshare_auth::hash_web_session_token(session_token);
    let mut tx = pool.begin().await?;
    let session_owner: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT user_id, tenant_id FROM user_sessions WHERE session_token_hash=$1")
            .bind(&session_hash)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((user_id, session_tenant_id)) = session_owner else {
        return Ok(None);
    };
    let user: Option<(bool, Uuid, i64)> = sqlx::query_as(
        "SELECT disabled_at IS NULL, tenant_id, credential_version FROM users WHERE id=$1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((true, tenant_id, credential_version)) = user else {
        return Ok(None);
    };
    if tenant_id != session_tenant_id {
        return Ok(None);
    }
    let session_is_current: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM user_sessions WHERE session_token_hash=$1 AND user_id=$2 AND tenant_id=$3 AND expires_at > clock_timestamp())",
    )
    .bind(&session_hash)
    .bind(user_id)
    .bind(tenant_id)
    .fetch_one(&mut *tx)
    .await?;
    if !session_is_current {
        return Ok(None);
    }
    sqlx::query(
        "UPDATE user_sessions SET last_seen_at=clock_timestamp() WHERE session_token_hash=$1",
    )
    .bind(session_hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(WsSessionPrincipal {
        user_id: UserId::from(user_id),
        tenant_id,
        credential_version,
    }))
}

/// Outcome of the HTTP bearer-JWT principal check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JwtPrincipalOutcome {
    Active {
        tenant_id: Uuid,
    },
    /// Disabled account, revoked credential generation, or mismatched
    /// credential version.
    Disabled,
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct JwtUserRow {
    disabled: bool,
    tenant_id: Uuid,
    credentials_revoked: bool,
    credential_version: i64,
}

fn classify_jwt_principal(
    row: Option<JwtUserRow>,
    claimed_credential_version: i64,
) -> JwtPrincipalOutcome {
    match row {
        None => JwtPrincipalOutcome::NotFound,
        Some(row)
            if row.disabled
                || row.credentials_revoked
                || row.credential_version != claimed_credential_version =>
        {
            JwtPrincipalOutcome::Disabled
        }
        Some(row) => JwtPrincipalOutcome::Active {
            tenant_id: row.tenant_id,
        },
    }
}

/// Resolve a bearer JWT's principal from the `users` row. The tenant always
/// comes from the row, never from the token claim.
pub(crate) async fn resolve_jwt_principal(
    pool: &PgPool,
    user_id: Uuid,
    token_iat: i64,
    claimed_credential_version: i64,
) -> Result<JwtPrincipalOutcome, sqlx::Error> {
    let row: (bool, Uuid, bool, i64) = match sqlx::query_as(
        "SELECT disabled_at IS NOT NULL, tenant_id, credentials_revoked_at IS NOT NULL AND to_timestamp($2) <= credentials_revoked_at, credential_version FROM users WHERE id = $1",
    )
    .bind(user_id)
    .bind(token_iat)
    .fetch_optional(pool)
    .await?
    {
        Some(row) => row,
        None => return Ok(JwtPrincipalOutcome::NotFound),
    };

    Ok(classify_jwt_principal(
        Some(JwtUserRow {
            disabled: row.0,
            tenant_id: row.1,
            credentials_revoked: row.2,
            credential_version: row.3,
        }),
        claimed_credential_version,
    ))
}

/// Outcome of resolving a bearer device token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceTokenOutcome {
    Active { user_id: Uuid, tenant_id: Uuid },
    InvalidToken,
    UserNotFound,
    AccountDisabled,
}

fn classify_device_token_user(user_id: Uuid, row: Option<(bool, Uuid)>) -> DeviceTokenOutcome {
    match row {
        None => DeviceTokenOutcome::UserNotFound,
        Some((true, _)) => DeviceTokenOutcome::AccountDisabled,
        Some((false, tenant_id)) => DeviceTokenOutcome::Active { user_id, tenant_id },
    }
}

/// Look up an active device token by hash, update `last_used_at`, and resolve
/// the owning user's enabled state and tenant.
pub(crate) async fn resolve_device_token(
    pool: &PgPool,
    token_hash: &str,
) -> Result<DeviceTokenOutcome, sqlx::Error> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT user_id FROM device_tokens WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;

    let Some((user_id,)) = row else {
        return Ok(DeviceTokenOutcome::InvalidToken);
    };

    sqlx::query("UPDATE device_tokens SET last_used_at = NOW() WHERE token_hash = $1")
        .bind(token_hash)
        .execute(pool)
        .await?;

    let row: Option<(bool, Uuid)> =
        sqlx::query_as("SELECT disabled_at IS NOT NULL, tenant_id FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(pool)
            .await?;

    Ok(classify_device_token_user(user_id, row))
}

/// Check that the principal is an enabled organization administrator with an
/// active grant in their own organization.
pub(crate) async fn has_active_organization_administrator(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users u WHERE u.id = $1 AND u.tenant_id = $2 AND u.disabled_at IS NULL AND EXISTS (SELECT 1 FROM organization_administrators oa WHERE oa.tenant_id = u.tenant_id AND oa.user_id = u.id AND oa.revoked_at IS NULL))",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await
}

/// Outcome of the installation-admin principal check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AdminUserOutcome {
    Authorized,
    NotFound,
    NotAdmin,
    Disabled,
}

fn classify_admin_user(row: Option<(bool, bool)>) -> AdminUserOutcome {
    match row {
        None => AdminUserOutcome::NotFound,
        Some((false, _)) => AdminUserOutcome::NotAdmin,
        Some((true, true)) => AdminUserOutcome::Disabled,
        Some((true, false)) => AdminUserOutcome::Authorized,
    }
}

/// Load an installation admin principal scoped to the authenticated tenant.
pub(crate) async fn resolve_admin_user(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<AdminUserOutcome, sqlx::Error> {
    let row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT is_admin, disabled_at IS NOT NULL FROM users WHERE id = $1 AND tenant_id = $2",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;

    Ok(classify_admin_user(row))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws_row(
        disabled: bool,
        credential_rejected: bool,
        tenant_id: Uuid,
        credential_version: i64,
    ) -> WsUserAuthRow {
        WsUserAuthRow {
            disabled,
            tenant_id,
            credential_rejected,
            credential_version,
        }
    }

    #[test]
    fn ws_user_auth_maps_active_principal() {
        let tenant_id = Uuid::new_v4();
        let outcome = classify_ws_user_auth(Some(ws_row(false, false, tenant_id, 7)));
        assert_eq!(
            outcome,
            WsUserAuthOutcome::Active {
                tenant_id,
                credential_version: 7,
            }
        );
    }

    #[test]
    fn ws_user_auth_maps_disabled_and_stale_credentials_to_disabled() {
        let tenant_id = Uuid::new_v4();
        assert_eq!(
            classify_ws_user_auth(Some(ws_row(true, false, tenant_id, 7))),
            WsUserAuthOutcome::Disabled
        );
        assert_eq!(
            classify_ws_user_auth(Some(ws_row(false, true, tenant_id, 7))),
            WsUserAuthOutcome::Disabled
        );
        assert_eq!(classify_ws_user_auth(None), WsUserAuthOutcome::NotFound);
    }

    #[test]
    fn jwt_principal_maps_active_and_rejected_states() {
        let tenant_id = Uuid::new_v4();
        let active = JwtUserRow {
            disabled: false,
            tenant_id,
            credentials_revoked: false,
            credential_version: 3,
        };
        assert_eq!(
            classify_jwt_principal(Some(active), 3),
            JwtPrincipalOutcome::Active { tenant_id }
        );

        let disabled = JwtUserRow {
            disabled: true,
            ..active
        };
        assert_eq!(
            classify_jwt_principal(Some(disabled), 3),
            JwtPrincipalOutcome::Disabled
        );

        let revoked = JwtUserRow {
            credentials_revoked: true,
            ..active
        };
        assert_eq!(
            classify_jwt_principal(Some(revoked), 3),
            JwtPrincipalOutcome::Disabled
        );

        assert_eq!(
            classify_jwt_principal(Some(active), 4),
            JwtPrincipalOutcome::Disabled
        );
        assert_eq!(
            classify_jwt_principal(None, 3),
            JwtPrincipalOutcome::NotFound
        );
    }

    #[test]
    fn device_token_user_maps_enabled_disabled_and_missing() {
        let user_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        assert_eq!(
            classify_device_token_user(user_id, Some((false, tenant_id))),
            DeviceTokenOutcome::Active { user_id, tenant_id }
        );
        assert_eq!(
            classify_device_token_user(user_id, Some((true, tenant_id))),
            DeviceTokenOutcome::AccountDisabled
        );
        assert_eq!(
            classify_device_token_user(user_id, None),
            DeviceTokenOutcome::UserNotFound
        );
    }

    #[test]
    fn admin_user_classification_checks_role_before_disabled_state() {
        assert_eq!(
            classify_admin_user(Some((true, false))),
            AdminUserOutcome::Authorized
        );
        assert_eq!(
            classify_admin_user(Some((false, false))),
            AdminUserOutcome::NotAdmin
        );
        assert_eq!(
            classify_admin_user(Some((false, true))),
            AdminUserOutcome::NotAdmin
        );
        assert_eq!(
            classify_admin_user(Some((true, true))),
            AdminUserOutcome::Disabled
        );
        assert_eq!(classify_admin_user(None), AdminUserOutcome::NotFound);
    }
}
