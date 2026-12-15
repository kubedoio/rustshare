mod common;

use axum::{
    body::{to_bytes, Body},
    extract::ConnectInfo,
    http::{header, Request, StatusCode},
};
use rustshare_server::middleware::TrustedProxies;
use serde_json::Value;
use sqlx::PgPool;
use std::net::SocketAddr;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

/// Forwarded client whose failures drive the lockout in
/// `login_lockout_engages_via_trusted_proxy_forwarded_client_ip`.
const LOCKOUT_FORWARDED_IP: &str = "203.0.113.50";
/// Second forwarded client, used to prove lockouts do not bleed across IPs.
const OTHER_FORWARDED_IP: &str = "203.0.113.51";
/// Spoofing direct client: outside the trusted-proxy CIDRs, so its forwarded
/// headers must be ignored.
const UNTRUSTED_PEER_IP: &str = "203.0.113.99";
/// Docker-bridge stand-in for the trusted reverse proxy (172.16.0.0/12).
const TRUSTED_PROXY_PEER_IP: &str = "172.18.0.2";

#[tokio::test]
#[ignore = "requires disposable PostgreSQL and RustFS"]
async fn admin_user_reads_require_installation_admin_and_preserve_system_scope() {
    assert_disposable_test_destinations();
    let (state, _) = common::setup_test_server().await;
    let pool = state.db_pool.clone();
    let fixture = Uuid::new_v4();
    let admin_tenant = Uuid::new_v4();
    let other_tenant = Uuid::new_v4();
    insert_tenant(&pool, admin_tenant, &format!("admin-read-{fixture}")).await;
    insert_tenant(&pool, other_tenant, &format!("target-read-{fixture}")).await;

    let organization_admin = Uuid::new_v4();
    let installation_admin = Uuid::new_v4();
    let cross_tenant_target = Uuid::new_v4();
    insert_user(&pool, organization_admin, admin_tenant, false).await;
    insert_user(&pool, installation_admin, admin_tenant, true).await;
    insert_user(&pool, cross_tenant_target, other_tenant, false).await;
    let mut grant_tx = pool.begin().await.unwrap();
    let grant_id: Uuid = sqlx::query_scalar(
        "INSERT INTO organization_administrators (tenant_id, user_id, granted_by) VALUES ($1, $2, $2) RETURNING id",
    )
    .bind(admin_tenant)
    .bind(organization_admin)
    .fetch_one(&mut *grant_tx)
    .await
    .unwrap();
    rustshare_server::services::organization_administrators::insert_scoped_admin_action(
        &mut grant_tx,
        admin_tenant,
        organization_admin,
        "organization_admin.bootstrap",
        Some("organization_administrator"),
        Some(organization_admin),
        serde_json::json!({ "grant_id": grant_id }),
        None,
    )
    .await
    .unwrap();
    grant_tx.commit().await.unwrap();

    let organization_admin_token = state
        .jwt_manager
        .generate(
            organization_admin,
            format!("{organization_admin}@example.test"),
            admin_tenant,
        )
        .unwrap();
    assert_eq!(
        admin_user_read(&state, &organization_admin_token, "/api/v1/admin/users")
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        admin_user_read(
            &state,
            &organization_admin_token,
            &format!("/api/v1/admin/users/{cross_tenant_target}")
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    let admin_token = state
        .jwt_manager
        .generate(
            installation_admin,
            format!("{installation_admin}@example.test"),
            admin_tenant,
        )
        .unwrap();
    let (list_status, list_body) = admin_user_read(
        &state,
        &admin_token,
        &format!("/api/v1/admin/users?search=user-{cross_tenant_target}&status=active"),
    )
    .await;
    assert_eq!(list_status, StatusCode::OK);
    assert_eq!(list_body["total"], 1);
    assert_eq!(list_body["users"][0]["id"], cross_tenant_target.to_string());

    let (detail_status, detail_body) = admin_user_read(
        &state,
        &admin_token,
        &format!("/api/v1/admin/users/{cross_tenant_target}"),
    )
    .await;
    assert_eq!(detail_status, StatusCode::OK);
    assert_eq!(detail_body["id"], cross_tenant_target.to_string());

    // Keep these unique fixture rows until the explicitly guarded disposable
    // test database is discarded. The administrator grant and its audit event
    // are append-only records and must not be deleted by test cleanup.
}

/// DB-backed assertion closing issue #643: the failed-login lockout keys on
/// the client IP resolved through `TrustedProxies`, not on the TCP peer.
/// Against the real login route and a migrated disposable PostgreSQL:
///
/// (a) five wrong-password logins forwarded by a trusted proxy for
///     `203.0.113.50` write `login_attempts` rows under that forwarded address
///     and the sixth attempt is refused by the lockout before credentials are
///     checked;
/// (b) a request forwarded for a different client (`203.0.113.51`) is not
///     covered by `203.0.113.50`'s block;
/// (c) the same `X-Forwarded-For` value sent by an UNtrusted peer attributes
///     attempts to the peer itself — never to the forwarded address, and the
///     peer does not inherit the forwarded client's block.
///
/// Same disposable stack as the suite above (loopback `rustshare_test`
/// PostgreSQL with migrations applied, plus a disposable RustFS):
///
///   cargo test -p rustshare-server --test admin_user_read_auth -- \
///     --ignored --exact login_lockout_engages_via_trusted_proxy_forwarded_client_ip
#[tokio::test]
#[ignore = "requires disposable PostgreSQL and RustFS; run with -- --ignored"]
async fn login_lockout_engages_via_trusted_proxy_forwarded_client_ip() {
    assert_disposable_test_destinations();
    let (mut state, _) = common::setup_test_server().await;

    // Stand in for RUSTSHARE_TRUSTED_PROXY_CIDRS: the immediate peer is the
    // Docker-bridge proxy the forwarded headers claim to come from.
    state.trusted_proxies =
        Arc::new(TrustedProxies::parse("172.16.0.0/12").expect("trusted proxy CIDR must parse"));
    let app = rustshare_server::routes::auth_routes().with_state(state.clone());
    let pool = state.db_pool.clone();

    // Per-run fixture user and login-attempt keys no other run can collide
    // with. The fixed documentation IPs are cleared first so an interrupted
    // earlier run cannot leave a half-engaged block behind.
    let user_id = Uuid::new_v4();
    let email = format!("lockout_{user_id}@example.com");
    let fixture_password = format!("fixture-password-{user_id}");
    let password_hash = rustshare_auth::PasswordHasher::hash(&fixture_password)
        .expect("fixture password must hash");
    insert_login_user(&pool, user_id, &email, &password_hash).await;
    clear_login_attempts(&pool).await;

    // (a) The trusted proxy forwards five wrong-password logins for one
    // client: every failure is a 401, the attempts land on the forwarded IP,
    // and the sixth attempt hits the lockout.
    for _ in 0..5 {
        let (status, _) =
            login_via_proxy(&app, TRUSTED_PROXY_PEER_IP, LOCKOUT_FORWARDED_IP, &email).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(
        login_attempt_row(&pool, LOCKOUT_FORWARDED_IP).await,
        Some((5, true)),
        "five forwarded failures must engage the block under the forwarded client IP"
    );

    let (status, body) =
        login_via_proxy(&app, TRUSTED_PROXY_PEER_IP, LOCKOUT_FORWARDED_IP, &email).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        body["error"], "Too many requests. Please try again later.",
        "the sixth attempt must hit the lockout, not credential validation"
    );

    // (b) A different forwarded client is not covered by the block and its own
    // failure is recorded under its address.
    let (status, _) =
        login_via_proxy(&app, TRUSTED_PROXY_PEER_IP, OTHER_FORWARDED_IP, &email).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "203.0.113.51 must not inherit 203.0.113.50's lockout"
    );
    assert_eq!(
        login_attempt_row(&pool, OTHER_FORWARDED_IP).await,
        Some((1, false)),
        "the other client's failure is recorded under its own address"
    );

    // (c) The same forwarded header from an untrusted peer attributes to the
    // peer: no 429 from the forwarded client's block, and the spoofed address
    // gains no attempts.
    for _ in 0..2 {
        let (status, _) =
            login_via_proxy(&app, UNTRUSTED_PEER_IP, LOCKOUT_FORWARDED_IP, &email).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "an untrusted peer must not inherit the forwarded client's block"
        );
    }
    assert_eq!(
        login_attempt_row(&pool, LOCKOUT_FORWARDED_IP).await,
        Some((5, true)),
        "spoofed headers from an untrusted peer must not add attempts to the forwarded IP"
    );
    assert_eq!(
        login_attempt_row(&pool, UNTRUSTED_PEER_IP).await,
        Some((2, false)),
        "untrusted-peer failures are attributed to the peer itself"
    );

    // Remove exactly the rows this test created; the disposable database
    // keeps everything else.
    cleanup_login_user(&pool, user_id).await;
    clear_login_attempts(&pool).await;
}

