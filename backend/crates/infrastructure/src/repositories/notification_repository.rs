use chrono::{DateTime, Utc};
use rustshare_core::domain::{
    Notification, NotificationId, NotificationType, ResourceType, UserId,
};
use rustshare_core::services::{CreateNotification, NotificationError, NotificationRepositoryOps};
use sqlx::PgPool;
use uuid::Uuid;

fn decode_error(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.into(),
    )))
}

/// SQLx row projection for the `notifications` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct NotificationRow {
    id: NotificationId,
    user_id: UserId,
    notification_type: String,
    title: String,
    message: String,
    resource_id: Uuid,
    resource_type: String,
    action_url: Option<String>,
    read: bool,
    created_at: DateTime<Utc>,
    tenant_id: Uuid,
}

impl NotificationRow {
    fn into_domain(self) -> sqlx::Result<Notification> {
        let notification_type = self
            .notification_type
            .parse::<NotificationType>()
            .ok()
            .filter(|parsed| parsed.to_string() == self.notification_type)
            .ok_or_else(|| {
                decode_error(format!(
                    "invalid notification type `{}`",
                    self.notification_type
                ))
            })?;
        let resource_type = self
            .resource_type
            .parse::<ResourceType>()
            .ok()
            .filter(|parsed| parsed.to_string() == self.resource_type)
            .ok_or_else(|| {
                decode_error(format!(
                    "invalid notification resource type `{}`",
                    self.resource_type
                ))
            })?;

        Ok(Notification {
            id: self.id,
            user_id: self.user_id,
            notification_type,
            title: self.title,
            message: self.message,
            resource_id: self.resource_id,
            resource_type,
            action_url: self.action_url,
            read: self.read,
            created_at: self.created_at,
            tenant_id: self.tenant_id,
        })
    }
}

fn decode_notification(row: NotificationRow) -> Result<Notification, NotificationError> {
    row.into_domain()
        .map_err(|error| NotificationError::Database(error.to_string()))
}

/// Repository for notification database operations.
pub struct NotificationRepository {
    pool: PgPool,
}

impl NotificationRepository {
    /// Create a new NotificationRepository with the given database pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Insert a new notification.
    pub async fn create(
        &self,
        request: CreateNotification,
    ) -> Result<Notification, NotificationError> {
        let id = Uuid::new_v4();
        let created_at = Utc::now();

        let row = sqlx::query_as!(
            NotificationRow,
            r#"
            INSERT INTO notifications (
                id, user_id, notification_type, title, message,
                resource_id, resource_type, action_url, read, created_at, tenant_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, FALSE, $9, $10)
            RETURNING id, user_id,
                      notification_type as "notification_type: _",
                      title, message,
                      resource_id,
                      resource_type as "resource_type: _",
                      action_url, read, created_at, tenant_id
            "#,
            id,
            request.user_id,
            request.notification_type.to_string(),
            request.title,
            request.message,
            request.resource_id,
            request.resource_type.to_string(),
            request.action_url,
            created_at,
            request.tenant_id
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| NotificationError::Database(e.to_string()))?;

        decode_notification(row)
    }

    /// Get a notification by ID, scoped to a tenant.
    pub async fn find_by_id(
        &self,
        notification_id: NotificationId,
        tenant_id: Uuid,
    ) -> Result<Option<Notification>, NotificationError> {
        let row = sqlx::query_as!(
            NotificationRow,
            r#"
            SELECT id, user_id,
                   notification_type as "notification_type: _",
                   title, message,
                   resource_id,
                   resource_type as "resource_type: _",
                   action_url, read, created_at, tenant_id
            FROM notifications
            WHERE id = $1 AND tenant_id = $2
            "#,
            notification_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| NotificationError::Database(e.to_string()))?;

        row.map(decode_notification).transpose()
    }

    /// Resolve an activity share's resource IDs within the requested tenant.
    pub async fn activity_share_resource_ids(
        &self,
        share_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<(Option<Uuid>, Option<Uuid>)>, NotificationError> {
        sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
            "SELECT file_id, folder_id FROM shares WHERE id = $1 AND tenant_id = $2",
        )
        .bind(share_id)
        .bind(tenant_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| NotificationError::Database(error.to_string()))
    }

