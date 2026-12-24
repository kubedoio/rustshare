use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use std::time::Duration;
use uuid::Uuid;

const TEST_DATABASE_URL: &str = "postgres://rustshare:changeme@localhost:5432/rustshare";

pub(crate) async fn device_test_db_pool() -> PgPool {
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| TEST_DATABASE_URL.to_string());

    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(60))
        .connect(&database_url)
        .await
        .expect("Failed to connect to test database")
}

pub(crate) async fn auth_test_db_pool() -> PgPool {
    // Read the test database URL only from the explicitly supplied
    // environment — never from a .env file (issue #366) — and refuse
    // non-disposable destinations before connecting.
    let database_url = crate::test_guard::disposable_database_url_from_env()
        .unwrap_or_else(|message| panic!("refusing to run database-backed login tests: {message}"));

    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(60))
        .connect(&database_url)
        .await
        .expect("Failed to connect to test database")
}

pub(crate) async fn insert_pair_request(
    pool: &PgPool,
    device_code: &str,
    user_code: &str,
    user_id: Option<Uuid>,
    expires_at: chrono::DateTime<chrono::Utc>,
    approved_at: Option<chrono::DateTime<chrono::Utc>>,
) {
    sqlx::query(
        r#"
            INSERT INTO device_pair_requests (id, device_code, user_code, user_id, expires_at, approved_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
    )
    .bind(Uuid::new_v4())
    .bind(device_code)
    .bind(user_code)
    .bind(user_id)
    .bind(expires_at)
    .bind(approved_at)
    .execute(pool)
    .await
    .expect("Failed to insert test pair request");
}

pub(crate) async fn insert_device_pairing_test_user(pool: &PgPool, user_id: Uuid) {
    let suffix = user_id.as_simple().to_string();
    sqlx::query(
        r#"
            INSERT INTO users (
                id,
                username,
                email,
                password_hash,
                display_name,
                is_admin,
                storage_quota,
                tenant_id
            )
            VALUES ($1, $2, $3, $4, $5, FALSE, $6, $7)
            "#,
    )
    .bind(user_id)
    .bind(format!("device_pairing_test_{}", suffix))
    .bind(format!("device_pairing_test_{}@example.com", suffix))
    .bind("test-password-hash")
    .bind("Device Pairing Test")
    .bind(10_737_418_240_i64)
    .bind(Uuid::nil())
    .execute(pool)
    .await
    .expect("Failed to insert test user");
}

pub(crate) async fn insert_test_user(
    pool: &PgPool,
    email: &str,
    password_hash: &str,
    tenant_id: Uuid,
) -> Uuid {
    let user_id = Uuid::new_v4();
    sqlx::query(
        r#"
            INSERT INTO users (
                id, username, email, password_hash, display_name,
                is_admin, storage_quota, tenant_id
            )
            VALUES ($1, $2, $3, $4, $5, FALSE, $6, $7)
            "#,
    )
    .bind(user_id)
    .bind(format!("timing_test_user_{}", user_id))
    .bind(email)
    .bind(password_hash)
    .bind("Timing Test User")
    .bind(10_737_418_240_i64)
    .bind(tenant_id)
    .execute(pool)
    .await
    .expect("Failed to insert test user");
    user_id
}

pub(crate) async fn cleanup_test_user(pool: &PgPool, user_id: Uuid) {
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .ok();
}

pub(crate) async fn device_token_count(pool: &PgPool, user_id: Uuid) -> i64 {
    sqlx::query(
        r#"
            SELECT COUNT(*)::bigint AS count
            FROM device_tokens
            WHERE user_id = $1
            "#,
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .expect("Failed to count device tokens")
    .get::<Option<i64>, _>("count")
    .unwrap_or(0)
}

pub(crate) async fn pair_request_count(pool: &PgPool, device_code: &str) -> i64 {
    sqlx::query(
        r#"
            SELECT COUNT(*)::bigint AS count
            FROM device_pair_requests
            WHERE device_code = $1
            "#,
    )
    .bind(device_code)
    .fetch_one(pool)
    .await
    .expect("Failed to count device pair requests")
    .get::<Option<i64>, _>("count")
    .unwrap_or(0)
}

pub(crate) async fn delete_pair_request(pool: &PgPool, device_code: &str) {
    sqlx::query("DELETE FROM device_pair_requests WHERE device_code = $1")
        .bind(device_code)
        .execute(pool)
        .await
        .ok();
}

pub(crate) async fn pair_request_user_id(pool: &PgPool, device_code: &str) -> Option<Uuid> {
    sqlx::query_scalar("SELECT user_id FROM device_pair_requests WHERE device_code = $1")
        .bind(device_code)
        .fetch_one(pool)
        .await
        .expect("pair request should remain")
}

pub(crate) async fn increment_credential_version(pool: &PgPool, user_id: Uuid) {
    sqlx::query("UPDATE users SET credential_version = credential_version + 1 WHERE id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .expect("revoke test JWT");
}

pub(crate) async fn insert_user_session(
    pool: &PgPool,
    session_id: Uuid,
    user_id: Uuid,
    session_hash: &str,
) {
    sqlx::query(
        "INSERT INTO user_sessions (id, user_id, session_token_hash, expires_at, tenant_id)
             VALUES ($1, $2, $3, NOW() + INTERVAL '1 hour', $4)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(session_hash)
    .bind(Uuid::nil())
    .execute(pool)
    .await
    .expect("insert current web session");
}

pub(crate) async fn delete_user_session(pool: &PgPool, session_id: Uuid) {
    sqlx::query("DELETE FROM user_sessions WHERE id = $1")
        .bind(session_id)
        .execute(pool)
        .await
        .ok();
}

pub(crate) async fn delete_pair_requests(pool: &PgPool, device_codes: Vec<String>) {
    sqlx::query("DELETE FROM device_pair_requests WHERE device_code = ANY($1)")
        .bind(device_codes)
        .execute(pool)
        .await
        .ok();
}

pub(crate) async fn delete_device_tokens(pool: &PgPool, user_id: Uuid) {
    sqlx::query("DELETE FROM device_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .ok();
}
