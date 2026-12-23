//! Public invitation creation, lookup, and acceptance persistence.

use crate::services::organization_administrators::insert_scoped_admin_action;
use crate::services::EmailService;
use chrono::{DateTime, Utc};
use rand::Rng;
use rustshare_auth::PasswordHasher;
use rustshare_crypto::SecretEncryptionKey;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) struct CreatedInvite {
    pub(crate) token: String,
    pub(crate) invite_link: String,
    pub(crate) expires_at: DateTime<Utc>,
}

pub(crate) struct InviteDetail {
    pub(crate) sender_name: String,
    pub(crate) recipient_email: String,
    pub(crate) subject: String,
    pub(crate) body: String,
    pub(crate) terms_enabled: bool,
    pub(crate) terms_text: Option<String>,
    pub(crate) expires_at: DateTime<Utc>,
}

pub(crate) struct AcceptInviteInput<'a> {
    pub(crate) token: &'a str,
    pub(crate) display_name: &'a str,
    pub(crate) email: &'a str,
    pub(crate) password: &'a str,
    pub(crate) terms_accepted: Option<bool>,
}

pub(crate) struct AcceptedInvite {
    pub(crate) id: Uuid,
    pub(crate) email: String,
    pub(crate) display_name: String,
    pub(crate) created_at: DateTime<Utc>,
}

#[derive(Debug)]
pub(crate) enum InviteError {
    Database(sqlx::Error),
    PasswordHash(String),
    WorkflowInactive,
    IdentifierUnavailable,
    InviteUnavailable,
    EmailMismatch,
    PasswordTooShort,
    PasswordTooLong,
    TermsNotAccepted,
    GroupUnavailable,
    AccountExists,
    EmailDelivery(String),
}

impl From<sqlx::Error> for InviteError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

pub(crate) async fn create(
    pool: &PgPool,
    secret_key: &SecretEncryptionKey,
    public_base_url: &str,
    sender_id: Uuid,
    recipient_email: &str,
) -> Result<CreatedInvite, InviteError> {
    let workflow = sqlx::query_as!(
        WorkflowRow,
        "SELECT id, subject, body, terms_enabled, terms_text
         FROM workflows
         WHERE key = 'invite_email' AND status = 'active'",
    )
    .fetch_optional(pool)
    .await?
    .ok_or(InviteError::WorkflowInactive)?;

    let sender = sqlx::query_as!(
        SenderRow,
        "SELECT display_name FROM users WHERE id = $1",
        sender_id
    )
    .fetch_one(pool)
    .await?;

    let mut token_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);

    let expires_at = Utc::now() + chrono::Duration::days(7);

    let tenant_id: Uuid =
        sqlx::query_scalar!("SELECT tenant_id FROM users WHERE id = $1", sender_id)
            .fetch_one(pool)
            .await?;

    let email = recipient_email.trim().to_ascii_lowercase();
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended(lower($1), 331))")
        .bind(&email)
        .execute(&mut *tx)
        .await?;
    let identity_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users WHERE lower(email)=lower($1) OR lower(username)=lower($1))",
    )
    .bind(&email)
    .fetch_one(&mut *tx)
    .await?;
    let invitation_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM invite_tokens WHERE lower(recipient_email)=lower($1) AND used_at IS NULL AND revoked_at IS NULL AND expires_at>now())",
    )
    .bind(&email)
    .fetch_one(&mut *tx)
    .await?;
    if identity_exists || invitation_exists {
        return Err(InviteError::IdentifierUnavailable);
    }
    sqlx::query!(
        "INSERT INTO invite_tokens (tenant_id, token, sender_id, recipient_email, workflow_id, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        tenant_id,
        &token,
        sender_id,
        &email,
        workflow.id,
        expires_at
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    // The invite link must be built from the server's configured public URL,
    // never from client-supplied input: the link is emailed to a third party
    // by the server, so trusting the client origin would let an attacker
    // point the recipient at a phishing page carrying a valid token.
    let origin = public_base_url.trim_end_matches('/').to_string();
    let invite_link = format!("{}/invite/{}", origin, token);

    let email_service = EmailService::new(pool.clone(), secret_key.clone());
    let result = email_service
        .send_invite_email(
            &sender.display_name,
            &email,
            &email,
            &invite_link,
            workflow
                .subject
                .as_deref()
                .unwrap_or("You've been invited to RustShare"),
            workflow.body.as_deref().unwrap_or(""),
        )
        .await;

    if let Err(error) = result {
        sqlx::query!("DELETE FROM invite_tokens WHERE token = $1", &token)
            .execute(pool)
            .await
            .ok();
        return Err(InviteError::EmailDelivery(error.to_string()));
    }

    Ok(CreatedInvite {
        token,
        invite_link,
        expires_at,
    })
}

