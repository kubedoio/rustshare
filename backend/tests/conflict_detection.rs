//! Integration test: Conflict Detection Flow (Task 26)
//!
//! Tests optimistic locking for concurrent updates:
//! 1. Upload file (v1)
//! 2. Two concurrent update attempts
//! 3. One succeeds (v2)
//! 4. Other gets 409 Conflict error
//!
//! These tests require a running database and S3-compatible storage.
//! Run with: RUSTSHARE_TEST_DISPOSABLE_DB=1 RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE=1 \
//!   DATABASE_URL=postgres://rustshare@localhost:5432/rustshare_test S3_ENDPOINT=http://127.0.0.1:9000 S3_BUCKET=rustshare-test-local cargo test --test conflict_detection -- --ignored --test-threads=1

mod support;

use bytes::Bytes;
use rustshare_core::domain::User;
use rustshare_core::events::EventBroadcaster;
use rustshare_core::services::PermissionResolver;
use rustshare_core::services::{FileError, FileService};
use rustshare_infrastructure::repositories::PermissionResolverRepository;
use rustshare_storage::{EventStore, MetadataStore, ObjectStore};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

/// Setup test environment with database and S3 connections
async fn setup_test_env() -> (
    PgPool,
    Arc<EventStore>,
    Arc<MetadataStore>,
    Arc<ObjectStore>,
) {
    let database_url = support::calendar_harness::database_url();
    support::calendar_harness::assert_local_database();
    assert!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_DB")
            .ok()
            .as_deref()
            == Some("1"),
        "RUSTSHARE_TEST_DISPOSABLE_DB=1 is required"
    );
    assert!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE")
            .ok()
            .as_deref()
            == Some("1"),
        "RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE=1 is required"
    );

    let pool = PgPool::connect(&database_url)
        .await
        .expect("Failed to connect to database");

    let event_store = Arc::new(EventStore::new(pool.clone()));
    let metadata_store = Arc::new(MetadataStore::new(pool.clone()));

    let s3_endpoint = std::env::var("S3_ENDPOINT")
        .or_else(|_| std::env::var("RUSTFS_ENDPOINT"))
        .unwrap_or_else(|_| "http://localhost:9000".to_string());
    let s3_region = std::env::var("S3_REGION")
        .or_else(|_| std::env::var("RUSTFS_REGION"))
        .unwrap_or_else(|_| "us-east-1".to_string());
    let s3_bucket = std::env::var("S3_BUCKET")
        .or_else(|_| std::env::var("RUSTFS_BUCKET"))
        .unwrap_or_else(|_| "rustshare-test".to_string());
    support::calendar_harness::assert_local_object_store_with(&s3_endpoint, &s3_bucket);

    let object_store = Arc::new(
        ObjectStore::new_with_options(
            s3_endpoint,
            s3_region,
            s3_bucket,
            rustshare_storage::ObjectStoreOptions {
                auto_create_bucket: true,
            },
        )
        .await
        .expect("Failed to create object store")
        .with_blob_lock_pool(pool.clone()),
    );

    (pool, event_store, metadata_store, object_store)
}

fn create_file_service(
    event_store: Arc<EventStore>,
    metadata_store: Arc<MetadataStore>,
    object_store: Arc<ObjectStore>,
    pool: &PgPool,
) -> FileService<EventStore, MetadataStore, ObjectStore, PermissionResolverRepository> {
    let broadcaster = Arc::new(EventBroadcaster::new(100));
    let permission_resolver = Arc::new(PermissionResolver::new(Arc::new(
        PermissionResolverRepository::new(pool.clone()),
    )));
    FileService::new(
        event_store,
        metadata_store,
        object_store,
        broadcaster,
        permission_resolver,
    )
}

/// Create a test user in the database
async fn create_test_user(metadata_store: &MetadataStore, username: &str, tenant_id: Uuid) -> User {
    let user = User::new(
        username.to_string(),
        format!("{} Display", username),
        "test_password_hash".to_string(),
        format!("{}@test.local", username),
        false,
        10_737_418_240, // 10GB
        tenant_id,
    );

    metadata_store
        .create_user(&user)
        .await
        .expect("Failed to create test user");

    user
}