/// POST a wrong-password login to the real auth router, with the request
/// arriving from `peer_ip` (a fixed source port; the trust decision keys on
/// the IP) and carrying the given `X-Forwarded-For` value. Returns the
/// response status and JSON body.
async fn login_via_proxy(
    app: &axum::Router,
    peer_ip: &str,
    forwarded_ip: &str,
    email: &str,
) -> (StatusCode, Value) {
    let peer: SocketAddr = format!("{peer_ip}:54321")
        .parse()
        .expect("peer address must parse");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-forwarded-for", forwarded_ip)
                .extension(ConnectInfo(peer))
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "wrong password for the fixture user",
                    })
                    .to_string(),
                ))
                .expect("login request must build"),
        )
        .await
        .expect("router must respond");
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("login response body must be readable");
    (
        status,
        serde_json::from_slice(&body).expect("login response body must be JSON"),
    )
}

/// `login_attempts` state for one IP as `(failed_count, block_engaged)`.
async fn login_attempt_row(pool: &PgPool, ip_address: &str) -> Option<(i32, bool)> {
    sqlx::query_as::<_, (i32, bool)>(
        "SELECT failed_count, blocked_until IS NOT NULL FROM login_attempts WHERE ip_address = $1",
    )
    .bind(ip_address)
    .fetch_optional(pool)
    .await
    .expect("login_attempts lookup must succeed")
}

