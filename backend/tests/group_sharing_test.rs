//! Integration tests for group sharing functionality

mod support;

use rustshare_core::domain::{Share, SharePermissions};
use rustshare_core::events::{AggregateType, EventBroadcaster, EventType};
use rustshare_core::services::{
    JwtOps, PermissionResolver, Resource, SearchIndexRepository, SearchResult, SearchService,
    ShareError, ShareNotificationRepo, ShareService,
};
use rustshare_infrastructure::repositories::PermissionResolverRepository;
use rustshare_storage::{EventStore, MetadataStore};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

struct StaticSearchIndex(SearchResult);

impl SearchIndexRepository for StaticSearchIndex {
    async fn search(
        &self,
        _tenant_id: Uuid,
        _query: &str,
        _limit: usize,
    ) -> anyhow::Result<Vec<SearchResult>> {
        Ok(vec![self.0.clone()])
    }
}

async fn test_pool() -> PgPool {
    support::calendar_harness::connect_pool().await
}

// Mock JWT manager for testing
struct MockJwtManager;

impl JwtOps for MockJwtManager {
    fn issue_share_session(
        &self,
        _share: &Share,
        _issued_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<String, String> {
        Ok("test_jwt_token".to_string())
    }
}

// Mock notification repo for testing
struct MockNotificationRepo;

impl ShareNotificationRepo for MockNotificationRepo {
    async fn was_notified(
        &self,
        _user_id: rustshare_core::domain::UserId,
        _share_id: uuid::Uuid,
    ) -> anyhow::Result<bool> {
        Ok(false)
    }

    async fn record_notification(
        &self,
        _user_id: rustshare_core::domain::UserId,
        _share_id: uuid::Uuid,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}

fn create_test_share_service(
    pool: PgPool,
) -> ShareService<EventStore, MetadataStore, MockJwtManager, MockNotificationRepo> {
    let event_store = Arc::new(EventStore::new(pool.clone()));
    let metadata_store = Arc::new(MetadataStore::new(pool.clone()));
    let broadcaster = Arc::new(EventBroadcaster::new(100));
    let jwt_manager = Arc::new(MockJwtManager);
    let notification_repo = Arc::new(MockNotificationRepo);

    ShareService::new(
        event_store,
        metadata_store,
        broadcaster,
        jwt_manager,
        notification_repo,
    )
    .with_permission_checker(Arc::new(PermissionResolver::new(Arc::new(
        PermissionResolverRepository::new(pool),
    ))))
}

struct GroupShareFixture {
    tenant_id: Uuid,
    owner_id: Uuid,
    member_id: Uuid,
    group_id: Uuid,
    file_id: Uuid,
    folder_id: Uuid,
}

async fn setup_group_share_fixture(pool: &PgPool) -> GroupShareFixture {
    let test_id = Uuid::new_v4();
    let tenant_id = Uuid::new_v4();

    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(tenant_id)
        .bind(format!("Test Tenant {}", test_id))
        .execute(pool)
        .await
        .unwrap();

    let owner_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota) VALUES ($1, $2, $3, $4, $5, $6, $7)")
        .bind(owner_id)
        .bind(format!("owner{}", test_id))
        .bind(format!("owner{}@example.com", test_id))
        .bind("hash")
        .bind(tenant_id)
        .bind(format!("Owner {}", test_id))
        .bind(10_737_418_240i64)
        .execute(pool)
        .await
        .unwrap();

    let member_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota) VALUES ($1, $2, $3, $4, $5, $6, $7)")
        .bind(member_id)
        .bind(format!("member{}", test_id))
        .bind(format!("member{}@example.com", test_id))
        .bind("hash")
        .bind(tenant_id)
        .bind(format!("Member {}", test_id))
        .bind(10_737_418_240i64)
        .execute(pool)
        .await
        .unwrap();

    let group_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1, $2, $3, $4)",
    )
    .bind(group_id)
    .bind(format!("Test Group {}", test_id))
    .bind(tenant_id)
    .bind(owner_id)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES ($1, $2)")
        .bind(group_id)
        .bind(member_id)
        .execute(pool)
        .await
        .unwrap();

    let file_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO files (id, name, path, content_hash, size, mime_type, owner_id, tenant_id, current_version, storage_key)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#,
    )
    .bind(file_id)
    .bind("test.txt")
    .bind(format!("/test_{}.txt", test_id))
    .bind("hash")
    .bind(0i64)
    .bind("text/plain")
    .bind(owner_id)
    .bind(tenant_id)
    .bind(1i32)
    .bind(format!("{}/files/{}", tenant_id, file_id))
    .execute(pool)
    .await
    .unwrap();

    let folder_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO folders (id, name, path, owner_id, tenant_id)
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(folder_id)
    .bind("test_folder")
    .bind(format!("/test_folder_{}", test_id))
    .bind(owner_id)
    .bind(tenant_id)
    .execute(pool)
    .await
    .unwrap();

    GroupShareFixture {
        tenant_id,
        owner_id,
        member_id,
        group_id,
        file_id,
        folder_id,
    }
}