/// Cleanup test user from database
async fn cleanup_user(pool: &PgPool, user_id: Uuid) {
    // Delete user's files first (cascade will handle versions)
    sqlx::query("DELETE FROM files WHERE owner_id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .ok();

    // Delete user's folders
    sqlx::query("DELETE FROM folders WHERE owner_id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .ok();

    // Delete the user
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .expect("Failed to cleanup test user");
}

#[tokio::test]
#[ignore] // Requires database and S3
async fn test_optimistic_locking_conflict() {
    let (pool, event_store, metadata_store, object_store) = setup_test_env().await;

    // Create test user
    let tenant_id = Uuid::new_v4();
    let user = create_test_user(&metadata_store, "conflict_user", tenant_id).await;

    // Create FileService
    let file_service = create_file_service(
        event_store.clone(),
        metadata_store.clone(),
        object_store.clone(),
        &pool,
    );

    // Step 1: Upload file (v1)
    let initial_content = Bytes::from("Initial version 1 content");
    let file_name = "versioned-doc.txt".to_string();

    let file_v1 = file_service
        .upload_file(
            user.id,
            file_name.clone(),
            None,
            initial_content.clone(),
            "text/plain".to_string(),
            tenant_id,
        )
        .await
        .expect("Failed to upload initial file");

    assert_eq!(file_v1.current_version, 1);

    // Step 2: First update succeeds (v1 -> v2)
    let update1_content = Bytes::from("Updated content - attempt 1");

    let file_v2 = file_service
        .update_file(
            file_v1.id,
            user.id,
            1, // Expected version v1
            update1_content.clone(),
        )
        .await
        .expect("First update should succeed");

    assert_eq!(file_v2.current_version, 2);
    assert_ne!(file_v2.content_hash, file_v1.content_hash);

    // Step 3: Second update with stale version fails (409 Conflict)
    let update2_content = Bytes::from("Updated content - attempt 2 (should fail)");

    let result = file_service
        .update_file(
            file_v1.id,
            user.id,
            1, // Stale version - still expecting v1 but file is now v2
            update2_content.clone(),
        )
        .await;

    // Should get version conflict error
    assert!(
        result.is_err(),
        "Second update with stale version should fail"
    );

    match result {
        Err(FileError::VersionConflict {
            expected, actual, ..
        }) => {
            assert_eq!(expected, 1, "Expected version should be 1 (stale)");
            assert_eq!(actual, 2, "Actual version should be 2 (current)");
        }
        other => panic!("Expected VersionConflict error, got: {:?}", other),
    }

    // Step 4: Verify file is still at v2 with first update's content
    let final_file = file_service
        .get_file(file_v1.id, user.id)
        .await
        .expect("Failed to get final file");

    assert_eq!(final_file.current_version, 2);
    assert_eq!(final_file.content_hash, file_v2.content_hash);

    // Cleanup
    file_service
        .delete_file(file_v1.id, user.id)
        .await
        .expect("Failed to delete file");

    cleanup_user(&pool, user.id).await;
}

#[tokio::test]
#[ignore] // Requires database and S3
async fn test_successful_sequential_updates() {
    let (pool, event_store, metadata_store, object_store) = setup_test_env().await;

    // Create test user
    let tenant_id = Uuid::new_v4();
    let user = create_test_user(&metadata_store, "sequential_user", tenant_id).await;

    // Create FileService
    let file_service = create_file_service(
        event_store.clone(),
        metadata_store.clone(),
        object_store.clone(),
        &pool,
    );

    // Upload initial file
    let v1_content = Bytes::from("Version 1");
    let file = file_service
        .upload_file(
            user.id,
            "sequential.txt".to_string(),
            None,
            v1_content,
            "text/plain".to_string(),
            tenant_id,
        )
        .await
        .expect("Failed to upload file");

    assert_eq!(file.current_version, 1);

    // Update to v2 with correct expected version
    let v2_content = Bytes::from("Version 2");
    let file_v2 = file_service
        .update_file(file.id, user.id, 1, v2_content)
        .await
        .expect("Failed to update to v2");

    assert_eq!(file_v2.current_version, 2);

    // Update to v3 with correct expected version
    let v3_content = Bytes::from("Version 3");
    let file_v3 = file_service
        .update_file(file.id, user.id, 2, v3_content)
        .await
        .expect("Failed to update to v3");

    assert_eq!(file_v3.current_version, 3);

    // Verify version history
    let versions = file_service
        .list_versions(file.id, user.id)
        .await
        .expect("Failed to list versions");

    assert_eq!(versions.len(), 3);
    assert_eq!(versions[0].version_number, 3); // Newest first
    assert_eq!(versions[1].version_number, 2);
    assert_eq!(versions[2].version_number, 1);

    // Cleanup
    file_service
        .delete_file(file.id, user.id)
        .await
        .expect("Failed to delete file");

    cleanup_user(&pool, user.id).await;
}

#[tokio::test]
#[ignore] // Requires database and S3
async fn test_sequential_updates_with_current_versions() {
    let (pool, event_store, metadata_store, object_store) = setup_test_env().await;

    // Create test user
    let tenant_id = Uuid::new_v4();
    let user = create_test_user(&metadata_store, "noversion_user", tenant_id).await;

    // Create FileService
    let file_service = create_file_service(
        event_store.clone(),
        metadata_store.clone(),
        object_store.clone(),
        &pool,
    );

    // Upload initial file
    let v1_content = Bytes::from("Initial content");
    let file = file_service
        .upload_file(
            user.id,
            "nocheck.txt".to_string(),
            None,
            v1_content,
            "text/plain".to_string(),
            tenant_id,
        )
        .await
        .expect("Failed to upload file");

    // Update with the current expected version.
    let v2_content = Bytes::from("Updated content with current version");
    let file_v2 = file_service
        .update_file(file.id, user.id, file.current_version, v2_content.clone())
        .await
        .expect("Update with current version should succeed");

    assert_eq!(file_v2.current_version, 2);

    // A second update uses the newly returned current version.
    let v3_content = Bytes::from("Another update with current version");
    let file_v3 = file_service
        .update_file(file.id, user.id, file_v2.current_version, v3_content)
        .await
        .expect("Second update with current version should succeed");

    assert_eq!(file_v3.current_version, 3);

    // Cleanup
    file_service
        .delete_file(file.id, user.id)
        .await
        .expect("Failed to delete file");

    cleanup_user(&pool, user.id).await;
}

#[tokio::test]
#[ignore] // Requires database and S3
async fn test_multiple_conflict_scenarios() {
    let (pool, event_store, metadata_store, object_store) = setup_test_env().await;

    // Create test user
    let tenant_id = Uuid::new_v4();
    let user = create_test_user(&metadata_store, "multiconflict_user", tenant_id).await;

    // Create FileService
    let file_service = create_file_service(
        event_store.clone(),
        metadata_store.clone(),
        object_store.clone(),
        &pool,
    );

    // Upload initial file (v1)
    let file = file_service
        .upload_file(
            user.id,
            "conflicts.txt".to_string(),
            None,
            Bytes::from("v1"),
            "text/plain".to_string(),
            tenant_id,
        )
        .await
        .expect("Failed to upload file");

    // Successful update to v2
    let _ = file_service
        .update_file(file.id, user.id, 1, Bytes::from("v2"))
        .await
        .expect("Update to v2 should succeed");

    // Successful update to v3
    let _ = file_service
        .update_file(file.id, user.id, 2, Bytes::from("v3"))
        .await
        .expect("Update to v3 should succeed");

    // Try to update with v1 - should fail (too stale)
    let result = file_service
        .update_file(file.id, user.id, 1, Bytes::from("should fail"))
        .await;

    assert!(
        result.is_err(),
        "Update with v1 should fail when current is v3"
    );
    match result {
        Err(FileError::VersionConflict {
            expected, actual, ..
        }) => {
            assert_eq!(expected, 1);
            assert_eq!(actual, 3);
        }
        _ => panic!("Expected VersionConflict"),
    }

    // Try to update with v2 - should also fail
    let result = file_service
        .update_file(file.id, user.id, 2, Bytes::from("should also fail"))
        .await;

    assert!(
        result.is_err(),
        "Update with v2 should fail when current is v3"
    );
    match result {
        Err(FileError::VersionConflict {
            expected, actual, ..
        }) => {
            assert_eq!(expected, 2);
            assert_eq!(actual, 3);
        }
        _ => panic!("Expected VersionConflict"),
    }

    // Update with correct version v3 - should succeed
    let file_v4 = file_service
        .update_file(file.id, user.id, 3, Bytes::from("v4"))
        .await
        .expect("Update with correct version should succeed");

    assert_eq!(file_v4.current_version, 4);

    // Cleanup
    file_service
        .delete_file(file.id, user.id)
        .await
        .expect("Failed to delete file");

    cleanup_user(&pool, user.id).await;
}