/// Remove the fixed lockout-fixture IPs so runs start and end clean even
/// after an interrupted earlier run.
async fn clear_login_attempts(pool: &PgPool) {
    sqlx::query("DELETE FROM login_attempts WHERE ip_address IN ($1, $2, $3)")
        .bind(LOCKOUT_FORWARDED_IP)
        .bind(OTHER_FORWARDED_IP)
        .bind(UNTRUSTED_PEER_IP)
        .execute(pool)
        .await
        .expect("login_attempts cleanup must succeed");
}

/// Fixture user for the lockout test, mirroring the insert convention of the
/// login tests in `handlers::auth` (direct `users` row, no tenant row needed).
async fn insert_login_user(pool: &PgPool, user_id: Uuid, email: &str, password_hash: &str) {
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota, tenant_id) VALUES ($1, $2, $3, $4, $5, FALSE, $6, $7)",
    )
    .bind(user_id)
    .bind(format!("lockout_test_user_{user_id}"))
    .bind(email)
    .bind(password_hash)
    .bind("Lockout Test User")
    .bind(10_737_418_240_i64)
    .bind(Uuid::new_v4())
    .execute(pool)
    .await
    .expect("failed to insert lockout fixture user");
}

async fn cleanup_login_user(pool: &PgPool, user_id: Uuid) {
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .ok();
}

fn assert_disposable_test_destinations() {
    // Match setup_test_server's dotenv loading, then refuse the common
    // production defaults before opening a database or object-store client.
    dotenvy::dotenv().ok();
    assert_eq!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_DB")
            .ok()
            .as_deref(),
        Some("1"),
        "set RUSTSHARE_TEST_DISPOSABLE_DB=1 only for the disposable test database"
    );
    assert_eq!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE")
            .ok()
            .as_deref(),
        Some("1"),
        "set RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE=1 only for the disposable object store"
    );
    let database_url = rustshare_server::test_guard::disposable_database_url_from_env()
        .expect("DATABASE_URL must name a loopback rustshare_test database");
    rustshare_server::test_guard::validate_disposable_database_url(&database_url)
        .expect("DATABASE_URL must remain pointed at a loopback rustshare_test database");

    let endpoint = std::env::var("S3_ENDPOINT")
        .or_else(|_| std::env::var("RUSTFS_ENDPOINT"))
        .expect("set S3_ENDPOINT or RUSTFS_ENDPOINT to the disposable local object store");
    let endpoint = url::Url::parse(&endpoint).expect("object-store endpoint must be a URL");
    assert!(
        matches!(endpoint.scheme(), "http" | "https")
            && matches!(endpoint.host_str(), Some("localhost" | "127.0.0.1" | "::1"))
            && endpoint.username().is_empty()
            && endpoint.password().is_none(),
        "object-store endpoint must use loopback without embedded credentials"
    );
    let bucket = std::env::var("S3_BUCKET")
        .or_else(|_| std::env::var("RUSTFS_BUCKET"))
        .expect("set S3_BUCKET or RUSTFS_BUCKET to a rustshare-test bucket");
    assert!(
        bucket == "rustshare-test"
            || bucket.starts_with("rustshare-test-")
            || bucket.starts_with("rustshare-test_"),
        "object-store bucket must be rustshare-test or rustshare-test-*"
    );
}

async fn admin_user_read(
    state: &rustshare_server::AppState,
    token: &str,
    uri: &str,
) -> (StatusCode, Value) {
    let response = rustshare_server::routes::admin_routes()
        .with_state(state.clone())
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

async fn insert_tenant(pool: &PgPool, tenant_id: Uuid, name: &str) {
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(tenant_id)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
}

async fn insert_user(pool: &PgPool, user_id: Uuid, tenant_id: Uuid, is_admin: bool) {
    let username = format!("user-{user_id}");
    let email = format!("{user_id}@example.test");
    sqlx::query("INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota, is_admin) VALUES ($1, $2, $3, 'test-hash', $4, $2, 0, $5)")
        .bind(user_id)
        .bind(username)
        .bind(email)
        .bind(tenant_id)
        .bind(is_admin)
        .execute(pool)
        .await
        .unwrap();
}
