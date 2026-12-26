use rustshare_core::services::NotificationService;
use rustshare_infrastructure::repositories::NotificationRepository;
use sqlx::PgPool;
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires explicitly guarded disposable PostgreSQL"]
async fn activity_share_resource_lookup_is_tenant_scoped() {
    assert_eq!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_DB")
            .ok()
            .as_deref(),
        Some("1"),
        "set RUSTSHARE_TEST_DISPOSABLE_DB=1 only for the disposable test database"
    );
    let database_url = rustshare_server::test_guard::disposable_database_url_from_env()
        .expect("DATABASE_URL must name a loopback rustshare_test database");
    rustshare_server::test_guard::validate_disposable_database_url(&database_url)
        .expect("DATABASE_URL must remain pointed at a loopback rustshare_test database");

    let pool = PgPool::connect(&database_url).await.unwrap();
    let tenant_id = Uuid::new_v4();
    let other_tenant_id = Uuid::new_v4();
    let user_id = Uuid::new_v4();
    let file_id = Uuid::new_v4();
    let share_id = Uuid::new_v4();
    let fixture = Uuid::new_v4();

    for (id, suffix) in [(tenant_id, "owner"), (other_tenant_id, "other")] {
        sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
            .bind(id)
            .bind(format!("activity-share-{fixture}-{suffix}"))
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota) VALUES ($1, $2, $3, 'hash', $4, 'Activity share test', 1024)",
    )
    .bind(user_id)
    .bind(format!("activity-share-{fixture}"))
    .bind(format!("activity-share-{fixture}@example.test"))
    .bind(tenant_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO files (id, name, path, content_hash, size, mime_type, owner_id, tenant_id, current_version, storage_key) VALUES ($1, 'activity.txt', $2, 'hash', 0, 'text/plain', $3, $4, 1, $5)",
    )
    .bind(file_id)
    .bind(format!("/{file_id}.txt"))
    .bind(user_id)
    .bind(tenant_id)
    .bind(format!("{tenant_id}/files/{file_id}"))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO shares (id, file_id, created_by, permissions, recipient_user_id, tenant_id) VALUES ($1, $2, $3, 'View', $3, $4)",
    )
    .bind(share_id)
    .bind(file_id)
    .bind(user_id)
    .bind(tenant_id)
    .execute(&pool)
    .await
    .unwrap();

    let service = NotificationService::new(NotificationRepository::new(pool.clone()));
    assert_eq!(
        service
            .activity_share_resource_ids(share_id, other_tenant_id)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        service
            .activity_share_resource_ids(share_id, tenant_id)
            .await
            .unwrap(),
        Some((Some(file_id), None))
    );

    sqlx::query("DELETE FROM shares WHERE id = $1")
        .bind(share_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM files WHERE id = $1")
        .bind(file_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM tenants WHERE id = $1 OR id = $2")
        .bind(tenant_id)
        .bind(other_tenant_id)
        .execute(&pool)
        .await
        .unwrap();
}
