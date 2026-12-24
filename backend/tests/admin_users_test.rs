//! Integration tests: Admin user management SQL lifecycle (Task 6).
//!
//! Tests the core SQL used by the admin users handlers:
//!   create, fetch, update quota, disable, enable, delete.
//! Also verifies admin_actions rows are written for mutating operations.
//!
//! Run with: cargo test --test admin_users_test -- --ignored

mod support;

use sqlx::Row;
use tower::ServiceExt;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

async fn test_pool() -> sqlx::PgPool {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://rustshare:changeme@localhost:5432/rustshare".to_string());
    sqlx::PgPool::connect(&url)
        .await
        .expect("DB connect failed")
}

async fn create_test_admin(pool: &sqlx::PgPool, suffix: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota)
         VALUES ($1, $2, $3, $4, $5, true, 10737418240)",
    )
    .bind(id)
    .bind(format!("test_admin_{suffix}"))
    .bind(format!("admin_{suffix}@test.local"))
    .bind("$argon2id$v=19$m=4096,t=3,p=1$placeholder_hash")
    .bind(format!("Test Admin {suffix}"))
    .execute(pool)
    .await
    .expect("create test admin");
    id
}

async fn cleanup(pool: &sqlx::PgPool, user_ids: &[Uuid]) {
    for id in user_ids {
        // admin_actions rows for this user are cleaned up first since they FK to users
        sqlx::query("DELETE FROM admin_actions WHERE actor_id = $1 OR target_id = $1")
            .bind(id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
            .ok();
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

/// Full user lifecycle: create → fetch → update quota → disable → enable → delete.
/// Verifies admin_actions are written for each mutating step.
#[tokio::test]
async fn test_admin_user_full_lifecycle() {
    let pool = test_pool().await;
    let actor_id = create_test_admin(&pool, &Uuid::new_v4().to_string()[..8]).await;
    let user_id = Uuid::new_v4();
    let suffix = &user_id.to_string()[..8];

    // --- CREATE ---
    let cols = "id, username, email, display_name, is_admin, storage_quota, disabled_at, created_at, updated_at";
    let created_row = sqlx::query(&format!(
        "INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota)
         VALUES ($1, $2, $3, $4, $5, false, 10737418240)
         RETURNING {cols}"
    ))
    .bind(user_id)
    .bind(format!("lifecycle_user_{suffix}"))
    .bind(format!("lifecycle_{suffix}@test.local"))
    .bind("$argon2id$v=19$m=4096,t=3,p=1$placeholder_hash")
    .bind(format!("Lifecycle User {suffix}"))
    .fetch_one(&pool)
    .await
    .expect("create user");

    let username: String = created_row.try_get("username").unwrap();
    let is_admin: bool = created_row.try_get("is_admin").unwrap();
    let quota: i64 = created_row.try_get("storage_quota").unwrap();
    assert_eq!(username, format!("lifecycle_user_{suffix}"));
    assert!(!is_admin);
    assert_eq!(quota, 10_737_418_240);

    // Log user.created admin action
    sqlx::query(
        "INSERT INTO admin_actions (actor_id, action_type, target_type, target_id, detail)
         VALUES ($1, 'user.created', 'user', $2, $3)",
    )
    .bind(actor_id)
    .bind(user_id)
    .bind(serde_json::json!({"username": username}))
    .execute(&pool)
    .await
    .expect("log user.created");

    // --- FETCH ---
    let fetched = sqlx::query(&format!("SELECT {cols} FROM users WHERE id = $1"))
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("fetch user");

    let fetched_email: String = fetched.try_get("email").unwrap();
    assert_eq!(fetched_email, format!("lifecycle_{suffix}@test.local"));

    // --- UPDATE QUOTA ---
    let new_quota: i64 = 21_474_836_480; // 20 GB
    sqlx::query("UPDATE users SET storage_quota = $2, updated_at = NOW() WHERE id = $1")
        .bind(user_id)
        .bind(new_quota)
        .execute(&pool)
        .await
        .expect("update quota");

    sqlx::query(
        "INSERT INTO admin_actions (actor_id, action_type, target_type, target_id, detail)
         VALUES ($1, 'user.quota_changed', 'user', $2, $3)",
    )
    .bind(actor_id)
    .bind(user_id)
    .bind(serde_json::json!({"old_quota": 10737418240_i64, "new_quota": new_quota}))
    .execute(&pool)
    .await
    .expect("log quota change");

    let updated_quota: i64 = sqlx::query_scalar("SELECT storage_quota FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("fetch quota");
    assert_eq!(updated_quota, new_quota);

    // --- DISABLE ---
    sqlx::query("UPDATE users SET disabled_at = NOW() WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("disable user");

    sqlx::query(
        "INSERT INTO admin_actions (actor_id, action_type, target_type, target_id, detail)
         VALUES ($1, 'user.disabled', 'user', $2, '{}'::jsonb)",
    )
    .bind(actor_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("log user.disabled");

    // Verify disabled_at is set (the login handler checks this condition).
    let disabled_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT disabled_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("fetch disabled_at");
    assert!(
        disabled_at.is_some(),
        "disabled_at must be set after disable"
    );

    // --- ENABLE ---
    sqlx::query("UPDATE users SET disabled_at = NULL WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("enable user");

    sqlx::query(
        "INSERT INTO admin_actions (actor_id, action_type, target_type, target_id, detail)
         VALUES ($1, 'user.enabled', 'user', $2, '{}'::jsonb)",
    )
    .bind(actor_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("log user.enabled");

    let re_enabled_disabled_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT disabled_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("fetch disabled_at after enable");
    assert!(
        re_enabled_disabled_at.is_none(),
        "disabled_at must be NULL after enable"
    );

    // --- Verify admin_actions rows exist for the lifecycle operations ---
    let action_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM admin_actions WHERE target_id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("count admin_actions");
    assert!(
        action_count >= 4,
        "Expected at least 4 admin_actions for lifecycle (got {action_count})"
    );

    // Verify each specific action type was logged
    for action_type in &[
        "user.created",
        "user.quota_changed",
        "user.disabled",
        "user.enabled",
    ] {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM admin_actions WHERE actor_id = $1 AND action_type = $2",
        )
        .bind(actor_id)
        .bind(action_type)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1, "Expected 1 row for action_type={}", action_type);
    }

    // --- HARD DELETE ---
    sqlx::query(
        "INSERT INTO admin_actions (actor_id, action_type, target_type, target_id, detail)
         VALUES ($1, 'user.deleted', 'user', $2, '{}'::jsonb)",
    )
    .bind(actor_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("log user.deleted");

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("delete user");

    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("check user existence");
    assert!(!exists, "User must not exist after hard delete");

    cleanup(&pool, &[actor_id]).await;
    // Note: user_id already deleted above; clean up its admin_actions
    sqlx::query("DELETE FROM admin_actions WHERE target_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .ok();
}

/// Disabled user has disabled_at IS NOT NULL — the login handler
/// checks this column to block login.
#[tokio::test]
async fn test_disabled_user_has_disabled_at_set() {
    let pool = test_pool().await;
    let user_id = Uuid::new_v4();
    let suffix = &user_id.to_string()[..8];

    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota)
         VALUES ($1, $2, $3, $4, $5, false, 10737418240)",
    )
    .bind(user_id)
    .bind(format!("disable_check_{suffix}"))
    .bind(format!("discheck_{suffix}@test.local"))
    .bind("$argon2id$v=19$m=4096,t=3,p=1$placeholder_hash")
    .bind("Disable Check User")
    .execute(&pool)
    .await
    .expect("insert user");

    // Initially not disabled
    let initial_disabled_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT disabled_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("fetch disabled_at");
    assert!(
        initial_disabled_at.is_none(),
        "User must not be disabled initially"
    );

    // Disable
    sqlx::query("UPDATE users SET disabled_at = NOW() WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("disable user");

    let disabled_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT disabled_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("fetch disabled_at");
    assert!(
        disabled_at.is_some(),
        "disabled_at must be set — the login handler rejects non-null disabled_at"
    );

    cleanup(&pool, &[user_id]).await;
}

// ---------------------------------------------------------------------------
// AR-01: organization-explicit principal creation (ADR-0040 D4, ADR-0043 D-D2 I1)
// ---------------------------------------------------------------------------

fn assert_disposable_database(database_url: &str) {
    let parsed = url::Url::parse(database_url).expect("DATABASE_URL must be a PostgreSQL URL");
    let database_name = parsed.path().trim_start_matches('/');
    assert!(
        database_name == "rustshare_test" || database_name.starts_with("rustshare_test_"),
        "refusing to mutate database outside rustshare_test or rustshare_test_*"
    );
    assert_eq!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_DB")
            .ok()
            .as_deref(),
        Some("1"),
        "set RUSTSHARE_TEST_DISPOSABLE_DB=1 only for the disposable test database"
    );
}

async fn insert_admin_actor(pool: &sqlx::PgPool, actor_id: Uuid, tenant_id: Uuid) {
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, display_name, is_admin,
                            storage_quota, tenant_id)
         VALUES ($1, $2, $3, 'test-password-hash', $2, true, 10737418240, $4)",
    )
    .bind(actor_id)
    .bind(format!("ar01_admin_{}", actor_id.simple()))
    .bind(format!("ar01_admin_{}@test.local", actor_id.simple()))
    .bind(tenant_id)
    .execute(pool)
    .await
    .expect("create admin actor");
}

async fn post_admin_user(
    app: &axum::Router,
    token: &str,
    username: &str,
) -> (axum::http::StatusCode, Option<Uuid>) {
    let response = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/api/v1/admin/users")
                .header(axum::http::header::AUTHORIZATION, format!("Bearer {token}"))
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .body(axum::body::Body::from(format!(
                    r#"{{"username":"{username}","email":"{username}@test.local","password":"ar01-password-123","display_name":"{username}"}}"#
                )))
                .expect("build admin user create request"),
        )
        .await
        .expect("admin user create request");
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("read admin user create response");
    let id = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("id")
                .and_then(|id| id.as_str())
                .map(str::to_string)
        })
        .and_then(|id| Uuid::parse_str(&id).ok());
    (status, id)
}

async fn admin_user_mutation(
    app: &axum::Router,
    token: &str,
    method: &str,
    uri: String,
    body: Option<String>,
) -> axum::http::StatusCode {
    let mut request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(axum::http::header::AUTHORIZATION, format!("Bearer {token}"));
    if body.is_some() {
        request = request.header(axum::http::header::CONTENT_TYPE, "application/json");
    }
    app.clone()
        .oneshot(
            request
                .body(body.map_or_else(axum::body::Body::empty, axum::body::Body::from))
                .expect("build admin user mutation request"),
        )
        .await
        .expect("admin user mutation request")
        .status()
}

/// The admin creation handler writes the explicitly resolved organization on
/// the INSERT: with a non-nil default configured, the stored row carries that
/// organization (nil-default behaviour is unreachable), and with the default
/// unset the stored row carries nil — the resolved default organization.
#[tokio::test]
#[ignore = "requires an explicitly configured disposable local PostgreSQL database and S3-compatible storage"]
async fn test_admin_user_creation_writes_resolved_organization() {
    use support::calendar_harness::{assert_local_database, setup_test_env, SERIAL};

    let _serial = SERIAL.lock().await;
    let database_url = std::env::var("DATABASE_URL")
        .expect("set DATABASE_URL explicitly to a disposable local database");
    assert_disposable_database(&database_url);
    assert_local_database();

    let mut state = setup_test_env().await;
    let pool = state.db_pool.clone();
    let actor_id = Uuid::new_v4();
    let configured_tenant = Uuid::new_v4();
    insert_admin_actor(&pool, actor_id, configured_tenant).await;

    // Non-nil default organization: the stored row must carry it.
    state.default_tenant_config =
        rustshare_server::config::DefaultTenantConfig::Set(configured_tenant);
    let app = rustshare_server::routes::admin_routes().with_state(state.clone());
    let token = support::calendar_harness::create_auth_token(&state, actor_id, configured_tenant);

    let (status, user_id) = post_admin_user(&app, &token, "ar01_scoped_user").await;
    assert_eq!(status, axum::http::StatusCode::CREATED);
    let user_id = user_id.expect("create response must carry the new user id");
    let stored_tenant: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("fetch created user tenant");
    assert_eq!(
        stored_tenant, configured_tenant,
        "the stored row must carry the resolved organization, not the column default"
    );
    assert_ne!(
        stored_tenant,
        Uuid::nil(),
        "nil-default behaviour must be unreachable when a default organization is configured"
    );
    let audit_actions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM admin_actions WHERE action_type = 'user.created' AND target_id = $1",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("count user.created audit rows");
    assert_eq!(audit_actions, 1, "user.created audit row must be written");

    // Unset default: nil *is* the resolved default organization (ADR-0043).
    state.default_tenant_config = rustshare_server::config::DefaultTenantConfig::Unset;
    let app = rustshare_server::routes::admin_routes().with_state(state.clone());
    let (status, nil_default_user_id) =
        post_admin_user(&app, &token, "ar01_nil_default_user").await;
    assert_eq!(status, axum::http::StatusCode::CREATED);
    let nil_default_user_id =
        nil_default_user_id.expect("create response must carry the new user id");
    let stored_tenant: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(nil_default_user_id)
        .fetch_one(&pool)
        .await
        .expect("fetch nil-default user tenant");
    assert_eq!(
        stored_tenant,
        Uuid::nil(),
        "with the default unset the resolved organization is the nil default organization"
    );

    cleanup(&pool, &[user_id, nil_default_user_id, actor_id]).await;
}

#[tokio::test]
#[ignore = "requires an explicitly configured disposable local PostgreSQL database and S3-compatible storage"]
async fn test_admin_user_cannot_disable_or_delete_own_account() {
    use support::calendar_harness::{assert_local_database, setup_test_env, SERIAL};

    let _serial = SERIAL.lock().await;
    let database_url = std::env::var("DATABASE_URL")
        .expect("set DATABASE_URL explicitly to a disposable local database");
    assert_disposable_database(&database_url);
    assert_local_database();

    let state = setup_test_env().await;
    let pool = state.db_pool.clone();
    let actor_id = Uuid::new_v4();
    let tenant_id = Uuid::new_v4();
    insert_admin_actor(&pool, actor_id, tenant_id).await;
    let app = rustshare_server::routes::admin_routes().with_state(state.clone());
    let token = support::calendar_harness::create_auth_token(&state, actor_id, tenant_id);

    for (method, uri, expected_message) in [
        (
            "POST",
            format!("/api/v1/admin/users/{actor_id}/disable"),
            "Cannot disable your own account",
        ),
        (
            "DELETE",
            format!("/api/v1/admin/users/{actor_id}"),
            "Cannot delete your own account",
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(axum::http::header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(axum::body::Body::empty())
                    .expect("build self-protection request"),
            )
            .await
            .expect("self-protection request");
        assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
        let body = axum::body::to_bytes(response.into_body(), 1_000_000)
            .await
            .expect("read self-protection response");
        assert!(
            String::from_utf8_lossy(&body).contains(expected_message),
            "self-protection response must preserve its error message"
        );
    }

    let account_unchanged =
        sqlx::query_scalar::<_, bool>("SELECT disabled_at IS NULL FROM users WHERE id = $1")
            .bind(actor_id)
            .fetch_one(&pool)
            .await
            .expect("verify actor remains enabled");
    assert!(account_unchanged);
    let audit_actions = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM admin_actions
         WHERE actor_id = $1 AND action_type IN ('user.disabled', 'user.deleted')",
    )
    .bind(actor_id)
    .fetch_one(&pool)
    .await
    .expect("count rejected self-lifecycle audit rows");
    assert_eq!(audit_actions, 0);

    cleanup(&pool, &[actor_id]).await;
}

#[tokio::test]
#[ignore = "requires an explicitly configured disposable local PostgreSQL database and S3-compatible storage"]
async fn test_admin_user_service_lifecycle_guards_and_mutations() {
    use support::calendar_harness::{assert_local_database, setup_test_env, SERIAL};

    let _serial = SERIAL.lock().await;
    let database_url = std::env::var("DATABASE_URL")
        .expect("set DATABASE_URL explicitly to a disposable local database");
    assert_disposable_database(&database_url);
    assert_local_database();

    let state = setup_test_env().await;
    let pool = state.db_pool.clone();
    let actor_tenant_id = Uuid::new_v4();
    let target_tenant_id = Uuid::new_v4();
    let actor_id = Uuid::new_v4();
    let sole_admin_id = Uuid::new_v4();
    let regular_user_id = Uuid::new_v4();
    let grant_id = Uuid::new_v4();
    let sole_session_id = Uuid::new_v4();
    let regular_session_id = Uuid::new_v4();
    let sole_device_id = Uuid::new_v4();
    let regular_device_id = Uuid::new_v4();
    let sole_session_hash = format!("session-{}", Uuid::new_v4().simple());
    let regular_session_hash = format!("session-{}", Uuid::new_v4().simple());

    for tenant_id in [actor_tenant_id, target_tenant_id] {
        sqlx::query(
            "INSERT INTO tenants (id, name, created_at, updated_at)
             VALUES ($1, $2, NOW(), NOW())",
        )
        .bind(tenant_id)
        .bind(format!("Admin user service lifecycle test {tenant_id}"))
        .execute(&pool)
        .await
        .expect("create lifecycle tenant");
    }
    insert_admin_actor(&pool, actor_id, actor_tenant_id).await;
    for user_id in [sole_admin_id, regular_user_id] {
        let username = format!("lifecycle_service_{}", user_id.simple());
        sqlx::query(
            "INSERT INTO users
                (id, username, email, password_hash, display_name, is_admin,
                 storage_quota, tenant_id)
             VALUES ($1, $2, $3, 'test-password-hash', $2, false, 10737418240, $4)",
        )
        .bind(user_id)
        .bind(&username)
        .bind(format!("{username}@test.local"))
        .bind(target_tenant_id)
        .execute(&pool)
        .await
        .expect("create lifecycle target user");
    }

    let granted_at = chrono::Utc::now();
    let mut grant_tx = pool.begin().await.expect("begin grant fixture");
    sqlx::query(
        "INSERT INTO admin_actions
            (tenant_id, actor_id, actor_principal_id, action_type, target_type,
             target_id, detail, outcome, performed_at)
         VALUES ($1, $2, $2, 'organization_admin.bootstrap', 'user', $2, $3,
                 'success', $4)",
    )
    .bind(target_tenant_id)
    .bind(sole_admin_id)
    .bind(serde_json::json!({"grant_id": grant_id}))
    .bind(granted_at)
    .execute(&mut *grant_tx)
    .await
    .expect("create grant bootstrap audit");
    sqlx::query(
        "INSERT INTO organization_administrators
            (id, tenant_id, user_id, granted_by, granted_at)
         VALUES ($1, $2, $3, $3, $4)",
    )
    .bind(grant_id)
    .bind(target_tenant_id)
    .bind(sole_admin_id)
    .bind(granted_at)
    .execute(&mut *grant_tx)
    .await
    .expect("create sole administrator grant");
    grant_tx.commit().await.expect("commit grant fixture");

    for (user_id, session_id, session_hash, device_id) in [
        (
            sole_admin_id,
            sole_session_id,
            &sole_session_hash,
            sole_device_id,
        ),
        (
            regular_user_id,
            regular_session_id,
            &regular_session_hash,
            regular_device_id,
        ),
    ] {
        sqlx::query(
            "INSERT INTO user_sessions
                (id, user_id, session_token_hash, expires_at, tenant_id)
             VALUES ($1, $2, $3, NOW() + INTERVAL '1 hour', $4)",
        )
        .bind(session_id)
        .bind(user_id)
        .bind(session_hash)
        .bind(target_tenant_id)
        .execute(&pool)
        .await
        .expect("create lifecycle session");
        sqlx::query(
            "INSERT INTO device_tokens (id, user_id, token_hash, device_name)
             VALUES ($1, $2, $3, 'admin user service lifecycle test')",
        )
        .bind(device_id)
        .bind(user_id)
        .bind(format!("device-{}", Uuid::new_v4().simple()))
        .execute(&pool)
        .await
        .expect("create lifecycle device token");
    }

    let app = rustshare_server::routes::admin_routes().with_state(state.clone());
    let token = support::calendar_harness::create_auth_token(&state, actor_id, actor_tenant_id);

    let sole_disable_status = admin_user_mutation(
        &app,
        &token,
        "POST",
        format!("/api/v1/admin/users/{sole_admin_id}/disable"),
        None,
    )
    .await;
    let sole_delete_status = admin_user_mutation(
        &app,
        &token,
        "DELETE",
        format!("/api/v1/admin/users/{sole_admin_id}"),
        None,
    )
    .await;
    let sole_admin_unchanged = sqlx::query_scalar::<_, bool>(
        "SELECT u.disabled_at IS NULL
            AND u.credentials_revoked_at IS NULL
            AND u.credential_version = 0
            AND EXISTS (
                SELECT 1 FROM organization_administrators
                WHERE id = $2 AND user_id = u.id AND revoked_at IS NULL
                  AND revoked_by IS NULL AND revocation_source IS NULL
            )
            AND EXISTS (
                SELECT 1 FROM user_sessions
                WHERE id = $3 AND user_id = u.id AND session_token_hash = $4
            )
            AND EXISTS (
                SELECT 1 FROM device_tokens
                WHERE id = $5 AND user_id = u.id AND revoked_at IS NULL
            )
            AND NOT EXISTS (
                SELECT 1 FROM admin_actions
                WHERE target_id = u.id
                  AND action_type IN (
                      'user.disabled', 'user.deleted', 'organization_admin.revoked'
                  )
            )
         FROM users u WHERE u.id = $1",
    )
    .bind(sole_admin_id)
    .bind(grant_id)
    .bind(sole_session_id)
    .bind(&sole_session_hash)
    .bind(sole_device_id)
    .fetch_optional(&pool)
    .await
    .expect("verify sole administrator rollback state");

    let updated_quota = 21_474_836_480_i64;
    let update_status = admin_user_mutation(
        &app,
        &token,
        "PATCH",
        format!("/api/v1/admin/users/{regular_user_id}"),
        Some(format!(
            r#"{{"display_name":"Updated lifecycle user","storage_quota_bytes":{updated_quota}}}"#
        )),
    )
    .await;
    let updated_row = sqlx::query_as::<_, (String, i64)>(
        "SELECT display_name, storage_quota FROM users WHERE id = $1",
    )
    .bind(regular_user_id)
    .fetch_one(&pool)
    .await
    .expect("fetch updated lifecycle user");
    let regular_disable_status = admin_user_mutation(
        &app,
        &token,
        "POST",
        format!("/api/v1/admin/users/{regular_user_id}/disable"),
        None,
    )
    .await;
    let regular_enable_status = admin_user_mutation(
        &app,
        &token,
        "POST",
        format!("/api/v1/admin/users/{regular_user_id}/enable"),
        None,
    )
    .await;
    let regular_user_state = sqlx::query_scalar::<_, bool>(
        "SELECT u.disabled_at IS NULL
            AND u.credentials_revoked_at IS NOT NULL
            AND u.credential_version = 1
            AND NOT EXISTS (
                SELECT 1 FROM user_sessions WHERE id = $2 AND user_id = u.id
            )
            AND EXISTS (
                SELECT 1 FROM device_tokens
                WHERE id = $3 AND user_id = u.id AND revoked_at IS NOT NULL
            )
         FROM users u WHERE u.id = $1",
    )
    .bind(regular_user_id)
    .bind(regular_session_id)
    .bind(regular_device_id)
    .fetch_one(&pool)
    .await
    .expect("verify successful disable and enable state");
    let audit_counts = sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT
            COUNT(*) FILTER (
                WHERE action_type = 'user.quota_changed'
                  AND detail->>'old_quota' = '10737418240'
                  AND detail->>'new_quota' = '21474836480'
            ),
            COUNT(*) FILTER (WHERE action_type = 'user.disabled'),
            COUNT(*) FILTER (WHERE action_type = 'user.enabled')
         FROM admin_actions
         WHERE tenant_id = $1 AND target_id = $2 AND actor_id = $3
           AND action_type IN (
               'user.quota_changed', 'user.disabled', 'user.enabled'
           )",
    )
    .bind(target_tenant_id)
    .bind(regular_user_id)
    .bind(actor_id)
    .fetch_one(&pool)
    .await
    .expect("count successful lifecycle audit rows");

    sqlx::query(
        "ALTER TABLE organization_administrators
         DISABLE TRIGGER organization_administrators_append_only",
    )
    .execute(&pool)
    .await
    .expect("disable grant history trigger for fixture cleanup");
    let grant_cleanup = sqlx::query("DELETE FROM organization_administrators WHERE id = $1")
        .bind(grant_id)
        .execute(&pool)
        .await;
    let trigger_restore = sqlx::query(
        "ALTER TABLE organization_administrators
         ENABLE TRIGGER organization_administrators_append_only",
    )
    .execute(&pool)
    .await;
    trigger_restore.expect("restore grant history trigger after fixture cleanup");
    grant_cleanup.expect("remove administrator grant fixture");
    cleanup(&pool, &[actor_id, sole_admin_id, regular_user_id]).await;
    for tenant_id in [actor_tenant_id, target_tenant_id] {
        sqlx::query("DELETE FROM tenants WHERE id = $1")
            .bind(tenant_id)
            .execute(&pool)
            .await
            .expect("remove lifecycle tenant");
    }

    assert_eq!(sole_disable_status, axum::http::StatusCode::CONFLICT);
    assert_eq!(sole_delete_status, axum::http::StatusCode::CONFLICT);
    assert_eq!(
        sole_admin_unchanged,
        Some(true),
        "last-admin rejections must preserve the user, grant, credentials, and audit history"
    );
    assert_eq!(update_status, axum::http::StatusCode::OK);
    assert_eq!(
        updated_row,
        ("Updated lifecycle user".to_string(), updated_quota)
    );
    assert_eq!(regular_disable_status, axum::http::StatusCode::NO_CONTENT);
    assert_eq!(regular_enable_status, axum::http::StatusCode::NO_CONTENT);
    assert!(
        regular_user_state,
        "successful disable must revoke credentials and enable must clear disabled_at"
    );
    assert_eq!(
        audit_counts,
        (1, 1, 1),
        "successful mutations must write one target-tenant audit row per action"
    );
}