async fn cleanup_group_share_fixture(
    pool: &PgPool,
    fixture: &GroupShareFixture,
    share_id: Option<Uuid>,
) {
    if let Some(sid) = share_id {
        sqlx::query("DELETE FROM shares WHERE id = $1")
            .bind(sid)
            .execute(pool)
            .await
            .ok();
    }
    sqlx::query("DELETE FROM files WHERE id = $1")
        .bind(fixture.file_id)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM folders WHERE id = $1")
        .bind(fixture.folder_id)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM group_members WHERE group_id = $1")
        .bind(fixture.group_id)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(fixture.group_id)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM users WHERE id = $1 OR id = $2")
        .bind(fixture.owner_id)
        .bind(fixture.member_id)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(fixture.tenant_id)
        .execute(pool)
        .await
        .ok();
}

/// Test creating a group share and verifying member access
#[tokio::test]
async fn test_create_group_share_success() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("Failed to create group share");

    assert_eq!(share.file_id, Some(f.file_id));
    assert_eq!(share.recipient_group_id, Some(f.group_id));
    assert_eq!(share.permissions, SharePermissions::View);
    assert!(
        share.share_token.is_none(),
        "Group share should not have a token"
    );

    // Verify member has access via permission resolver
    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));
    let has_access = resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("Permission check failed");
    assert!(
        has_access,
        "Group member should have View access to shared file"
    );

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Archiving suspends group-derived access immediately and restore reactivates retained grants.
#[tokio::test]
async fn test_archived_group_denies_access_until_restored() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());
    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("create group grant before archive");

    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));
    assert!(resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("initial permission check"));

    sqlx::query("UPDATE user_groups SET archived_at = now() WHERE id = $1")
        .bind(f.group_id)
        .execute(&pool)
        .await
        .expect("archive group");
    assert!(!resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("archived permission check"));
    assert!(share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .is_err());

    sqlx::query("UPDATE user_groups SET archived_at = NULL WHERE id = $1")
        .bind(f.group_id)
        .execute(&pool)
        .await
        .expect("restore group");
    assert!(resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("restored permission check"));

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Test that non-members cannot share with group
#[tokio::test]
async fn test_non_member_cannot_share_with_group() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    // Remove member from group so they are no longer a member
    sqlx::query("DELETE FROM group_members WHERE group_id = $1 AND user_id = $2")
        .bind(f.group_id)
        .bind(f.member_id)
        .execute(&pool)
        .await
        .unwrap();

    // Give the non-owner View access so the resource-permission check passes
    // and this test reaches the group-membership check.
    let direct_share_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO shares (id, file_id, recipient_user_id, permissions, created_by, tenant_id) VALUES ($1, $2, $3, 'View', $4, $5)",
    )
    .bind(direct_share_id)
    .bind(f.file_id)
    .bind(f.member_id)
    .bind(f.owner_id)
    .bind(f.tenant_id)
    .execute(&pool)
    .await
    .unwrap();

    // Non-owner, non-member with sufficient resource permission tries to share.
    let result = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.member_id,
            f.tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::NotGroupMember(_))),
        "Non-member should not be able to share with group"
    );

    let group_share_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM shares WHERE file_id = $1 AND recipient_group_id IS NOT NULL",
    )
    .bind(f.file_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        group_share_count, 0,
        "Refusal must not create a group share"
    );

    cleanup_group_share_fixture(&pool, &f, Some(direct_share_id)).await;
}

