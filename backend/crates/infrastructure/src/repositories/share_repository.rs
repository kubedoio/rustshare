use chrono::Utc;
use rustshare_core::domain::{FileId, FolderId, Share, ShareId, SharePermissions, UserId};
use sqlx::PgPool;
use uuid::Uuid;

fn decode_error(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.into(),
    )))
}

fn permission_from_db_value(value: &str) -> sqlx::Result<SharePermissions> {
    value
        .parse::<SharePermissions>()
        .map_err(|error| decode_error(format!("invalid share permissions `{value}`: {error}")))
}

/// SQLx row projection for the `shares` table.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct ShareRow {
    pub(crate) id: ShareId,
    pub(crate) file_id: Option<FileId>,
    pub(crate) folder_id: Option<FolderId>,
    pub(crate) share_token: Option<String>,
    pub(crate) permissions: String,
    pub(crate) password_hash: Option<String>,
    pub(crate) expires_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(crate) upload_only: bool,
    pub(crate) access_count: i32,
    pub(crate) recipient_user_id: Option<UserId>,
    pub(crate) recipient_group_id: Option<Uuid>,
    pub(crate) created_by: UserId,
    pub(crate) created_at: chrono::DateTime<chrono::Utc>,
    pub(crate) revoked_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(crate) tenant_id: Uuid,
}

impl ShareRow {
    pub(crate) fn into_domain(self) -> sqlx::Result<Share> {
        let permissions = permission_from_db_value(&self.permissions)?;
        Ok(Share {
            id: self.id,
            file_id: self.file_id,
            folder_id: self.folder_id,
            share_token: self.share_token,
            permissions,
            password_hash: self.password_hash,
            expires_at: self.expires_at,
            upload_only: self.upload_only,
            access_count: self.access_count,
            recipient_user_id: self.recipient_user_id,
            recipient_group_id: self.recipient_group_id,
            created_by: self.created_by,
            created_at: self.created_at,
            revoked_at: self.revoked_at,
            tenant_id: self.tenant_id,
        })
    }
}

/// Repository for share database operations.
pub struct ShareRepository {
    /// The database pool (public for use by other repositories).
    pub pool: PgPool,
}