pub(crate) async fn get(pool: &PgPool, token: &str) -> Result<InviteDetail, InviteError> {
    let row = sqlx::query_as!(
        InviteTokenRow,
        "SELECT it.sender_id, it.recipient_email, it.expires_at, it.used_at, it.revoked_at,
                w.subject, w.body, w.terms_enabled, w.terms_text
         FROM invite_tokens it
         JOIN workflows w ON it.workflow_id = w.id
         WHERE it.token = $1",
        token
    )
    .fetch_optional(pool)
    .await?
    .ok_or(InviteError::InviteUnavailable)?;

    if row.used_at.is_some() || row.revoked_at.is_some() || row.expires_at < Utc::now() {
        return Err(InviteError::InviteUnavailable);
    }

    let sender = sqlx::query_as!(
        SenderRow,
        "SELECT display_name FROM users WHERE id = $1",
        row.sender_id
    )
    .fetch_one(pool)
    .await?;

    Ok(InviteDetail {
        sender_name: sender.display_name,
        recipient_email: row.recipient_email,
        subject: row
            .subject
            .unwrap_or_else(|| "You've been invited to RustShare".to_string()),
        body: row.body.unwrap_or_default(),
        terms_enabled: row.terms_enabled,
        terms_text: row.terms_text,
        expires_at: row.expires_at,
    })
}