/// Test that resource owners can share with any group in their tenant
#[tokio::test]
async fn test_admin_can_share_with_any_group() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    // Owner is not a member of the group by default, but should still be able
    // to share because they own the resource.
    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::Edit,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("Owner should be able to share with any group in their tenant");

    assert_eq!(share.permissions, SharePermissions::Edit);

    // Resource Admins can manage the share even when they are outside the
    // recipient group; group membership is only a non-Admin delegation rule.
    let admin_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota) VALUES ($1,$2,$3,'hash',$4,'Admin',10737418240)")
        .bind(admin_id)
        .bind(format!("admin{}", Uuid::new_v4()))
        .bind(format!("admin{}@example.com", Uuid::new_v4()))
        .bind(f.tenant_id)
        .execute(&pool)
        .await
        .unwrap();
    MetadataStore::new(pool.clone())
        .create_share(&Share {
            id: Uuid::new_v4(),
            file_id: Some(f.file_id),
            folder_id: None,
            share_token: None,
            permissions: SharePermissions::Admin,
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: Some(admin_id),
            recipient_group_id: None,
            created_by: f.owner_id,
            created_at: chrono::Utc::now(),
            revoked_at: None,
            tenant_id: f.tenant_id,
        })
        .await
        .unwrap();
    let admin_target_group = Uuid::new_v4();
    sqlx::query("INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1,$2,$3,$4)")
        .bind(admin_target_group)
        .bind(format!("Admin Target {}", Uuid::new_v4()))
        .bind(f.tenant_id)
        .bind(f.owner_id)
        .execute(&pool)
        .await
        .unwrap();
    let admin_share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            admin_target_group,
            SharePermissions::Admin,
            admin_id,
            f.tenant_id,
        )
        .await
        .expect("Resource Admin outside the recipient group can share");
    assert_eq!(admin_share.permissions, SharePermissions::Admin);
    sqlx::query("DELETE FROM shares WHERE created_by = $1")
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(admin_target_group)
        .execute(&pool)
        .await
        .unwrap();

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Legacy cross-tenant membership must not confer Admin authority for
/// share-management mutations.
#[tokio::test]
async fn test_cross_tenant_group_membership_cannot_authorize_group_sharing() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let foreign_tenant_id = Uuid::new_v4();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(foreign_tenant_id)
        .bind(format!("Foreign Tenant {}", foreign_tenant_id))
        .execute(&pool)
        .await
        .unwrap();

    let foreign_group_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1, $2, $3, $4)",
    )
    .bind(foreign_group_id)
    .bind(format!("Foreign Group {}", foreign_group_id))
    .bind(foreign_tenant_id)
    .bind(f.owner_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query("INSERT INTO group_members (group_id, user_id, added_by) VALUES ($1, $2, $3)")
        .bind(foreign_group_id)
        .bind(f.member_id)
        .bind(f.owner_id)
        .execute(&pool)
        .await
        .unwrap();

    let legacy_share_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO shares (id, file_id, recipient_group_id, permissions, created_by, tenant_id) VALUES ($1, $2, $3, 'Admin', $4, $5)",
    )
    .bind(legacy_share_id)
    .bind(f.file_id)
    .bind(foreign_group_id)
    .bind(f.owner_id)
    .bind(f.tenant_id)
    .execute(&pool)
    .await
    .unwrap();

    let result = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.member_id,
            f.tenant_id,
        )
        .await;

    sqlx::query("DELETE FROM shares WHERE id = $1")
        .bind(legacy_share_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM group_members WHERE group_id = $1")
        .bind(foreign_group_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(foreign_group_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(foreign_tenant_id)
        .execute(&pool)
        .await
        .ok();
    cleanup_group_share_fixture(&pool, &f, None).await;

    assert!(
        matches!(result, Err(ShareError::PermissionDenied { .. })),
        "foreign-group membership must not authorize share administration"
    );
}

/// Test cross-tenant sharing is blocked
#[tokio::test]
async fn test_cross_tenant_sharing_blocked() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let other_tenant_id = Uuid::new_v4();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(other_tenant_id)
        .bind("Other Tenant")
        .execute(&pool)
        .await
        .unwrap();

    let other_user_id = Uuid::new_v4();
    let other_user_suffix = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota) VALUES ($1, $2, $3, $4, $5, $6, $7)")
        .bind(other_user_id)
        .bind(format!("other_user_{other_user_suffix}"))
        .bind(format!("other_{other_user_suffix}@example.com"))
        .bind("hash")
        .bind(other_tenant_id)
        .bind("Other User")
        .bind(10_737_418_240i64)
        .execute(&pool)
        .await
        .unwrap();

    // Attempt cross-tenant share
    let result = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            other_user_id,
            other_tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::FileNotFound(_))),
        "Cross-tenant sharing should be blocked"
    );

    // Cleanup cross-tenant data
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(other_user_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(other_tenant_id)
        .execute(&pool)
        .await
        .ok();
    cleanup_group_share_fixture(&pool, &f, None).await;
}