impl ShareRepository {
    fn permission_to_db_value(permission: SharePermissions) -> &'static str {
        match permission {
            SharePermissions::View => "View",
            SharePermissions::Edit => "Edit",
            SharePermissions::Admin => "Admin",
        }
    }

    /// Create a new ShareRepository with the given database pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Find a user share by resource and recipient, scoped to a tenant.
    pub async fn find_user_share(
        &self,
        file_id: Option<FileId>,
        folder_id: Option<FolderId>,
        recipient_user_id: UserId,
        tenant_id: Uuid,
    ) -> anyhow::Result<Option<Share>> {
        let share = sqlx::query_as!(
            ShareRow,
            r#"
            SELECT id, file_id, folder_id, share_token, permissions, password_hash,
                   expires_at, upload_only, access_count, recipient_user_id, recipient_group_id, created_by,
                   created_at, revoked_at, tenant_id
            FROM shares
            WHERE recipient_user_id = $1
              AND tenant_id = $2
              AND file_id IS NOT DISTINCT FROM $3::uuid
              AND folder_id IS NOT DISTINCT FROM $4::uuid
              AND revoked_at IS NULL
            LIMIT 1
            "#,
            recipient_user_id,
            tenant_id,
            file_id,
            folder_id
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(share.map(ShareRow::into_domain).transpose()?)
    }

    /// List all shares received by a user (paginated), scoped to a tenant.
    pub async fn list_received_shares(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<Share>> {
        let shares = sqlx::query_as::<_, ShareRow>(
            r#"
            SELECT id, file_id, folder_id, share_token, permissions::text AS permissions, password_hash,
                   expires_at, upload_only, access_count, recipient_user_id, recipient_group_id, created_by,
                   created_at, revoked_at, tenant_id
            FROM shares
            WHERE tenant_id = $2
              AND (recipient_user_id = $1 OR recipient_group_id IN (
                  SELECT gm.group_id
                  FROM group_members gm
                  JOIN users u ON u.id = gm.user_id
                  JOIN user_groups g ON g.id = gm.group_id AND g.tenant_id = $2
                  WHERE gm.user_id = $1 AND u.tenant_id = $2 AND g.archived_at IS NULL
              ))
              AND revoked_at IS NULL
              AND (expires_at IS NULL OR expires_at > NOW())
              AND (
                  (file_id IS NOT NULL AND folder_id IS NULL AND EXISTS (
                      SELECT 1 FROM files f
                      WHERE f.id = shares.file_id
                        AND f.tenant_id = $2
                        AND f.deleted_at IS NULL
                  ))
                  OR
                  (folder_id IS NOT NULL AND file_id IS NULL AND EXISTS (
                      SELECT 1 FROM folders f
                      WHERE f.id = shares.folder_id
                        AND f.tenant_id = $2
                        AND f.deleted_at IS NULL
                  ))
              )
            ORDER BY created_at DESC
            LIMIT $3 OFFSET $4
            "#,
        )
        .bind(user_id)
        .bind(tenant_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;

        Ok(shares
            .into_iter()
            .map(ShareRow::into_domain)
            .collect::<sqlx::Result<Vec<_>>>()?)
    }

    /// List all recipients of a resource (for multi-user shares on same resource), scoped to a tenant.
    pub async fn list_share_recipients(
        &self,
        file_id: Option<FileId>,
        folder_id: Option<FolderId>,
        tenant_id: Uuid,
    ) -> anyhow::Result<Vec<Share>> {
        let shares = sqlx::query_as!(
            ShareRow,
            r#"
            SELECT id, file_id, folder_id, share_token, permissions, password_hash,
                   expires_at, upload_only, access_count, recipient_user_id, recipient_group_id, created_by,
                   created_at, revoked_at, tenant_id
            FROM shares
            WHERE tenant_id = $3
              AND recipient_user_id IS NOT NULL
              AND file_id IS NOT DISTINCT FROM $1::uuid
              AND folder_id IS NOT DISTINCT FROM $2::uuid
              AND revoked_at IS NULL
            ORDER BY created_at ASC
            "#,
            file_id,
            folder_id,
            tenant_id
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(shares
            .into_iter()
            .map(ShareRow::into_domain)
            .collect::<sqlx::Result<Vec<_>>>()?)
    }

    /// Create a new user share.
    pub async fn create_user_share(
        &self,
        file_id: Option<FileId>,
        folder_id: Option<FolderId>,
        recipient_user_id: UserId,
        permissions: SharePermissions,
        created_by: UserId,
        tenant_id: Uuid,
    ) -> anyhow::Result<Share> {
        let id = Uuid::new_v4();
        let created_at = Utc::now();
        let permissions_str = Self::permission_to_db_value(permissions);

        let share = sqlx::query_as!(
            ShareRow,
            r#"
            INSERT INTO shares (
                id, file_id, folder_id, share_token, permissions,
                password_hash, expires_at, upload_only, access_count,
                recipient_user_id, recipient_group_id, created_by, created_at, revoked_at, tenant_id
            )
            VALUES ($1, $2, $3, NULL, $4, NULL, NULL, FALSE, 0, $5, NULL, $6, $7, NULL, $8)
            RETURNING id, file_id, folder_id, share_token, permissions, password_hash,
                      expires_at, upload_only, access_count, recipient_user_id, recipient_group_id, created_by,
                      created_at, revoked_at, tenant_id
            "#,
            id,
            file_id,
            folder_id,
            permissions_str,
            recipient_user_id,
            created_by,
            created_at,
            tenant_id
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(share.into_domain()?)
    }

    /// Update recipient permission on a user share, scoped to a tenant.
    pub async fn update_share_permission(
        &self,
        share_id: ShareId,
        tenant_id: Uuid,
        new_permission: SharePermissions,
    ) -> anyhow::Result<Share> {
        let permissions_str = Self::permission_to_db_value(new_permission);

        let share = sqlx::query_as!(
            ShareRow,
            r#"
            UPDATE shares
            SET permissions = $3
            WHERE id = $1 AND tenant_id = $2
            RETURNING id, file_id, folder_id, share_token, permissions, password_hash,
                      expires_at, upload_only, access_count, recipient_user_id, recipient_group_id, created_by,
                      created_at, revoked_at, tenant_id
            "#,
            share_id,
            tenant_id,
            permissions_str
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(share.into_domain()?)
    }

    /// Delete (revoke) a share by setting revoked_at timestamp, scoped to a tenant.
    /// This is a soft delete operation.
    pub async fn delete_share(&self, share_id: ShareId, tenant_id: Uuid) -> anyhow::Result<()> {
        let revoked_at = Utc::now();

        sqlx::query!(
            r#"
            UPDATE shares
            SET revoked_at = $3
            WHERE id = $1 AND tenant_id = $2
            "#,
            share_id,
            tenant_id,
            revoked_at
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Find a share by its ID, scoped to a tenant.
    pub async fn find_share_by_id(
        &self,
        share_id: ShareId,
        tenant_id: Uuid,
    ) -> anyhow::Result<Option<Share>> {
        let share = sqlx::query_as!(
            ShareRow,
            r#"
            SELECT id, file_id, folder_id, share_token, permissions, password_hash,
                   expires_at, upload_only, access_count, recipient_user_id, recipient_group_id, created_by,
                   created_at, revoked_at, tenant_id
            FROM shares
            WHERE id = $1 AND tenant_id = $2
            "#,
            share_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(share.map(ShareRow::into_domain).transpose()?)
    }

    /// Get a share by ID (alias for find_share_by_id).
    pub async fn get_by_id(
        &self,
        share_id: ShareId,
        tenant_id: Uuid,
    ) -> anyhow::Result<Option<Share>> {
        self.find_share_by_id(share_id, tenant_id).await
    }

    /// Revoke a share (alias for delete_share).
    pub async fn revoke_share(&self, share_id: ShareId, tenant_id: Uuid) -> anyhow::Result<()> {
        self.delete_share(share_id, tenant_id).await
    }
}

// Implement ShareOps trait for ShareRepository
impl rustshare_core::services::ShareOps for ShareRepository {
    async fn find_user_share(
        &self,
        file_id: Option<rustshare_core::domain::FileId>,
        folder_id: Option<rustshare_core::domain::FolderId>,
        recipient_user_id: rustshare_core::domain::UserId,
        tenant_id: Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Share>> {
        self.find_user_share(file_id, folder_id, recipient_user_id, tenant_id)
            .await
    }

    async fn create_user_share(
        &self,
        file_id: Option<rustshare_core::domain::FileId>,
        folder_id: Option<rustshare_core::domain::FolderId>,
        recipient_user_id: rustshare_core::domain::UserId,
        permissions: rustshare_core::domain::SharePermissions,
        created_by: rustshare_core::domain::UserId,
        tenant_id: Uuid,
    ) -> anyhow::Result<rustshare_core::domain::Share> {
        self.create_user_share(
            file_id,
            folder_id,
            recipient_user_id,
            permissions,
            created_by,
            tenant_id,
        )
        .await
    }

    async fn update_share_permission(
        &self,
        share_id: rustshare_core::domain::ShareId,
        tenant_id: Uuid,
        new_permission: rustshare_core::domain::SharePermissions,
    ) -> anyhow::Result<rustshare_core::domain::Share> {
        self.update_share_permission(share_id, tenant_id, new_permission)
            .await
    }

    async fn get_by_id(
        &self,
        share_id: rustshare_core::domain::ShareId,
        tenant_id: Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Share>> {
        self.get_by_id(share_id, tenant_id).await
    }

    async fn list_received_shares(
        &self,
        user_id: rustshare_core::domain::UserId,
        tenant_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Share>> {
        self.list_received_shares(user_id, tenant_id, limit, offset)
            .await
    }

    async fn list_share_recipients(
        &self,
        file_id: Option<rustshare_core::domain::FileId>,
        folder_id: Option<rustshare_core::domain::FolderId>,
        tenant_id: Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Share>> {
        self.list_share_recipients(file_id, folder_id, tenant_id)
            .await
    }

    async fn revoke_share(
        &self,
        share_id: rustshare_core::domain::ShareId,
        tenant_id: Uuid,
    ) -> anyhow::Result<()> {
        self.revoke_share(share_id, tenant_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_share_row(permissions: &str) -> ShareRow {
        ShareRow {
            id: ShareId::new_v4(),
            file_id: Some(FileId::new_v4()),
            folder_id: None,
            share_token: Some("token".to_string()),
            permissions: permissions.to_string(),
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: None,
            recipient_group_id: None,
            created_by: UserId::new_v4(),
            created_at: Utc::now(),
            revoked_at: None,
            tenant_id: Uuid::new_v4(),
        }
    }

    #[test]
    fn share_row_maps_all_canonical_permissions() {
        for (raw, expected) in [
            ("View", SharePermissions::View),
            ("Edit", SharePermissions::Edit),
            ("Admin", SharePermissions::Admin),
        ] {
            let share = test_share_row(raw)
                .into_domain()
                .expect("canonical share permission");
            assert_eq!(share.permissions, expected);
        }
    }

    #[test]
    fn share_row_rejects_invalid_and_non_canonical_permissions() {
        for raw in ["", "view", "VIEW", "edit", "admin", "Owner"] {
            let error = test_share_row(raw)
                .into_domain()
                .expect_err("non-canonical permission should fail");
            assert!(matches!(error, sqlx::Error::Decode(_)), "{raw:?}: {error}");
        }
    }
}