    /// List notifications for a user (paginated, optional unread filter), scoped to a tenant.
    pub async fn list_for_user(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
        unread_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Notification>, NotificationError> {
        if unread_only {
            let rows = sqlx::query_as!(
                NotificationRow,
                r#"
                SELECT id, user_id,
                       notification_type as "notification_type: _",
                       title, message,
                       resource_id,
                       resource_type as "resource_type: _",
                       action_url, read, created_at, tenant_id
                FROM notifications
                WHERE user_id = $1 AND tenant_id = $2 AND read = FALSE
                ORDER BY created_at DESC
                LIMIT $3 OFFSET $4
                "#,
                user_id,
                tenant_id,
                limit,
                offset
            )
            .fetch_all(&self.pool)
            .await
            .map_err(|e| NotificationError::Database(e.to_string()))?;
            rows.into_iter().map(decode_notification).collect()
        } else {
            let rows = sqlx::query_as!(
                NotificationRow,
                r#"
                SELECT id, user_id,
                       notification_type as "notification_type: _",
                       title, message,
                       resource_id,
                       resource_type as "resource_type: _",
                       action_url, read, created_at, tenant_id
                FROM notifications
                WHERE user_id = $1 AND tenant_id = $2
                ORDER BY created_at DESC
                LIMIT $3 OFFSET $4
                "#,
                user_id,
                tenant_id,
                limit,
                offset
            )
            .fetch_all(&self.pool)
            .await
            .map_err(|e| NotificationError::Database(e.to_string()))?;
            rows.into_iter().map(decode_notification).collect()
        }
    }

    /// Count unread notifications for a user, scoped to a tenant.
    pub async fn count_unread(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
    ) -> Result<i64, NotificationError> {
        let row = sqlx::query!(
            r#"
            SELECT COUNT(*) as count
            FROM notifications
            WHERE user_id = $1 AND tenant_id = $2 AND read = FALSE
            "#,
            user_id,
            tenant_id
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| NotificationError::Database(e.to_string()))?;

        Ok(row.count.unwrap_or(0))
    }

    /// Count notifications for a user with optional unread filtering, scoped to a tenant.
    pub async fn count_for_user(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
        unread_only: bool,
    ) -> Result<i64, NotificationError> {
        if unread_only {
            let row = sqlx::query!(
                r#"
                SELECT COUNT(*) as count
                FROM notifications
                WHERE user_id = $1 AND tenant_id = $2 AND read = FALSE
                "#,
                user_id,
                tenant_id
            )
            .fetch_one(&self.pool)
            .await
            .map_err(|e| NotificationError::Database(e.to_string()))?;

            Ok(row.count.unwrap_or(0))
        } else {
            let row = sqlx::query!(
                r#"
                SELECT COUNT(*) as count
                FROM notifications
                WHERE user_id = $1 AND tenant_id = $2
                "#,
                user_id,
                tenant_id
            )
            .fetch_one(&self.pool)
            .await
            .map_err(|e| NotificationError::Database(e.to_string()))?;

            Ok(row.count.unwrap_or(0))
        }
    }

    /// Mark a notification as read, scoped to a tenant.
    pub async fn mark_as_read(
        &self,
        notification_id: NotificationId,
        tenant_id: Uuid,
    ) -> Result<Notification, NotificationError> {
        let row = sqlx::query_as!(
            NotificationRow,
            r#"
            UPDATE notifications
            SET read = TRUE
            WHERE id = $1 AND tenant_id = $2
            RETURNING id, user_id,
                      notification_type as "notification_type: _",
                      title, message,
                      resource_id,
                      resource_type as "resource_type: _",
                      action_url, read, created_at, tenant_id
            "#,
            notification_id,
            tenant_id
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| NotificationError::Database(e.to_string()))?;

        decode_notification(row)
    }

    /// Delete a notification, scoped to a tenant.
    pub async fn delete(
        &self,
        notification_id: NotificationId,
        tenant_id: Uuid,
    ) -> Result<(), NotificationError> {
        sqlx::query!(
            r#"
            DELETE FROM notifications
            WHERE id = $1 AND tenant_id = $2
            "#,
            notification_id,
            tenant_id
        )
        .execute(&self.pool)
        .await
        .map_err(|e| NotificationError::Database(e.to_string()))?;

        Ok(())
    }
}

#[allow(async_fn_in_trait)]
impl NotificationRepositoryOps for NotificationRepository {
    async fn create(&self, request: CreateNotification) -> Result<Notification, NotificationError> {
        self.create(request).await
    }

    async fn find_by_id(
        &self,
        notification_id: NotificationId,
        tenant_id: Uuid,
    ) -> Result<Option<Notification>, NotificationError> {
        self.find_by_id(notification_id, tenant_id).await
    }