/// Test that a group share is refused when the recipient group belongs to a
/// different organization than the resource and requester (AR-03 grant
/// equality: group organization must equal resource and requester
/// organization). The resource tenant check passes here, so only the
/// group-tenant check can refuse.
#[tokio::test]
async fn test_group_share_group_from_other_tenant_refused() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    // The group lives in a second organization while the file and the
    // requester stay in the fixture tenant.
    let foreign_tenant_id = Uuid::new_v4();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(foreign_tenant_id)
        .bind(format!("Foreign Tenant {}", foreign_tenant_id))
        .execute(&pool)
        .await
        .unwrap();

    let foreign_group_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1, $2, $3, $4)",
    )
    .bind(foreign_group_id)
    .bind(format!("Foreign Group {}", foreign_group_id))
    .bind(foreign_tenant_id)
    .bind(f.owner_id)
    .execute(&pool)
    .await
    .unwrap();

    let result = share_service
        .create_group_share(
            Resource::File(f.file_id),
            foreign_group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::GroupNotFound(_))),
        "Group from another tenant should be refused"
    );

    let share_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE recipient_group_id = $1")
            .bind(foreign_group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(share_count, 0, "No share row should be written");

    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(foreign_group_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(foreign_tenant_id)
        .execute(&pool)
        .await
        .ok();
    cleanup_group_share_fixture(&pool, &f, None).await;
}

/// Test that sharing with a nonexistent group returns GroupNotFound and
/// writes no share row.
#[tokio::test]
async fn test_group_share_nonexistent_group_returns_group_not_found() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let bogus_group_id = Uuid::new_v4();

    let result = share_service
        .create_group_share(
            Resource::File(f.file_id),
            bogus_group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::GroupNotFound(id)) if id == bogus_group_id),
        "Nonexistent group should return GroupNotFound"
    );

    let share_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE recipient_group_id = $1")
            .bind(bogus_group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(share_count, 0, "No share row should be written");

    cleanup_group_share_fixture(&pool, &f, None).await;
}

/// Test that the resource-owner bypass (owners skip the membership check)
/// still enforces organization equality on the recipient group (AR-03).
#[tokio::test]
async fn test_group_folder_share_owner_bypass_still_tenant_checked() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    // A second organization holding a group the resource owner is NOT a
    // member of.
    let foreign_tenant_id = Uuid::new_v4();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(foreign_tenant_id)
        .bind(format!("Foreign Tenant {}", foreign_tenant_id))
        .execute(&pool)
        .await
        .unwrap();

    let foreign_group_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1, $2, $3, $4)",
    )
    .bind(foreign_group_id)
    .bind(format!("Foreign Group {}", foreign_group_id))
    .bind(foreign_tenant_id)
    .bind(f.owner_id)
    .execute(&pool)
    .await
    .unwrap();

    // Resource owner (not a member of the foreign group) attempts the share.
    let result = share_service
        .create_group_share(
            Resource::Folder(f.folder_id),
            foreign_group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::GroupNotFound(_))),
        "Owner sharing with a foreign-tenant group should be refused"
    );

    let share_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE recipient_group_id = $1")
            .bind(foreign_group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(share_count, 0, "No share row should be written");

    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(foreign_group_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(foreign_tenant_id)
        .execute(&pool)
        .await
        .ok();
    cleanup_group_share_fixture(&pool, &f, None).await;
}

/// Test duplicate group share prevention
#[tokio::test]
async fn test_duplicate_group_share_prevented() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("First group share should succeed");

    let result = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::Edit,
            f.owner_id,
            f.tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::GroupShareAlreadyExists)),
        "Duplicate group share should be prevented"
    );

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Test that group share access fails after share revoke
#[tokio::test]
async fn test_revoke_group_share() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("Failed to create group share");

    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));

    // Member should have access before revocation
    let has_access_before = resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("Permission check failed");
    assert!(
        has_access_before,
        "Member should have access before revocation"
    );

    // Revoke the group share
    share_service
        .revoke_group_share(share.id, f.owner_id)
        .await
        .expect("Failed to revoke group share");

    // Member should lose access after revocation
    let has_access_after = resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("Permission check failed");
    assert!(
        !has_access_after,
        "Member should lose access after group share revocation"
    );

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Test that group share access fails after membership removal
#[tokio::test]
async fn test_group_share_access_fails_after_membership_removal() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("Failed to create group share");

    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));

    // Member should have access before removal
    let has_access_before = resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("Permission check failed");
    assert!(
        has_access_before,
        "Member should have access before removal"
    );

    // Remove member from group
    sqlx::query("DELETE FROM group_members WHERE group_id = $1 AND user_id = $2")
        .bind(f.group_id)
        .bind(f.member_id)
        .execute(&pool)
        .await
        .unwrap();

    // Member should lose access after membership removal
    let has_access_after = resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View)
        .await
        .expect("Permission check failed");
    assert!(
        !has_access_after,
        "Member should lose access after being removed from group"
    );

    let file = MetadataStore::new(pool.clone())
        .find_file_by_id_unchecked(f.file_id)
        .await
        .unwrap()
        .unwrap();
    let search = SearchService::new(
        Arc::new(StaticSearchIndex(SearchResult {
            id: f.file_id,
            resource_type: "file".into(),
            name: file.name,
            path: String::new(),
            owner_id: f.owner_id,
            updated_at: chrono::Utc::now(),
        })),
        Arc::new(resolver),
    );
    assert!(
        search
            .search(f.member_id, f.tenant_id, "stale indexed ACL", 10)
            .await
            .unwrap()
            .is_empty(),
        "stale indexed ACL must not restore access after group removal"
    );

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

