use super::*;

#[tokio::test]
#[ignore = "requires disposable PostgreSQL (rustshare_test on loopback) via DATABASE_URL; run with -- --ignored"]
async fn login_does_not_reveal_disabled_or_unknown_accounts() {
    let pool = super::tests::test_db_pool().await;
    let metadata_store = super::MetadataStore::new(pool.clone());
    let tenant_id = uuid::Uuid::new_v4();
    let email = format!("disabled_{}@example.com", uuid::Uuid::new_v4());
    let password = uuid::Uuid::new_v4().to_string();
    let hash = super::PasswordHasher::hash(&password).unwrap();
    let user_id = super::tests::insert_test_user(&pool, &email, &hash, tenant_id).await;
    sqlx::query("UPDATE users SET disabled_at = NOW() WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("Failed to disable test user");

    let disabled_correct_password = super::LoginRequest {
        email: email.clone(),
        password: password.to_string(),
        tenant_id: Some(tenant_id),
    };
    let disabled_wrong_password = super::LoginRequest {
        email: email.clone(),
        password: uuid::Uuid::new_v4().to_string(),
        tenant_id: Some(tenant_id),
    };
    let unknown_user = super::LoginRequest {
        email: format!("unknown_{}@example.com", uuid::Uuid::new_v4()),
        password: ['d', 'u', 'm', 'm', 'y'].into_iter().collect(),
        tenant_id: Some(tenant_id),
    };
    let ip = format!("192.0.2.{}", uuid::Uuid::new_v4().as_bytes()[0]);

    let mut responses = Vec::new();
    let mut authenticated = 0;
    for request in [
        disabled_correct_password,
        disabled_wrong_password,
        unknown_user,
    ] {
        match super::validate_credentials(&metadata_store, &request, Some(&ip)).await {
            Err(error) => {
                let response = error.into_response();
                let signature = (
                    response.status(),
                    response
                        .headers()
                        .get(axum::http::header::CONTENT_TYPE)
                        .cloned(),
                    response
                        .headers()
                        .contains_key(axum::http::header::SET_COOKIE),
                    axum::body::to_bytes(response.into_body(), usize::MAX)
                        .await
                        .expect("Failed to read login error response"),
                );
                responses.push(signature);
            }
            Ok(_) => authenticated += 1,
        }
    }

    let login_protection_enabled: bool =
        sqlx::query_scalar("SELECT login_protection_enabled FROM security_config WHERE id = 1")
            .fetch_one(&pool)
            .await
            .expect("Failed to read login protection setting");
    let failed_count: Option<i32> =
        sqlx::query_scalar("SELECT failed_count FROM login_attempts WHERE ip_address = $1")
            .bind(&ip)
            .fetch_optional(&pool)
            .await
            .expect("Failed to read failed login count");

    sqlx::query("DELETE FROM login_attempts WHERE ip_address = $1")
        .bind(&ip)
        .execute(&pool)
        .await
        .expect("Failed to clean up failed login count");
    super::tests::cleanup_test_user(&pool, user_id).await;

    assert_eq!(authenticated, 0, "failed credentials must not authenticate");
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[0].0, axum::http::StatusCode::UNAUTHORIZED);
    assert!(responses.iter().all(|response| response == &responses[0]));
    assert!(
        !responses[0].2,
        "failed login must not issue a session cookie"
    );
    if login_protection_enabled {
        assert_eq!(failed_count, Some(3));
    } else {
        assert_eq!(failed_count, None);
    }
}