    async fn activity_share_resource_ids(
        &self,
        share_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<(Option<Uuid>, Option<Uuid>)>, NotificationError> {
        self.activity_share_resource_ids(share_id, tenant_id).await
    }

    async fn list_for_user(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
        unread_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Notification>, NotificationError> {
        self.list_for_user(user_id, tenant_id, unread_only, limit, offset)
            .await
    }

    async fn count_for_user(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
        unread_only: bool,
    ) -> Result<i64, NotificationError> {
        self.count_for_user(user_id, tenant_id, unread_only).await
    }

    async fn count_unread(
        &self,
        user_id: UserId,
        tenant_id: Uuid,
    ) -> Result<i64, NotificationError> {
        self.count_unread(user_id, tenant_id).await
    }

    async fn mark_as_read(
        &self,
        notification_id: NotificationId,
        tenant_id: Uuid,
    ) -> Result<Notification, NotificationError> {
        self.mark_as_read(notification_id, tenant_id).await
    }

    async fn delete(
        &self,
        notification_id: NotificationId,
        tenant_id: Uuid,
    ) -> Result<(), NotificationError> {
        self.delete(notification_id, tenant_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let id = NotificationId::new_v4();
        let user_id = UserId::new_v4();
        let resource_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let row = NotificationRow {
            id,
            user_id,
            notification_type: "share_received".to_string(),
            title: "New share".to_string(),
            message: "A file was shared with you".to_string(),
            resource_id,
            resource_type: "file".to_string(),
            action_url: Some("/files/1".to_string()),
            read: false,
            created_at,
            tenant_id,
        };

        let notification = row.into_domain().expect("valid notification row");

        assert_eq!(notification.id, id);
        assert_eq!(notification.user_id, user_id);
        assert_eq!(
            notification.notification_type,
            NotificationType::ShareReceived
        );
        assert_eq!(notification.title, "New share");
        assert_eq!(notification.message, "A file was shared with you");
        assert_eq!(notification.resource_id, resource_id);
        assert_eq!(notification.resource_type, ResourceType::File);
        assert_eq!(notification.action_url.as_deref(), Some("/files/1"));
        assert!(!notification.read);
        assert_eq!(notification.created_at, created_at);
        assert_eq!(notification.tenant_id, tenant_id);
    }

    #[test]
    fn notification_row_rejects_non_canonical_enum_values() {
        let mut row = NotificationRow {
            id: NotificationId::new_v4(),
            user_id: UserId::new_v4(),
            notification_type: "share_received".to_string(),
            title: "Title".to_string(),
            message: "Message".to_string(),
            resource_id: Uuid::new_v4(),
            resource_type: "file".to_string(),
            action_url: None,
            read: false,
            created_at: Utc::now(),
            tenant_id: Uuid::new_v4(),
        };
        for invalid in [
            "ShareReceived",
            "SHARE_RECEIVED",
            "share-received",
            " unknown ",
        ] {
            row.notification_type = invalid.to_string();
            assert!(
                matches!(row.clone().into_domain(), Err(sqlx::Error::Decode(_))),
                "{invalid:?}"
            );
        }
        row.notification_type = "share_received".to_string();
        for invalid in ["File", "FILE", " file", "unknown"] {
            row.resource_type = invalid.to_string();
            assert!(
                matches!(row.clone().into_domain(), Err(sqlx::Error::Decode(_))),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn notification_row_rejects_invalid_enum_values() {
        let row = NotificationRow {
            id: NotificationId::new_v4(),
            user_id: UserId::new_v4(),
            notification_type: "unknown".to_string(),
            title: "Title".to_string(),
            message: "Message".to_string(),
            resource_id: Uuid::new_v4(),
            resource_type: "file".to_string(),
            action_url: None,
            read: false,
            created_at: Utc::now(),
            tenant_id: Uuid::new_v4(),
        };
        assert!(row.into_domain().is_err());

        let row = NotificationRow {
            id: NotificationId::new_v4(),
            user_id: UserId::new_v4(),
            notification_type: "share_received".to_string(),
            title: "Title".to_string(),
            message: "Message".to_string(),
            resource_id: Uuid::new_v4(),
            resource_type: "unknown".to_string(),
            action_url: None,
            read: false,
            created_at: Utc::now(),
            tenant_id: Uuid::new_v4(),
        };
        assert!(row.into_domain().is_err());
    }
}