#[tokio::test]
async fn test_inherited_admin_can_create_group_share_and_highest_grant_wins() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    sqlx::query("UPDATE files SET parent_folder_id = $1 WHERE id = $2")
        .bind(f.folder_id)
        .bind(f.file_id)
        .execute(&pool)
        .await
        .unwrap();
    let metadata = MetadataStore::new(pool.clone());
    metadata
        .create_share(&Share {
            id: Uuid::new_v4(),
            file_id: None,
            folder_id: Some(f.folder_id),
            share_token: None,
            permissions: SharePermissions::Admin,
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: Some(f.member_id),
            recipient_group_id: None,
            created_by: f.owner_id,
            created_at: chrono::Utc::now(),
            revoked_at: None,
            tenant_id: f.tenant_id,
        })
        .await
        .unwrap();
    // A lower direct grant overlaps the inherited Admin grant. The resolver
    // must preserve the highest live permission and ShareService must use it.
    metadata
        .create_share(&Share {
            id: Uuid::new_v4(),
            file_id: Some(f.file_id),
            folder_id: None,
            share_token: None,
            permissions: SharePermissions::View,
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: Some(f.member_id),
            recipient_group_id: None,
            created_by: f.owner_id,
            created_at: chrono::Utc::now(),
            revoked_at: None,
            tenant_id: f.tenant_id,
        })
        .await
        .unwrap();

    let service = create_test_share_service(pool.clone());
    let share = service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::Edit,
            f.member_id,
            f.tenant_id,
        )
        .await
        .expect("inherited Admin authorizes group sharing");
    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));
    assert!(resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::Admin)
        .await
        .unwrap());
    service
        .revoke_group_share(share.id, f.owner_id)
        .await
        .unwrap();
    assert!(resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::Admin)
        .await
        .unwrap());
    cleanup_group_share_fixture(&pool, &f, None).await;
}

#[tokio::test]
async fn test_share_creator_cannot_raise_grant_after_losing_source_permission() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let metadata = MetadataStore::new(pool.clone());
    let source_share_id = Uuid::new_v4();
    metadata
        .create_share(&Share {
            id: source_share_id,
            file_id: Some(f.file_id),
            folder_id: None,
            share_token: None,
            permissions: SharePermissions::Edit,
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: Some(f.member_id),
            recipient_group_id: None,
            created_by: f.owner_id,
            created_at: chrono::Utc::now(),
            revoked_at: None,
            tenant_id: f.tenant_id,
        })
        .await
        .unwrap();
    let service = create_test_share_service(pool.clone());
    let delegated = service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::Edit,
            f.member_id,
            f.tenant_id,
        )
        .await
        .unwrap();
    sqlx::query("UPDATE shares SET revoked_at = NOW() WHERE id = $1")
        .bind(source_share_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(service
        .update_group_share_permission(delegated.id, SharePermissions::Admin, f.member_id)
        .await
        .is_err());
    service
        .update_group_share_permission(delegated.id, SharePermissions::Admin, f.owner_id)
        .await
        .expect("resource Admin may update the group grant");
    cleanup_group_share_fixture(&pool, &f, None).await;
}