pub(crate) async fn accept(
    pool: &PgPool,
    input: AcceptInviteInput<'_>,
) -> Result<AcceptedInvite, InviteError> {
    let mut tx = pool.begin().await?;
    let invited_email: String =
        sqlx::query_scalar("SELECT recipient_email FROM invite_tokens WHERE token = $1")
            .bind(input.token)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(InviteError::InviteUnavailable)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended(lower($1), 331))")
        .bind(&invited_email)
        .execute(&mut *tx)
        .await?;
    let row = sqlx::query_as::<_, InviteAcceptRow>(
        "SELECT it.id as token_id, it.tenant_id, it.sender_id, it.recipient_email, it.expires_at, it.used_at, it.revoked_at,
                w.terms_enabled, w.terms_text
         FROM invite_tokens it
         JOIN workflows w ON it.workflow_id = w.id
         WHERE it.token = $1
         FOR UPDATE OF it",
    )
    .bind(input.token)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(InviteError::InviteUnavailable)?;

    if row.used_at.is_some() || row.revoked_at.is_some() || row.expires_at < Utc::now() {
        return Err(InviteError::InviteUnavailable);
    }

    let email = input.email.trim().to_ascii_lowercase();
    if email != row.recipient_email.trim().to_ascii_lowercase() {
        return Err(InviteError::EmailMismatch);
    }

    if input.password.len() < 8 {
        return Err(InviteError::PasswordTooShort);
    }

    if input.password.len() > 128 {
        return Err(InviteError::PasswordTooLong);
    }

    if row.terms_enabled && !input.terms_accepted.unwrap_or(false) {
        return Err(InviteError::TermsNotAccepted);
    }

    let group_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.group_id FROM invite_token_group_assignments a WHERE a.invite_token_id=$1 ORDER BY a.group_id",
    )
    .bind(row.token_id)
    .fetch_all(&mut *tx)
    .await?;
    let available_group_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.group_id FROM invite_token_group_assignments a JOIN user_groups g ON g.id=a.group_id AND g.tenant_id=$2 WHERE a.invite_token_id=$1 ORDER BY a.group_id FOR SHARE OF g",
    )
    .bind(row.token_id)
    .bind(row.tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    if group_ids != available_group_ids {
        sqlx::query("UPDATE invite_tokens SET revoked_at=now() WHERE id=$1")
            .bind(row.token_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM invite_token_group_assignments WHERE invite_token_id=$1")
            .bind(row.token_id)
            .execute(&mut *tx)
            .await?;
        insert_scoped_admin_action(
            &mut tx,
            row.tenant_id,
            row.sender_id,
            "organization_admin.invite_revoked_group_unavailable",
            Some("invite"),
            Some(row.token_id),
            json!({"group_ids": group_ids}),
            None,
        )
        .await?;
        tx.commit().await?;
        return Err(InviteError::GroupUnavailable);
    }

    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = lower($1)")
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;

    if existing.is_some() {
        return Err(InviteError::AccountExists);
    }

    let password_hash = PasswordHasher::hash(input.password)
        .map_err(|e| InviteError::PasswordHash(e.to_string()))?;

    let user_id = Uuid::new_v4();
    let now = Utc::now();

    sqlx::query("SELECT set_config('rustshare.accepting_invite_token_id', $1, true)")
        .bind(row.token_id.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('rustshare.accepting_invite_email', $1, true)")
        .bind(&email)
        .execute(&mut *tx)
        .await?;

    // Older versions allowed multiple active invitations for one address. The
    // email advisory lock above makes the chosen valid token the deterministic
    // winner. Revoke active siblings in this tenant before the identifier
    // trigger checks the new user; leave other tenants' invitations untouched.
    let siblings: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, tenant_id FROM invite_tokens
         WHERE tenant_id = $3 AND lower(recipient_email) = lower($1)
           AND id <> $2
           AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now()
         ORDER BY tenant_id, id
         FOR UPDATE",
    )
    .bind(&email)
    .bind(row.token_id)
    .bind(row.tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    for (sibling_id, _) in &siblings {
        sqlx::query("UPDATE invite_tokens SET revoked_at=now() WHERE id=$1")
            .bind(sibling_id)
            .execute(&mut *tx)
            .await?;
    }

    // Insert the user into the inviter's tenant (from the token row), not a
    // hardcoded nil tenant, so invitees land in the same tenant as the sender.
    let insert_result = sqlx::query(
        "INSERT INTO users (id, tenant_id, username, email, password_hash, display_name, is_admin, storage_quota, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, false, 10737418240, $7, $7)",
    )
    .bind(user_id)
    .bind(row.tenant_id)
    .bind(&email)
    .bind(&email)
    .bind(&password_hash)
    .bind(input.display_name)
    .bind(now)
    .execute(&mut *tx)
    .await;

    // The check-then-insert above is not atomic: two concurrent accepts of the
    // same token/email can both pass the existence check. The users.email
    // unique constraint is the real guard — map the resulting violation to 409
    // instead of letting it surface as a 500.
    if let Err(sqlx::Error::Database(db_err)) = &insert_result {
        if db_err.is_unique_violation() {
            return Err(InviteError::AccountExists);
        }
    }
    insert_result?;

    sqlx::query(
        "INSERT INTO group_members (group_id,user_id,added_by) SELECT a.group_id,$2,$3 FROM invite_token_group_assignments a WHERE a.invite_token_id=$1 ON CONFLICT (group_id,user_id) DO NOTHING",
    )
    .bind(row.token_id)
    .bind(user_id)
    .bind(row.sender_id)
    .execute(&mut *tx)
    .await?;
    for (sibling_id, sibling_tenant_id) in siblings {
        insert_scoped_admin_action(
            &mut tx,
            sibling_tenant_id,
            user_id,
            "invite.sibling_revoked_on_acceptance",
            Some("invite"),
            Some(sibling_id),
            json!({"reason": "accepted_sibling"}),
            None,
        )
        .await?;
    }
    insert_scoped_admin_action(
        &mut tx,
        row.tenant_id,
        user_id,
        "organization_admin.invite_accepted",
        Some("user"),
        Some(user_id),
        json!({"accepted_by_user_id": user_id, "group_ids": group_ids}),
        None,
    )
    .await?;
    sqlx::query("DELETE FROM invite_token_group_assignments WHERE invite_token_id=$1")
        .bind(row.token_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE invite_tokens SET used_at = NOW() WHERE id = $1")
        .bind(row.token_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    // Seed default Application preferences after the identity transaction commits.
    let pref_repo =
        rustshare_infrastructure::repositories::ApplicationUserPreferenceRepository::new(
            pool.clone(),
        );
    pref_repo.seed_defaults(user_id).await.ok();

    Ok(AcceptedInvite {
        id: user_id,
        email,
        display_name: input.display_name.to_string(),
        created_at: now,
    })
}

#[derive(sqlx::FromRow)]
#[allow(dead_code)]
struct WorkflowRow {
    id: Uuid,
    subject: Option<String>,
    body: Option<String>,
    terms_enabled: bool,
    terms_text: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SenderRow {
    display_name: String,
}

#[derive(sqlx::FromRow)]
struct InviteTokenRow {
    sender_id: Uuid,
    recipient_email: String,
    expires_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
    subject: Option<String>,
    body: Option<String>,
    terms_enabled: bool,
    terms_text: Option<String>,
}

#[derive(sqlx::FromRow)]
#[allow(dead_code)]
struct InviteAcceptRow {
    token_id: Uuid,
    tenant_id: Uuid,
    sender_id: Uuid,
    recipient_email: String,
    expires_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
    terms_enabled: bool,
    terms_text: Option<String>,
}