#[tokio::test]
async fn test_legacy_nil_and_malformed_recipient_shares_do_not_grant_access() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let nil_share_id = Uuid::new_v4();
    let malformed_share_id = Uuid::new_v4();
    let mismatched_public_share_id = Uuid::new_v4();
    let mismatched_public_token = format!("tenant-mismatch-{}", Uuid::new_v4());
    let foreign_tenant = Uuid::new_v4();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(foreign_tenant)
        .bind(format!("Malformed recipient {}", Uuid::new_v4()))
        .execute(&pool)
        .await
        .unwrap();
    let foreign_user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota) VALUES ($1,$2,$3,'hash',$4,'Foreign',10737418240)")
        .bind(foreign_user)
        .bind(format!("foreign{}", Uuid::new_v4()))
        .bind(format!("foreign{}@example.com", Uuid::new_v4()))
        .bind(foreign_tenant)
        .execute(&pool)
        .await
        .unwrap();
    let foreign_group = Uuid::new_v4();
    let foreign_folder_group = Uuid::new_v4();
    sqlx::query("INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1,$2,$3,$4)")
        .bind(foreign_group)
        .bind(format!("Foreign group {}", Uuid::new_v4()))
        .bind(foreign_tenant)
        .bind(foreign_user)
        .execute(&pool)
        .await
        .unwrap();
    let foreign_child_folder_id = Uuid::new_v4();
    sqlx::query("INSERT INTO folders (id, name, path, parent_folder_id, owner_id, tenant_id) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(foreign_child_folder_id)
        .bind("foreign-child")
        .bind(format!("/foreign-child-{}", Uuid::new_v4()))
        .bind(f.folder_id)
        .bind(foreign_user)
        .bind(foreign_tenant)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1,$2,$3,$4)")
        .bind(foreign_folder_group)
        .bind(format!("Foreign folder group {}", Uuid::new_v4()))
        .bind(foreign_tenant)
        .bind(foreign_user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE files SET parent_folder_id = $1 WHERE id = $2")
        .bind(f.folder_id)
        .bind(f.file_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO shares (id, file_id, recipient_user_id, permissions, created_by, tenant_id) VALUES ($1,$2,$3,'Admin',$4,$5)")
        .bind(nil_share_id).bind(f.file_id).bind(f.member_id).bind(f.owner_id).bind(Uuid::nil())
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO shares (id, file_id, recipient_user_id, permissions, created_by, tenant_id) VALUES ($1,$2,$3,'Admin',$4,$5)")
        .bind(malformed_share_id).bind(f.file_id).bind(foreign_user)
        .bind(f.owner_id).bind(f.tenant_id).execute(&pool).await.unwrap();
    let foreign_group_share = Uuid::new_v4();
    sqlx::query("INSERT INTO shares (id, file_id, recipient_group_id, permissions, created_by, tenant_id) VALUES ($1,$2,$3,'Admin',$4,$5)")
        .bind(foreign_group_share)
        .bind(f.file_id)
        .bind(foreign_group)
        .bind(f.owner_id)
        .bind(f.tenant_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO shares (id, file_id, share_token, permissions, created_by, tenant_id) VALUES ($1,$2,$3,'View',$4,$5)")
        .bind(mismatched_public_share_id)
        .bind(f.file_id)
        .bind(&mismatched_public_token)
        .bind(f.owner_id)
        .bind(foreign_tenant)
        .execute(&pool)
        .await
        .unwrap();
    let foreign_folder_group_share = Uuid::new_v4();
    sqlx::query("INSERT INTO shares (id, folder_id, recipient_group_id, permissions, created_by, tenant_id) VALUES ($1,$2,$3,'Admin',$4,$5)")
        .bind(foreign_folder_group_share)
        .bind(f.folder_id)
        .bind(foreign_folder_group)
        .bind(f.owner_id)
        .bind(f.tenant_id)
        .execute(&pool)
        .await
        .unwrap();

    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));
    assert!(!resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::View,)
        .await
        .unwrap());

    let file = MetadataStore::new(pool.clone())
        .find_file_by_id_unchecked(f.file_id)
        .await
        .unwrap()
        .unwrap();
    let principals = resolver
        .resolve_read_principals(&file, f.tenant_id)
        .await
        .unwrap();
    assert!(!principals.contains(&format!("group:{foreign_group}")));
    assert!(!principals.contains(&format!("group:{foreign_folder_group}")));
    let service = create_test_share_service(pool.clone());
    assert!(matches!(
        service
            .get_public_share_info(&mismatched_public_token, None)
            .await,
        Err(ShareError::ShareNotFoundByToken(_))
    ));
    let public_folder_share = service
        .create_folder_share(
            f.folder_id,
            f.owner_id,
            SharePermissions::View,
            None,
            None,
            false,
            f.tenant_id,
        )
        .await
        .unwrap();
    let (_, _, folders, _) = service
        .list_public_folder_contents(
            public_folder_share.share_token.as_deref().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    assert!(folders
        .iter()
        .all(|folder| folder.id != foreign_child_folder_id));
    assert!(matches!(
        service
            .list_public_folder_contents(
                public_folder_share.share_token.as_deref().unwrap(),
                Some(foreign_child_folder_id),
                None,
            )
            .await,
        Err(ShareError::FolderNotFound(_))
    ));
    let visible = service
        .list_file_shares(f.file_id, f.owner_id)
        .await
        .unwrap();
    assert!(visible.iter().all(|share| share.id != nil_share_id
        && share.id != malformed_share_id
        && share.id != foreign_group_share
        && share.id != foreign_folder_group_share));

    sqlx::query("DELETE FROM shares WHERE id = ANY($1)")
        .bind(vec![
            nil_share_id,
            malformed_share_id,
            mismatched_public_share_id,
            public_folder_share.id,
            foreign_group_share,
            foreign_folder_group_share,
        ])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(foreign_group)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM folders WHERE id = $1")
        .bind(foreign_child_folder_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(foreign_folder_group)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(foreign_user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(foreign_tenant)
        .execute(&pool)
        .await
        .unwrap();
    cleanup_group_share_fixture(&pool, &f, None).await;
}

/// Test updating group share permission
#[tokio::test]
async fn test_update_group_share_permission() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("Failed to create group share");

    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));

    // Initially View only
    let can_edit_before = resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::Edit)
        .await
        .expect("Permission check failed");
    assert!(
        !can_edit_before,
        "Member should not have Edit before update"
    );

    // Update to Edit
    let updated = share_service
        .update_group_share_permission(share.id, SharePermissions::Edit, f.owner_id)
        .await
        .expect("Failed to update group share permission");

    assert_eq!(updated.permissions, SharePermissions::Edit);

    // Now member should have Edit
    let can_edit_after = resolver
        .check_file_permission(f.member_id, f.tenant_id, f.file_id, SharePermissions::Edit)
        .await
        .expect("Permission check failed");
    assert!(can_edit_after, "Member should have Edit after update");

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Test that revoking a group share emits an auditable ShareRevoked event
#[tokio::test]
async fn test_group_share_revoke_emits_audit_event() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());
    let event_store = Arc::new(EventStore::new(pool.clone()));

    let share = share_service
        .create_group_share(
            Resource::File(f.file_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("Failed to create group share");

    // Revoke the share
    share_service
        .revoke_group_share(share.id, f.owner_id)
        .await
        .expect("Failed to revoke group share");

    // Verify a ShareRevoked event was emitted
    let events = event_store
        .get_events(share.id, AggregateType::Share)
        .await
        .expect("Failed to fetch events");

    let revoked_events: Vec<_> = events
        .into_iter()
        .filter(|e| e.event_type == EventType::ShareRevoked)
        .collect();

    assert_eq!(
        revoked_events.len(),
        1,
        "Exactly one ShareRevoked event should be emitted"
    );
    assert_eq!(
        revoked_events[0].aggregate_id, share.id,
        "ShareRevoked event should reference the correct share"
    );

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Test that folder group shares are revoked correctly
#[tokio::test]
async fn test_group_folder_share_revoke_denies_access() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let share = share_service
        .create_group_share(
            Resource::Folder(f.folder_id),
            f.group_id,
            SharePermissions::View,
            f.owner_id,
            f.tenant_id,
        )
        .await
        .expect("Failed to create folder group share");

    let resolver =
        PermissionResolver::new(Arc::new(PermissionResolverRepository::new(pool.clone())));

    // Member should have folder access before revocation
    let has_access_before = resolver
        .check_folder_permission(
            f.member_id,
            f.tenant_id,
            f.folder_id,
            SharePermissions::View,
        )
        .await
        .expect("Permission check failed");
    assert!(
        has_access_before,
        "Member should have folder access before revocation"
    );

    // Revoke
    share_service
        .revoke_group_share(share.id, f.owner_id)
        .await
        .expect("Failed to revoke folder group share");

    // Member should lose folder access
    let has_access_after = resolver
        .check_folder_permission(
            f.member_id,
            f.tenant_id,
            f.folder_id,
            SharePermissions::View,
        )
        .await
        .expect("Permission check failed");
    assert!(
        !has_access_after,
        "Member should lose folder access after revocation"
    );

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}

/// Test SQL-based group membership check (the underlying query used by compat layer)
#[tokio::test]
async fn test_compat_layer_group_membership_sql() {
    let pool = test_pool().await;

    // Create a unique identifier for this test run
    let test_id = Uuid::new_v4();

    // Create test tenant
    let tenant_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO tenants (id, name) VALUES ($1, $2) RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(format!("Test Tenant {}", test_id))
    .fetch_one(&pool)
    .await
    .expect("Failed to create tenant");

    // Create test user
    let user_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO users (id, username, email, password_hash, tenant_id, display_name, storage_quota) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id"
    )
    .bind(Uuid::new_v4())
    .bind(format!("testuser{}", test_id))
    .bind(format!("test{}@example.com", test_id))
    .bind("hash")
    .bind(tenant_id)
    .bind(format!("Test User {}", test_id))
    .bind(10_737_418_240i64)
    .fetch_one(&pool)
    .await
    .expect("Failed to create user");

    // Create test group
    let group_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO user_groups (id, name, tenant_id, created_by) VALUES ($1, $2, $3, $4) RETURNING id"
    )
    .bind(Uuid::new_v4())
    .bind(format!("Test Group {}", test_id))
    .bind(tenant_id)
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("Failed to create group");

    // Test the SQL query used by compat layer - before adding to group should return false
    let is_member: bool = sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM group_members
            WHERE group_id = $1 AND user_id = $2
        )
        "#,
    )
    .bind(group_id)
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("Failed to check membership");

    assert!(!is_member, "User should not be a member before being added");

    // Add user to group
    sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES ($1, $2)")
        .bind(group_id)
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("Failed to add user to group");

    // Test the SQL query again - after adding to group should return true
    let is_member: bool = sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM group_members
            WHERE group_id = $1 AND user_id = $2
        )
        "#,
    )
    .bind(group_id)
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("Failed to check membership");

    assert!(is_member, "User should be a member after being added");

    // Cleanup
    sqlx::query("DELETE FROM group_members WHERE group_id = $1")
        .bind(group_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM user_groups WHERE id = $1")
        .bind(group_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(tenant_id)
        .execute(&pool)
        .await
        .ok();
}

/// Test that public file link creation is refused when the requester's
/// organization (`tenant_id`) differs from the file's organization (AR-03,
/// ADR-0041 D2).
#[tokio::test]
async fn test_public_file_share_cross_tenant_refused() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let foreign_tenant_id = Uuid::new_v4();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(foreign_tenant_id)
        .bind(format!("Foreign Tenant {}", foreign_tenant_id))
        .execute(&pool)
        .await
        .unwrap();

    // Owner requester presents a different organization than the file's.
    let result = share_service
        .create_share(
            f.file_id,
            f.owner_id,
            SharePermissions::View,
            None,
            None,
            foreign_tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::FileNotFound(_))),
        "Cross-tenant public file share should be refused"
    );

    let share_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE file_id = $1")
        .bind(f.file_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(share_count, 0, "No share row should be written");

    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(foreign_tenant_id)
        .execute(&pool)
        .await
        .ok();
    cleanup_group_share_fixture(&pool, &f, None).await;
}

/// Test that public folder link creation is refused when the requester's
/// organization (`tenant_id`) differs from the folder's organization (AR-03,
/// ADR-0041 D2).
#[tokio::test]
async fn test_public_folder_share_cross_tenant_refused() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let foreign_tenant_id = Uuid::new_v4();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(foreign_tenant_id)
        .bind(format!("Foreign Tenant {}", foreign_tenant_id))
        .execute(&pool)
        .await
        .unwrap();

    // Owner requester presents a different organization than the folder's.
    let result = share_service
        .create_folder_share(
            f.folder_id,
            f.owner_id,
            SharePermissions::View,
            None,
            None,
            false,
            foreign_tenant_id,
        )
        .await;

    assert!(
        matches!(result, Err(ShareError::FolderNotFound(_))),
        "Cross-tenant public folder share should be refused"
    );

    let share_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE folder_id = $1")
        .bind(f.folder_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(share_count, 0, "No share row should be written");

    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(foreign_tenant_id)
        .execute(&pool)
        .await
        .ok();
    cleanup_group_share_fixture(&pool, &f, None).await;
}

/// Same-tenant regression: public file and folder link creation with matching
/// organization must keep working.
#[tokio::test]
async fn test_public_shares_same_tenant_allowed() {
    let pool = test_pool().await;
    let f = setup_group_share_fixture(&pool).await;
    let share_service = create_test_share_service(pool.clone());

    let share = share_service
        .create_share(
            f.file_id,
            f.owner_id,
            SharePermissions::View,
            None,
            None,
            f.tenant_id,
        )
        .await
        .expect("Same-tenant public file share should succeed");

    let share_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE file_id = $1")
        .bind(f.file_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(share_count, 1, "Exactly one share row should be written");

    let folder_share = share_service
        .create_folder_share(
            f.folder_id,
            f.owner_id,
            SharePermissions::View,
            None,
            None,
            false,
            f.tenant_id,
        )
        .await
        .expect("Same-tenant public folder share should succeed");
    assert_eq!(folder_share.tenant_id, f.tenant_id);
    let folder_share_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE folder_id = $1")
            .bind(f.folder_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        folder_share_count, 1,
        "Exactly one folder share must be stored"
    );

    cleanup_group_share_fixture(&pool, &f, Some(share.id)).await;
}
