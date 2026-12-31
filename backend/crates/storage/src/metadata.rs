//! Metadata store for querying projection tables.
//!
//! NOTE: File SELECT queries use compile-time checked `sqlx::query_as!()` macros.
//! Other queries continue to use `sqlx::query!()` where type safety is enforced inline.

use anyhow::Result;
use chrono::{DateTime, NaiveDate, Utc};
use rustshare_core::domain::{
    CalendarEvent, CalendarImportJob, CalendarOauthState, CalendarSource, CalendarSyncState,
    DashboardConfig, File, FileId, FileVersion, Folder, FolderId, MailAccount, MailAccountId,
    MailAttachment, MailAttachmentId, MailImportJob, MailImportJobId, MailLink, MailLinkId,
    MailMessage, MailMessageId, MailMessagePart, MailMessagePartId, MailSmtpSettings,
    MailSortOrder, OidcLoginState, ReplicationJob, ReplicationJobStatus, ReplicationState,
    ReplicationTarget, Share, SharePermissions, Theme, User, UserId, UserSession, Vault,
    VaultAdapter, VaultDevice, VaultFile, VaultWritePolicy,
};
use rustshare_core::services::VaultSyncError;
use rustshare_core::validation::escape_ilike;
use serde_json;
use sqlx::{PgPool, Row};
use std::time::Duration;
use uuid::Uuid;

/// Business-level errors for vault file operations.
#[derive(Debug, thiserror::Error)]
pub(crate) enum VaultFileStoreError {
    #[error("file not found")]
    NotFound,
    #[error("destination exists")]
    DestinationExists,
}

/// Metadata store for querying projection tables
#[derive(Clone)]
pub struct MetadataStore {
    pool: PgPool,
}

/// Authoritative Files row and whether its owner can currently be used for
/// source-side Note reconciliation.
#[derive(Debug, Clone)]
pub struct MemoryReconcileFile {
    pub file: File,
    pub owner_available: bool,
}

/// SQLx row projection for the `files` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct FileRow {
    id: FileId,
    name: String,
    path: String,
    content_hash: String,
    size: i64,
    mime_type: String,
    parent_folder_id: Option<FolderId>,
    owner_id: UserId,
    current_version: i32,
    created_at: DateTime<Utc>,
    modified_at: DateTime<Utc>,
    starred_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    tenant_id: Uuid,
}

impl FileRow {
    fn into_domain(self) -> File {
        File {
            id: self.id,
            name: self.name,
            path: self.path,
            content_hash: self.content_hash,
            size: self.size,
            mime_type: self.mime_type,
            parent_folder_id: self.parent_folder_id,
            owner_id: self.owner_id,
            current_version: self.current_version,
            created_at: self.created_at,
            modified_at: self.modified_at,
            starred_at: self.starred_at,
            deleted_at: self.deleted_at,
            tenant_id: self.tenant_id,
        }
    }
}

/// SQLx row projection for the `folders` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct FolderRow {
    id: FolderId,
    name: String,
    path: String,
    parent_folder_id: Option<FolderId>,
    owner_id: UserId,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    starred_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    tenant_id: Uuid,
    ancestor_ids: Option<Vec<FolderId>>,
}

impl FolderRow {
    fn into_domain(self) -> Folder {
        Folder {
            id: self.id,
            name: self.name,
            path: self.path,
            parent_folder_id: self.parent_folder_id,
            owner_id: self.owner_id,
            created_at: self.created_at,
            updated_at: self.updated_at,
            starred_at: self.starred_at,
            deleted_at: self.deleted_at,
            tenant_id: self.tenant_id,
            ancestor_ids: self.ancestor_ids,
        }
    }
}

/// SQLx row projection for the `mail_accounts` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MailAccountRow {
    id: MailAccountId,
    tenant_id: Uuid,
    owner_id: UserId,
    name: String,
    host: String,
    port: i32,
    username: String,
    password_enc: String,
    tls_mode: String,
    is_enabled: bool,
    last_error: Option<String>,
    last_connected_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl MailAccountRow {
    fn into_domain(self) -> MailAccount {
        MailAccount {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            name: self.name,
            host: self.host,
            port: self.port,
            username: self.username,
            password_enc: self.password_enc,
            tls_mode: self.tls_mode,
            is_enabled: self.is_enabled,
            last_error: self.last_error,
            last_connected_at: self.last_connected_at,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `mail_import_jobs` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MailImportJobRow {
    id: MailImportJobId,
    tenant_id: Uuid,
    owner_id: UserId,
    account_id: MailAccountId,
    source_mode: String,
    folder_name: String,
    selected_uids: Option<Vec<i64>>,
    source_uidvalidity: Option<i64>,
    archive_since: Option<NaiveDate>,
    archive_before: Option<NaiveDate>,
    last_uid_validity: Option<i64>,
    last_imported_uid: Option<i64>,
    retention_days: Option<i32>,
    retry_count: i32,
    max_retries: i32,
    status: String,
    total_messages: i32,
    processed_messages: i32,
    failed_messages: i32,
    last_error: Option<String>,
    started_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl MailImportJobRow {
    fn into_domain(self) -> MailImportJob {
        MailImportJob {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            account_id: self.account_id,
            source_mode: self.source_mode,
            folder_name: self.folder_name,
            selected_uids: self.selected_uids,
            source_uidvalidity: self.source_uidvalidity,
            archive_since: self.archive_since,
            archive_before: self.archive_before,
            last_uid_validity: self.last_uid_validity,
            last_imported_uid: self.last_imported_uid,
            retention_days: self.retention_days,
            retry_count: self.retry_count,
            max_retries: self.max_retries,
            status: self.status,
            total_messages: self.total_messages,
            processed_messages: self.processed_messages,
            failed_messages: self.failed_messages,
            last_error: self.last_error,
            started_at: self.started_at,
            completed_at: self.completed_at,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `mail_smtp_settings` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MailSmtpSettingsRow {
    id: Uuid,
    tenant_id: Uuid,
    owner_id: UserId,
    mail_account_id: MailAccountId,
    host: String,
    port: i32,
    username: String,
    password_enc: String,
    tls_mode: String,
    from_address: String,
    from_name: Option<String>,
    reply_to: Option<String>,
    sent_folder: Option<String>,
    is_enabled: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl MailSmtpSettingsRow {
    fn into_domain(self) -> MailSmtpSettings {
        MailSmtpSettings {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            mail_account_id: self.mail_account_id,
            host: self.host,
            port: self.port,
            username: self.username,
            password_enc: self.password_enc,
            tls_mode: self.tls_mode,
            from_address: self.from_address,
            from_name: self.from_name,
            reply_to: self.reply_to,
            sent_folder: self.sent_folder,
            is_enabled: self.is_enabled,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `mail_links` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MailLinkRow {
    id: MailLinkId,
    tenant_id: Uuid,
    message_id: MailMessageId,
    target_type: String,
    target_id: Uuid,
    created_by: UserId,
    created_at: DateTime<Utc>,
    deleted_at: Option<DateTime<Utc>>,
}

impl MailLinkRow {
    fn into_domain(self) -> MailLink {
        MailLink {
            id: self.id,
            tenant_id: self.tenant_id,
            message_id: self.message_id,
            target_type: self.target_type,
            target_id: self.target_id,
            created_by: self.created_by,
            created_at: self.created_at,
            deleted_at: self.deleted_at,
        }
    }
}

/// SQLx row projection for the `mail_messages` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MailMessageRow {
    id: MailMessageId,
    tenant_id: Uuid,
    owner_id: UserId,
    account_id: Option<MailAccountId>,
    source_mode: String,
    source_folder: Option<String>,
    source_uid: Option<i64>,
    source_uidvalidity: Option<i64>,
    message_id: Option<String>,
    in_reply_to: Option<String>,
    #[sqlx(rename = "reference_ids")]
    references: Option<Vec<String>>,
    subject: Option<String>,
    from_address: Option<String>,
    from_name: Option<String>,
    to_addresses: serde_json::Value,
    cc_addresses: serde_json::Value,
    bcc_addresses: serde_json::Value,
    sent_at: Option<DateTime<Utc>>,
    imported_at: DateTime<Utc>,
    imported_by: UserId,
    visibility: String,
    folder_id: Option<FolderId>,
    object_key: Option<String>,
    blob_key: Option<String>,
    blob_sha256: Option<String>,
    size_bytes: Option<i64>,
    has_attachments: bool,
    archive_job_id: Option<MailImportJobId>,
    deleted_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl MailMessageRow {
    fn into_domain(self) -> MailMessage {
        MailMessage {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            account_id: self.account_id,
            source_mode: self.source_mode,
            source_folder: self.source_folder,
            source_uid: self.source_uid,
            source_uidvalidity: self.source_uidvalidity,
            message_id: self.message_id,
            in_reply_to: self.in_reply_to,
            references: self.references,
            subject: self.subject,
            from_address: self.from_address,
            from_name: self.from_name,
            to_addresses: self.to_addresses,
            cc_addresses: self.cc_addresses,
            bcc_addresses: self.bcc_addresses,
            sent_at: self.sent_at,
            imported_at: self.imported_at,
            imported_by: self.imported_by,
            visibility: self.visibility,
            folder_id: self.folder_id,
            object_key: self.object_key,
            blob_key: self.blob_key,
            blob_sha256: self.blob_sha256,
            size_bytes: self.size_bytes,
            has_attachments: self.has_attachments,
            archive_job_id: self.archive_job_id,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `mail_message_parts` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MailMessagePartRow {
    id: MailMessagePartId,
    tenant_id: Uuid,
    message_id: MailMessageId,
    part_index: i32,
    content_type: String,
    charset: Option<String>,
    blob_key: Option<String>,
    blob_sha256: Option<String>,
    size_bytes: Option<i64>,
    is_body: bool,
    created_at: DateTime<Utc>,
}

impl MailMessagePartRow {
    fn into_domain(self) -> MailMessagePart {
        MailMessagePart {
            id: self.id,
            tenant_id: self.tenant_id,
            message_id: self.message_id,
            part_index: self.part_index,
            content_type: self.content_type,
            charset: self.charset,
            blob_key: self.blob_key,
            blob_sha256: self.blob_sha256,
            size_bytes: self.size_bytes,
            is_body: self.is_body,
            created_at: self.created_at,
        }
    }
}

/// SQLx row projection for the `mail_attachments` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MailAttachmentRow {
    id: MailAttachmentId,
    tenant_id: Uuid,
    message_id: MailMessageId,
    file_id: Option<Uuid>,
    filename: String,
    mime_type: Option<String>,
    size_bytes: Option<i64>,
    part_index: Option<i32>,
    content_disposition: Option<String>,
    content_id: Option<String>,
    blob_key: Option<String>,
    created_at: DateTime<Utc>,
}

impl MailAttachmentRow {
    fn into_domain(self) -> MailAttachment {
        MailAttachment {
            id: self.id,
            tenant_id: self.tenant_id,
            message_id: self.message_id,
            file_id: self.file_id,
            filename: self.filename,
            mime_type: self.mime_type,
            size_bytes: self.size_bytes,
            part_index: self.part_index,
            content_disposition: self.content_disposition,
            content_id: self.content_id,
            blob_key: self.blob_key,
            created_at: self.created_at,
        }
    }
}

fn decode_error(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.into(),
    )))
}

pub(crate) fn permission_from_db_value(value: &str) -> sqlx::Result<SharePermissions> {
    value
        .parse::<SharePermissions>()
        .map_err(|error| decode_error(format!("invalid share permissions `{value}`: {error}")))
}

/// SQLx row projection for the `users` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct UserRow {
    id: UserId,
    username: String,
    display_name: String,
    password_hash: String,
    email: String,
    is_admin: bool,
    storage_quota: i64,
    theme: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    disabled_at: Option<DateTime<Utc>>,
    name: Option<String>,
    surname: Option<String>,
    avatar_path: Option<String>,
    email_sharing_enabled: bool,
    trash_retention_days: Option<i32>,
    tenant_id: Uuid,
    dashboard_config: sqlx::types::Json<DashboardConfig>,
}

impl UserRow {
    fn into_domain(self) -> sqlx::Result<User> {
        let theme = self
            .theme
            .parse::<Theme>()
            .ok()
            .filter(|theme| theme.to_string() == self.theme)
            .ok_or_else(|| decode_error(format!("invalid theme `{}`", self.theme)))?;
        let dashboard_config = self.dashboard_config.0;

        Ok(User {
            id: self.id,
            username: self.username,
            display_name: self.display_name,
            password_hash: self.password_hash,
            email: self.email,
            is_admin: self.is_admin,
            storage_quota: self.storage_quota,
            theme,
            created_at: self.created_at,
            updated_at: self.updated_at,
            disabled_at: self.disabled_at,
            name: self.name,
            surname: self.surname,
            avatar_path: self.avatar_path,
            email_sharing_enabled: self.email_sharing_enabled,
            trash_retention_days: self.trash_retention_days,
            tenant_id: self.tenant_id,
            dashboard_config,
        })
    }
}

/// SQLx row projection for the `shares` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct ShareRow {
    id: Uuid,
    file_id: Option<Uuid>,
    folder_id: Option<Uuid>,
    share_token: Option<String>,
    permissions: String,
    password_hash: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    upload_only: bool,
    access_count: i32,
    recipient_user_id: Option<Uuid>,
    recipient_group_id: Option<Uuid>,
    created_by: Uuid,
    created_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    tenant_id: Uuid,
}

impl ShareRow {
    fn into_domain(self) -> sqlx::Result<Share> {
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

/// SQLx row projection for the `vaults` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct VaultRow {
    id: Uuid,
    tenant_id: Uuid,
    owner_user_id: Uuid,
    name: String,
    adapter: String,
    root_path: Option<String>,
    write_policy: String,
    server_rev: i64,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl VaultRow {
    fn into_domain(self) -> sqlx::Result<Vault> {
        let adapter = self
            .adapter
            .parse::<VaultAdapter>()
            .map_err(|error| decode_error(format!("invalid vault adapter: {error}")))?;
        let write_policy = self
            .write_policy
            .parse::<VaultWritePolicy>()
            .map_err(|error| decode_error(format!("invalid vault write policy: {error}")))?;

        Ok(Vault {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_user_id: self.owner_user_id,
            name: self.name,
            adapter,
            root_path: self.root_path,
            write_policy,
            server_rev: self.server_rev,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

/// SQLx row projection for the `vault_files` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct VaultFileRow {
    id: Uuid,
    tenant_id: Uuid,
    vault_id: Uuid,
    relative_path: String,
    content_type: Option<String>,
    sha256: Option<String>,
    size: Option<i64>,
    server_rev: i64,
    mtime_client: Option<i64>,
    mtime_server: DateTime<Utc>,
    deleted: bool,
    deleted_at: Option<DateTime<Utc>>,
    last_writer_device_id: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl VaultFileRow {
    fn into_domain(self) -> VaultFile {
        VaultFile {
            id: self.id,
            tenant_id: self.tenant_id,
            vault_id: self.vault_id,
            relative_path: self.relative_path,
            content_type: self.content_type,
            sha256: self.sha256,
            size: self.size,
            server_rev: self.server_rev,
            mtime_client: self.mtime_client,
            mtime_server: self.mtime_server,
            deleted: self.deleted,
            deleted_at: self.deleted_at,
            last_writer_device_id: self.last_writer_device_id,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `vault_devices` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct VaultDeviceRow {
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    vault_id: Option<Uuid>,
    device_name: String,
    client_type: String,
    client_version: Option<String>,
    last_sync_rev: Option<i64>,
    revoked_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
}

impl VaultDeviceRow {
    fn into_domain(self) -> VaultDevice {
        VaultDevice {
            id: self.id,
            tenant_id: self.tenant_id,
            user_id: self.user_id,
            vault_id: self.vault_id,
            device_name: self.device_name,
            client_type: self.client_type,
            client_version: self.client_version,
            last_sync_rev: self.last_sync_rev,
            revoked_at: self.revoked_at,
            created_at: self.created_at,
            last_seen_at: self.last_seen_at,
        }
    }
}

/// SQLx row projection for the `calendar_sources` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct CalendarSourceRow {
    id: Uuid,
    tenant_id: Uuid,
    owner_id: UserId,
    kind: String,
    display_name: String,
    external_account: Option<String>,
    external_calendar_id: Option<String>,
    refresh_token_enc: Option<String>,
    access_token_enc: Option<String>,
    access_token_expires_at: Option<DateTime<Utc>>,
    scopes: Option<String>,
    is_enabled: bool,
    last_synced_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    status: String,
    deleted_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl CalendarSourceRow {
    fn into_domain(self) -> CalendarSource {
        CalendarSource {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            kind: self.kind,
            display_name: self.display_name,
            external_account: self.external_account,
            external_calendar_id: self.external_calendar_id,
            refresh_token_enc: self.refresh_token_enc,
            access_token_enc: self.access_token_enc,
            access_token_expires_at: self.access_token_expires_at,
            scopes: self.scopes,
            is_enabled: self.is_enabled,
            last_synced_at: self.last_synced_at,
            last_error: self.last_error,
            status: self.status,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `calendar_events` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct CalendarEventRow {
    id: Uuid,
    tenant_id: Uuid,
    owner_id: UserId,
    source_id: Uuid,
    external_uid: Option<String>,
    external_etag: Option<String>,
    recurrence_id: Option<String>,
    title: String,
    description: Option<String>,
    location: Option<String>,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    all_day: bool,
    original_date: Option<NaiveDate>,
    timezone: String,
    rrule: Option<String>,
    status: String,
    read_only: bool,
    raw: Option<serde_json::Value>,
    deleted_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl CalendarEventRow {
    fn into_domain(self) -> CalendarEvent {
        CalendarEvent {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            source_id: self.source_id,
            external_uid: self.external_uid,
            external_etag: self.external_etag,
            recurrence_id: self.recurrence_id,
            title: self.title,
            description: self.description,
            location: self.location,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            all_day: self.all_day,
            original_date: self.original_date,
            timezone: self.timezone,
            rrule: self.rrule,
            status: self.status,
            read_only: self.read_only,
            raw: self.raw,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `calendar_sync_states` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct CalendarSyncStateRow {
    source_id: Uuid,
    next_sync_at: DateTime<Utc>,
    locked_at: Option<DateTime<Utc>>,
    locked_by: Option<String>,
    cursor_kind: Option<String>,
    cursor_value: Option<String>,
    cursor_expires_at: Option<DateTime<Utc>>,
    last_synced_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl CalendarSyncStateRow {
    fn into_domain(self) -> CalendarSyncState {
        CalendarSyncState {
            source_id: self.source_id,
            next_sync_at: self.next_sync_at,
            locked_at: self.locked_at,
            locked_by: self.locked_by,
            cursor_kind: self.cursor_kind,
            cursor_value: self.cursor_value,
            cursor_expires_at: self.cursor_expires_at,
            last_synced_at: self.last_synced_at,
            last_error: self.last_error,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// SQLx row projection for the `calendar_oauth_states` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct CalendarOauthStateRow {
    state: String,
    tenant_id: Uuid,
    owner_id: UserId,
    kind: String,
    expires_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
}

impl CalendarOauthStateRow {
    fn into_domain(self) -> CalendarOauthState {
        CalendarOauthState {
            state: self.state,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            kind: self.kind,
            expires_at: self.expires_at,
            created_at: self.created_at,
        }
    }
}

/// SQLx row projection for the `calendar_import_jobs` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct CalendarImportJobRow {
    id: Uuid,
    tenant_id: Uuid,
    owner_id: UserId,
    source_id: Uuid,
    claim_token: Option<Uuid>,
    status: String,
    filename: String,
    size_bytes: i64,
    total_events: i32,
    processed_events: i32,
    failed_events: i32,
    last_error: Option<String>,
    started_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl CalendarImportJobRow {
    fn into_domain(self) -> CalendarImportJob {
        CalendarImportJob {
            id: self.id,
            tenant_id: self.tenant_id,
            owner_id: self.owner_id,
            source_id: self.source_id,
            claim_token: self.claim_token,
            status: self.status,
            filename: self.filename,
            size_bytes: self.size_bytes,
            total_events: self.total_events,
            processed_events: self.processed_events,
            failed_events: self.failed_events,
            last_error: self.last_error,
            started_at: self.started_at,
            completed_at: self.completed_at,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// Identity of a stored recurring-event override: the `source_id` the mirrored
/// row belongs to, the `external_uid` of the recurring master (or the row's own
/// id), and the `recurrence_id` of the overridden occurrence. The source is
/// part of the key: two sources may expose the same `external_uid`, so keying
/// suppression by uid alone would suppress the other source's occurrence.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct CalendarEventOverrideKey {
    pub source_id: Uuid,
    pub external_uid: String,
    pub recurrence_id: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ObjectGcCandidate {
    pub id: Uuid,
    pub object_key: String,
    pub reason: String,
    pub attempt_count: i32,
    pub locked_by: Option<String>,
}

/// Full queue row for one object GC candidate. Read-only scans use this to
/// classify a key without claiming or modifying the queue.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ObjectGcCandidateRow {
    pub id: Uuid,
    pub object_key: String,
    pub reason: String,
    pub not_before: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    pub attempt_count: i32,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub state: String,
    pub locked_at: Option<DateTime<Utc>>,
    pub locked_by: Option<String>,
    pub completed_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub operator_hold: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct BlobReferenceSummary {
    pub files: i64,
    pub file_versions: i64,
    pub vault_files: i64,
    pub mail_messages: i64,
    pub mail_message_parts: i64,
    pub mail_attachments: i64,
    pub replication_jobs: i64,
}

fn require_sole_enabled_admin(admin_ids: &[Uuid]) -> Result<Uuid> {
    match admin_ids {
        [admin_id] => Ok(*admin_id),
        _ => anyhow::bail!(
            "admin recovery requires exactly one enabled administrator; no changes made"
        ),
    }
}

impl BlobReferenceSummary {
    pub fn total(&self) -> i64 {
        self.files
            + self.file_versions
            + self.vault_files
            + self.mail_messages
            + self.mail_message_parts
            + self.mail_attachments
            + self.replication_jobs
    }
}

/// Maximum rows returned by `list_calendar_import_jobs_by_owner` (the import
/// endpoint returns the newest jobs only).
const CALENDAR_IMPORT_JOBS_LIST_LIMIT: i64 = 100;

impl MetadataStore {
    /// Get access to the underlying database pool
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

#[derive(Debug, Clone)]
pub struct OwnedPublicShare {
    pub share: Share,
    pub resource_id: Uuid,
    pub resource_type: String,
    pub resource_name: String,
}

/// Folder with share information
#[derive(Debug, Clone)]
pub struct FolderWithShares {
    pub id: Uuid,
    pub name: String,
    pub path: String,
    pub parent_folder_id: Option<Uuid>,
    pub owner_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub tenant_id: Uuid,
    pub starred_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub ancestor_ids: Option<Vec<Uuid>>,
    pub is_shared: bool,
    pub share_count: i64,
    pub share_expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct PublicShareAccessLogEntry {
    pub accessed_at: DateTime<Utc>,
    pub action: String,
    pub success: bool,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub actor_type: Option<String>,
    pub actor_label: Option<String>,
    pub share_session_id: Option<Uuid>,
    pub share_session_subject: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReplicationAttemptRecord<'a> {
    pub job_id: Uuid,
    pub target_id: Uuid,
    pub attempt_number: i32,
    pub status: &'a str,
    pub error_message: Option<&'a str>,
    pub started_at: DateTime<Utc>,
    pub completed_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ShareAccessLogEntry {
    pub share_id: Uuid,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub action: String,
    pub success: bool,
    pub actor_type: Option<String>,
    pub actor_label: Option<String>,
    pub share_session_id: Option<Uuid>,
    pub share_session_subject: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UserSecurityEventRecord<'a> {
    pub user_id: Uuid,
    pub event_type: &'a str,
    pub description: &'a str,
    pub ip_address: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    pub session_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub struct UserSecurityEvent {
    pub id: Uuid,
    pub event_type: String,
    pub description: String,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub session_id: Option<Uuid>,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct SecurityConfig {
    pub login_protection_enabled: bool,
    pub max_login_attempts: i32,
    pub login_block_duration_minutes: i32,
    pub updated_at: DateTime<Utc>,
}

impl MetadataStore {
    fn permission_to_db_value(permission: SharePermissions) -> &'static str {
        match permission {
            SharePermissions::View => "View",
            SharePermissions::Edit => "Edit",
            SharePermissions::Admin => "Admin",
        }
    }

    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn create_mail_message(&self, msg: &MailMessage) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO mail_messages (
                id, tenant_id, owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity,
                message_id, in_reply_to, reference_ids, subject, from_address, from_name,
                to_addresses, cc_addresses, bcc_addresses, sent_at, imported_at, imported_by,
                visibility, folder_id, object_key, blob_key, blob_sha256, size_bytes, has_attachments,
                archive_job_id, deleted_at, created_at, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8,
                $9, $10, $11, $12, $13, $14,
                $15, $16, $17, $18, $19, $20,
                $21, $22, $23, $24, $25, $26, $27, $28,
                $29, $30, $31
            )
            "#,
            msg.id,
            msg.tenant_id,
            msg.owner_id,
            msg.account_id,
            msg.source_mode,
            msg.source_folder,
            msg.source_uid,
            msg.source_uidvalidity,
            msg.message_id,
            msg.in_reply_to,
            msg.references.as_deref(),
            msg.subject,
            msg.from_address,
            msg.from_name,
            msg.to_addresses,
            msg.cc_addresses,
            msg.bcc_addresses,
            msg.sent_at,
            msg.imported_at,
            msg.imported_by,
            msg.visibility,
            msg.folder_id,
            msg.object_key,
            msg.blob_key,
            msg.blob_sha256,
            msg.size_bytes,
            msg.has_attachments,
            msg.archive_job_id,
            msg.deleted_at,
            msg.created_at,
            msg.updated_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn update_mail_message_in_reply_to(
        &self,
        id: Uuid,
        owner_id: Uuid,
        in_reply_to: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            r#"
            UPDATE mail_messages
            SET in_reply_to = $3, updated_at = NOW()
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
        )
        .bind(id)
        .bind(owner_id)
        .bind(in_reply_to)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Insert a mail message if one does not already exist for the same source.
    ///
    /// Returns `true` if a new row was inserted, `false` if the unique source
    /// key already existed.
    pub async fn create_mail_message_if_not_exists(&self, msg: &MailMessage) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            INSERT INTO mail_messages (
                id, tenant_id, owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity,
                message_id, in_reply_to, reference_ids, subject, from_address, from_name,
                to_addresses, cc_addresses, bcc_addresses, sent_at, imported_at, imported_by,
                visibility, folder_id, object_key, blob_key, blob_sha256, size_bytes, has_attachments,
                archive_job_id, deleted_at, created_at, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8,
                $9, $10, $11, $12, $13, $14,
                $15, $16, $17, $18, $19, $20,
                $21, $22, $23, $24, $25, $26, $27, $28,
                $29, $30, $31
            )
            ON CONFLICT (owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity)
            WHERE deleted_at IS NULL AND source_mode IN ('imap_selected', 'imap_archive')
            DO NOTHING
            "#,
            msg.id,
            msg.tenant_id,
            msg.owner_id,
            msg.account_id,
            msg.source_mode,
            msg.source_folder,
            msg.source_uid,
            msg.source_uidvalidity,
            msg.message_id,
            msg.in_reply_to,
            msg.references.as_deref(),
            msg.subject,
            msg.from_address,
            msg.from_name,
            msg.to_addresses,
            msg.cc_addresses,
            msg.bcc_addresses,
            msg.sent_at,
            msg.imported_at,
            msg.imported_by,
            msg.visibility,
            msg.folder_id,
            msg.object_key,
            msg.blob_key,
            msg.blob_sha256,
            msg.size_bytes,
            msg.has_attachments,
            msg.archive_job_id,
            msg.deleted_at,
            msg.created_at,
            msg.updated_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Update the folder_id of an existing mail message.
    pub async fn update_mail_message_folder_id(
        &self,
        id: uuid::Uuid,
        folder_id: uuid::Uuid,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE mail_messages
            SET folder_id = $2, updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL
            "#,
            id,
            folder_id,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Reassign a mail message to a different archive job.
    ///
    /// Used when a new archive job encounters a message that was previously
    /// imported by another archive job that is no longer active, so the
    /// current job's retention policy applies to it.
    ///
    /// The update is a compare-and-swap on `archive_job_id`: it only succeeds
    /// if the row still has `expected_archive_job_id`. Returns `true` if a row
    /// was updated.
    pub async fn update_mail_message_archive_job_id(
        &self,
        id: uuid::Uuid,
        owner_id: UserId,
        expected_archive_job_id: Option<MailImportJobId>,
        new_archive_job_id: MailImportJobId,
    ) -> Result<bool> {
        let rows = sqlx::query!(
            r#"
            UPDATE mail_messages
            SET archive_job_id = $3, updated_at = NOW()
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
              AND archive_job_id IS NOT DISTINCT FROM $4
            "#,
            id,
            owner_id,
            new_archive_job_id,
            expected_archive_job_id as Option<MailImportJobId>,
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(rows > 0)
    }

    /// Hard-delete a mail message row. Intended for cleaning up a partially
    /// imported message when artifact creation fails after the row was inserted
    /// for deduplication.
    pub async fn delete_mail_message(&self, id: uuid::Uuid, owner_id: Uuid) -> Result<u64> {
        let result = sqlx::query!(
            r#"
            DELETE FROM mail_messages
            WHERE id = $1 AND owner_id = $2
            "#,
            id,
            owner_id
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    pub async fn create_mail_message_part(&self, part: &MailMessagePart) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO mail_message_parts (
                id, tenant_id, message_id, part_index, content_type, charset,
                blob_key, blob_sha256, size_bytes, is_body, created_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
            part.id,
            part.tenant_id,
            part.message_id,
            part.part_index,
            part.content_type,
            part.charset,
            part.blob_key,
            part.blob_sha256,
            part.size_bytes,
            part.is_body,
            part.created_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn create_mail_attachment(&self, attachment: &MailAttachment) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO mail_attachments (
                id, tenant_id, message_id, file_id, filename, mime_type,
                size_bytes, part_index, content_disposition, content_id, blob_key, created_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            "#,
        )
        .bind(attachment.id)
        .bind(attachment.tenant_id)
        .bind(attachment.message_id)
        .bind(attachment.file_id)
        .bind(&attachment.filename)
        .bind(&attachment.mime_type)
        .bind(attachment.size_bytes)
        .bind(attachment.part_index)
        .bind(&attachment.content_disposition)
        .bind(&attachment.content_id)
        .bind(&attachment.blob_key)
        .bind(attachment.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// List body parts for a mail message, scoped to the owning user and tenant.
    pub async fn list_mail_message_parts_by_message_id(
        &self,
        message_id: Uuid,
        tenant_id: Uuid,
        owner_id: Uuid,
    ) -> Result<Vec<MailMessagePart>> {
        let rows = sqlx::query_as!(
            MailMessagePartRow,
            r#"
            SELECT
                p.id, p.tenant_id, p.message_id, p.part_index, p.content_type, p.charset,
                p.blob_key, p.blob_sha256, p.size_bytes, p.is_body, p.created_at
            FROM mail_message_parts p
            WHERE p.message_id = $1
              AND p.tenant_id = $2
              AND EXISTS (
                  SELECT 1 FROM mail_messages m
                  WHERE m.id = p.message_id
                    AND m.tenant_id = $2
                    AND m.owner_id = $3
                    AND m.deleted_at IS NULL
              )
            ORDER BY p.part_index ASC
            "#,
            message_id,
            tenant_id,
            owner_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(MailMessagePartRow::into_domain)
            .collect())
    }

    /// Find a single mail message part by ID, scoped to the owning user and tenant.
    pub async fn find_mail_message_part_by_id(
        &self,
        part_id: Uuid,
        message_id: Uuid,
        tenant_id: Uuid,
        owner_id: Uuid,
    ) -> Result<Option<MailMessagePart>> {
        let row = sqlx::query_as!(
            MailMessagePartRow,
            r#"
            SELECT
                p.id, p.tenant_id, p.message_id, p.part_index, p.content_type, p.charset,
                p.blob_key, p.blob_sha256, p.size_bytes, p.is_body, p.created_at
            FROM mail_message_parts p
            WHERE p.id = $1
              AND p.message_id = $2
              AND p.tenant_id = $3
              AND EXISTS (
                  SELECT 1 FROM mail_messages m
                  WHERE m.id = p.message_id
                    AND m.tenant_id = $3
                    AND m.owner_id = $4
                    AND m.deleted_at IS NULL
              )
            "#,
            part_id,
            message_id,
            tenant_id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailMessagePartRow::into_domain))
    }

    /// List all attachments for a mail message, scoped to the owning user and tenant.
    pub async fn list_mail_attachments_by_message_id(
        &self,
        message_id: Uuid,
        tenant_id: Uuid,
        owner_id: Uuid,
    ) -> Result<Vec<MailAttachment>> {
        let rows = sqlx::query_as::<_, MailAttachmentRow>(
            r#"
            SELECT
                a.id, a.tenant_id, a.message_id, a.file_id, a.filename, a.mime_type,
                a.size_bytes, a.part_index, a.content_disposition, a.content_id, a.blob_key, a.created_at
            FROM mail_attachments a
            JOIN mail_messages m ON m.id = a.message_id
            WHERE a.message_id = $1 AND m.tenant_id = $2 AND m.owner_id = $3
            ORDER BY a.filename
            "#,
        )
        .bind(message_id)
        .bind(tenant_id)
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(MailAttachmentRow::into_domain)
            .collect())
    }

    /// Find a single mail attachment by ID, scoped to the owning user and tenant.
    pub async fn find_mail_attachment_by_id(
        &self,
        attachment_id: Uuid,
        message_id: Uuid,
        tenant_id: Uuid,
        owner_id: Uuid,
    ) -> Result<Option<MailAttachment>> {
        let row = sqlx::query_as::<_, MailAttachmentRow>(
            r#"
            SELECT
                a.id, a.tenant_id, a.message_id, a.file_id, a.filename, a.mime_type,
                a.size_bytes, a.part_index, a.content_disposition, a.content_id, a.blob_key, a.created_at
            FROM mail_attachments a
            JOIN mail_messages m ON m.id = a.message_id
            WHERE a.id = $1 AND a.message_id = $2 AND m.tenant_id = $3 AND m.owner_id = $4
            "#,
        )
        .bind(attachment_id)
        .bind(message_id)
        .bind(tenant_id)
        .bind(owner_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailAttachmentRow::into_domain))
    }

    /// Find a mail message by ID.
    ///
    /// This method does not enforce tenant or ownership checks. Callers must
    /// verify `msg.tenant_id` and `msg.owner_id` before returning the message
    /// to a user.
    pub async fn find_mail_message_by_id(&self, id: Uuid) -> Result<Option<MailMessage>> {
        let row = sqlx::query_as!(
            MailMessageRow,
            r#"
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity,
                message_id, in_reply_to, reference_ids AS references, subject, from_address, from_name,
                to_addresses, cc_addresses, bcc_addresses, sent_at, imported_at, imported_by,
                visibility, folder_id, object_key, blob_key, blob_sha256, size_bytes, has_attachments,
                archive_job_id, deleted_at, created_at, updated_at
            FROM mail_messages
            WHERE id = $1 AND deleted_at IS NULL
            "#,
            id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailMessageRow::into_domain))
    }

    /// Batch lookup: ids of already-imported messages for a page of IMAP UIDs.
    ///
    /// Returns `(source_uid, id)` pairs so callers can mark remote message
    /// summaries as already imported without one query per message.
    pub async fn find_imported_mail_message_ids(
        &self,
        owner_id: UserId,
        account_id: MailAccountId,
        source_folder: &str,
        source_uids: &[i64],
        source_uidvalidity: Option<i64>,
    ) -> Result<Vec<(i64, Uuid)>> {
        let rows = sqlx::query!(
            r#"
            SELECT source_uid, id
            FROM mail_messages
            WHERE owner_id = $1
              AND account_id = $2
              AND source_folder = $3
              AND source_uid = ANY($4)
              AND source_uidvalidity IS NOT DISTINCT FROM $5
              AND deleted_at IS NULL
            "#,
            owner_id,
            account_id,
            source_folder,
            source_uids,
            source_uidvalidity
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| row.source_uid.map(|uid| (uid, row.id)))
            .collect())
    }

    /// Find an existing mail message imported from the same IMAP account/folder/UIDVALIDITY.
    pub async fn find_mail_message_by_source(
        &self,
        owner_id: UserId,
        account_id: MailAccountId,
        source_mode: &str,
        source_folder: &str,
        source_uid: i64,
        source_uidvalidity: Option<i64>,
    ) -> Result<Option<MailMessage>> {
        let row = sqlx::query_as!(
            MailMessageRow,
            r#"
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity,
                message_id, in_reply_to, reference_ids AS references, subject, from_address, from_name,
                to_addresses, cc_addresses, bcc_addresses, sent_at, imported_at, imported_by,
                visibility, folder_id, object_key, blob_key, blob_sha256, size_bytes, has_attachments,
                archive_job_id, deleted_at, created_at, updated_at
            FROM mail_messages
            WHERE owner_id = $1
              AND account_id = $2
              AND source_mode = $3
              AND source_folder = $4
              AND source_uid = $5
              AND source_uidvalidity IS NOT DISTINCT FROM $6
              AND deleted_at IS NULL
            "#,
            owner_id,
            account_id,
            source_mode,
            source_folder,
            source_uid,
            source_uidvalidity
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailMessageRow::into_domain))
    }

    /// Returns true if another running import job (not `exclude_job_id`) covers
    /// the same owner/account/folder/UID. Used to avoid deleting a partial
    /// `mail_messages` row that belongs to an active concurrent import.
    pub async fn has_other_running_import_job_for_uid(
        &self,
        owner_id: UserId,
        account_id: MailAccountId,
        folder_name: &str,
        uid: i64,
        exclude_job_id: MailImportJobId,
    ) -> Result<bool> {
        let exists = sqlx::query_scalar!(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM mail_import_jobs
                WHERE owner_id = $1
                  AND account_id = $2
                  AND folder_name = $3
                  AND $4 = ANY(selected_uids)
                  AND status = 'running'
                  AND id != $5
                  AND deleted_at IS NULL
            ) AS "exists!"
            "#,
            owner_id,
            account_id,
            folder_name,
            uid,
            exclude_job_id
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    /// Persist a new Mail link inside an existing transaction.
    ///
    /// Returns `true` if a new row was inserted, or `false` if an active link
    /// for the same message/target already exists (unique conflict).
    pub async fn create_mail_link_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        link: &MailLink,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            INSERT INTO mail_links (
                id, tenant_id, message_id, target_type, target_id, created_by, created_at, deleted_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            ON CONFLICT (message_id, target_type, target_id) WHERE deleted_at IS NULL
            DO NOTHING
            "#,
            link.id,
            link.tenant_id,
            link.message_id,
            link.target_type,
            link.target_id,
            link.created_by,
            link.created_at,
            link.deleted_at,
        )
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Persist a new Mail link.
    ///
    /// Returns `true` if a new row was inserted, or `false` if an active link
    /// for the same message/target already exists.
    pub async fn create_mail_link(&self, link: &MailLink) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let inserted = self.create_mail_link_in_tx(&mut tx, link).await?;
        tx.commit().await?;
        Ok(inserted)
    }

    /// Soft-delete a Mail link inside an existing transaction and return true if a row was updated.
    pub async fn soft_delete_mail_link_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        link_id: MailLinkId,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE mail_links
            SET deleted_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL
            "#,
            link_id
        )
        .execute(&mut **tx)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Soft-delete a Mail link and return true if a row was updated.
    pub async fn soft_delete_mail_link(&self, link_id: MailLinkId) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let updated = self.soft_delete_mail_link_in_tx(&mut tx, link_id).await?;
        tx.commit().await?;
        Ok(updated)
    }

    /// List active links for a Mail message, scoped to tenant.
    pub async fn list_mail_links_by_message(
        &self,
        message_id: MailMessageId,
        tenant_id: Uuid,
    ) -> Result<Vec<MailLink>> {
        let rows = sqlx::query_as!(
            MailLinkRow,
            r#"
            SELECT
                id, tenant_id, message_id, target_type, target_id, created_by, created_at, deleted_at
            FROM mail_links
            WHERE message_id = $1 AND tenant_id = $2 AND deleted_at IS NULL
            ORDER BY created_at
            "#,
            message_id,
            tenant_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(MailLinkRow::into_domain).collect())
    }

    pub async fn list_mail_messages(
        &self,
        tenant_id: Uuid,
        owner_id: Uuid,
    ) -> Result<Vec<MailMessage>> {
        let rows = sqlx::query_as!(
            MailMessageRow,
            r#"
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity,
                message_id, in_reply_to, reference_ids AS references, subject, from_address, from_name,
                to_addresses, cc_addresses, bcc_addresses, sent_at, imported_at, imported_by,
                visibility, folder_id, object_key, blob_key, blob_sha256, size_bytes, has_attachments,
                archive_job_id, deleted_at, created_at, updated_at
            FROM mail_messages
            WHERE tenant_id = $1 AND owner_id = $2 AND deleted_at IS NULL
            ORDER BY imported_at DESC, created_at DESC
            "#,
            tenant_id,
            owner_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(MailMessageRow::into_domain).collect())
    }

    pub async fn list_mail_messages_page(
        &self,
        tenant_id: Uuid,
        owner_id: Uuid,
        search: Option<&str>,
        cursor: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
        sort: MailSortOrder,
    ) -> Result<Vec<MailMessage>> {
        let (cursor_at, cursor_id) = cursor.unzip();
        // The ordering is (COALESCE(sent_at, imported_at), id) so messages
        // without a Date header fall back to their import time and the id
        // keeps the order deterministic. Direction fragments come from this
        // match only — never from user input — so the interpolation is safe.
        let (direction, cursor_cmp) = match sort {
            MailSortOrder::DateDesc => ("DESC", "<"),
            MailSortOrder::DateAsc => ("ASC", ">"),
        };
        let sql = format!(
            r#"
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity,
                message_id, in_reply_to, reference_ids, subject, from_address, from_name,
                to_addresses, cc_addresses, bcc_addresses, sent_at, imported_at, imported_by,
                visibility, folder_id, object_key, blob_key, blob_sha256, size_bytes, has_attachments,
                archive_job_id, deleted_at, created_at, updated_at
            FROM mail_messages
            WHERE tenant_id = $1 AND owner_id = $2 AND deleted_at IS NULL
              AND source_mode <> 'draft'
              AND ($3::text IS NULL OR subject ILIKE '%' || $3 || '%'
                   OR from_address ILIKE '%' || $3 || '%'
                   OR from_name ILIKE '%' || $3 || '%'
                   OR to_addresses::text ILIKE '%' || $3 || '%')
              AND ($4::timestamptz IS NULL OR (COALESCE(sent_at, imported_at), id) {cursor_cmp} ($4, $5))
            ORDER BY COALESCE(sent_at, imported_at) {direction}, id {direction}
            LIMIT $6
            "#,
        );
        let rows = sqlx::query_as::<_, MailMessageRow>(&sql)
            .bind(tenant_id)
            .bind(owner_id)
            .bind(search)
            .bind(cursor_at)
            .bind(cursor_id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(MailMessageRow::into_domain).collect())
    }

    pub async fn list_mail_drafts(
        &self,
        tenant_id: Uuid,
        owner_id: Uuid,
        account_id: Uuid,
        limit: i64,
    ) -> Result<Vec<MailMessage>> {
        let rows = sqlx::query_as::<_, MailMessageRow>(
            r#"
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, source_folder, source_uid, source_uidvalidity,
                message_id, in_reply_to, reference_ids, subject, from_address, from_name,
                to_addresses, cc_addresses, bcc_addresses, sent_at, imported_at, imported_by,
                visibility, folder_id, object_key, blob_key, blob_sha256, size_bytes, has_attachments,
                archive_job_id, deleted_at, created_at, updated_at
            FROM mail_messages
            WHERE tenant_id = $1 AND owner_id = $2 AND account_id = $3
              AND source_mode = 'draft' AND deleted_at IS NULL
            ORDER BY imported_at DESC, id DESC
            LIMIT $4
            "#,
        )
        .bind(tenant_id)
        .bind(owner_id)
        .bind(account_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(MailMessageRow::into_domain).collect())
    }

    /// Find a Mail link by ID, scoped to tenant.
    pub async fn find_mail_link_by_id(
        &self,
        link_id: MailLinkId,
        tenant_id: Uuid,
    ) -> Result<Option<MailLink>> {
        let row = sqlx::query_as!(
            MailLinkRow,
            r#"
            SELECT
                id, tenant_id, message_id, target_type, target_id, created_by, created_at, deleted_at
            FROM mail_links
            WHERE id = $1 AND tenant_id = $2
            "#,
            link_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailLinkRow::into_domain))
    }

    /// Find an active Mail link for a given message and target, scoped to tenant.
    pub async fn find_active_mail_link(
        &self,
        message_id: MailMessageId,
        target_type: impl Into<String>,
        target_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<MailLink>> {
        let target_type = target_type.into();
        let row = sqlx::query_as!(
            MailLinkRow,
            r#"
            SELECT
                id, tenant_id, message_id, target_type, target_id, created_by, created_at, deleted_at
            FROM mail_links
            WHERE message_id = $1 AND target_type = $2 AND target_id = $3
              AND tenant_id = $4 AND deleted_at IS NULL
            "#,
            message_id,
            target_type,
            target_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailLinkRow::into_domain))
    }

    /// Create a new mail account inside an existing transaction.
    pub async fn create_mail_account_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        account: &MailAccount,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO mail_accounts (
                id, tenant_id, owner_id, name, host, port, username, password_enc,
                tls_mode, is_enabled, last_error, last_connected_at, deleted_at,
                created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            "#,
            account.id,
            account.tenant_id,
            account.owner_id,
            account.name,
            account.host,
            account.port,
            account.username,
            account.password_enc,
            account.tls_mode,
            account.is_enabled,
            account.last_error.as_deref(),
            account.last_connected_at,
            account.deleted_at,
            account.created_at,
            account.updated_at,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Create a new mail account.
    pub async fn create_mail_account(&self, account: &MailAccount) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.create_mail_account_in_tx(&mut tx, account).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Find a mail account by ID, scoped to the owning user.
    pub async fn get_mail_account(
        &self,
        id: MailAccountId,
        owner_id: UserId,
    ) -> Result<Option<MailAccount>> {
        let row = sqlx::query_as!(
            MailAccountRow,
            r#"
            SELECT
                id, tenant_id, owner_id, name, host, port, username, password_enc,
                tls_mode, is_enabled, last_error, last_connected_at, deleted_at,
                created_at, updated_at
            FROM mail_accounts
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailAccountRow::into_domain))
    }

    /// List active mail accounts for a user, ordered by creation time (newest first).
    pub async fn list_mail_accounts_by_owner(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
    ) -> Result<Vec<MailAccount>> {
        let rows = sqlx::query_as!(
            MailAccountRow,
            r#"
            SELECT
                id, tenant_id, owner_id, name, host, port, username, password_enc,
                tls_mode, is_enabled, last_error, last_connected_at, deleted_at,
                created_at, updated_at
            FROM mail_accounts
            WHERE tenant_id = $1 AND owner_id = $2 AND deleted_at IS NULL
            ORDER BY created_at DESC
            "#,
            tenant_id,
            owner_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(MailAccountRow::into_domain).collect())
    }

    /// Update a mail account's connection details, enabled state, and
    /// connection status fields.
    pub async fn update_mail_account(&self, account: &MailAccount) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE mail_accounts
            SET
                name = $3,
                host = $4,
                port = $5,
                username = $6,
                password_enc = $7,
                tls_mode = $8,
                is_enabled = $9,
                last_error = $10,
                last_connected_at = $11,
                updated_at = NOW()
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            account.id,
            account.owner_id,
            account.name,
            account.host,
            account.port,
            account.username,
            account.password_enc,
            account.tls_mode,
            account.is_enabled,
            account.last_error,
            account.last_connected_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Soft-delete a mail account inside an existing transaction and return
    /// whether a row was updated.
    ///
    /// Any pending or running import jobs belonging to the account are
    /// cancelled as part of the same transaction.
    pub async fn soft_delete_mail_account_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        id: MailAccountId,
        owner_id: UserId,
    ) -> Result<bool> {
        sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = 'cancelled', updated_at = NOW()
            WHERE account_id = $1
              AND owner_id = $2
              AND status IN ('pending', 'running')
              AND deleted_at IS NULL
            "#,
            id,
            owner_id
        )
        .execute(&mut **tx)
        .await?;

        let result = sqlx::query!(
            r#"
            UPDATE mail_accounts
            SET deleted_at = NOW()
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id
        )
        .execute(&mut **tx)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Soft-delete a mail account and return whether a row was updated.
    ///
    /// Any pending or running import jobs belonging to the account are
    /// cancelled as part of the same transaction.
    pub async fn soft_delete_mail_account(
        &self,
        id: MailAccountId,
        owner_id: UserId,
    ) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let updated = self
            .soft_delete_mail_account_in_tx(&mut tx, id, owner_id)
            .await?;
        tx.commit().await?;
        Ok(updated)
    }

    /// Create mail SMTP settings.
    pub async fn create_mail_smtp_settings(&self, settings: &MailSmtpSettings) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO mail_smtp_settings (
                id, tenant_id, owner_id, mail_account_id, host, port, username, password_enc,
                tls_mode, from_address, from_name, reply_to, sent_folder, is_enabled,
                created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
            "#,
            settings.id,
            settings.tenant_id,
            settings.owner_id,
            settings.mail_account_id,
            settings.host,
            settings.port,
            settings.username,
            settings.password_enc,
            settings.tls_mode,
            settings.from_address,
            settings.from_name.as_deref(),
            settings.reply_to.as_deref(),
            settings.sent_folder.as_deref(),
            settings.is_enabled,
            settings.created_at,
            settings.updated_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Update mail SMTP settings.
    pub async fn update_mail_smtp_settings(&self, settings: &MailSmtpSettings) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE mail_smtp_settings
            SET
                host = $3,
                port = $4,
                username = $5,
                password_enc = $6,
                tls_mode = $7,
                from_address = $8,
                from_name = $9,
                reply_to = $10,
                sent_folder = $11,
                is_enabled = $12,
                updated_at = NOW()
            WHERE mail_account_id = $1 AND owner_id = $2
            "#,
            settings.mail_account_id,
            settings.owner_id,
            settings.host,
            settings.port,
            settings.username,
            settings.password_enc,
            settings.tls_mode,
            settings.from_address,
            settings.from_name.as_deref(),
            settings.reply_to.as_deref(),
            settings.sent_folder.as_deref(),
            settings.is_enabled,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Find SMTP settings by mail account ID, scoped to the owning user.
    pub async fn get_mail_smtp_settings(
        &self,
        mail_account_id: MailAccountId,
        owner_id: UserId,
    ) -> Result<Option<MailSmtpSettings>> {
        let row = sqlx::query_as!(
            MailSmtpSettingsRow,
            r#"
            SELECT
                id, tenant_id, owner_id, mail_account_id, host, port, username, password_enc,
                tls_mode, from_address, from_name, reply_to, sent_folder, is_enabled,
                created_at, updated_at
            FROM mail_smtp_settings
            WHERE mail_account_id = $1 AND owner_id = $2
            "#,
            mail_account_id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailSmtpSettingsRow::into_domain))
    }

    /// Delete/disable SMTP settings.
    pub async fn delete_mail_smtp_settings(
        &self,
        mail_account_id: MailAccountId,
        owner_id: UserId,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            DELETE FROM mail_smtp_settings
            WHERE mail_account_id = $1 AND owner_id = $2
            "#,
            mail_account_id,
            owner_id
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Create a new mail import job inside an existing transaction.
    pub async fn create_mail_import_job_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        job: &MailImportJob,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO mail_import_jobs (
                id, tenant_id, owner_id, account_id, source_mode, folder_name,
                selected_uids, source_uidvalidity, archive_since, archive_before,
                last_uid_validity, last_imported_uid, retention_days, retry_count, max_retries,
                status, total_messages, processed_messages, failed_messages, last_error,
                started_at, completed_at, deleted_at, created_at, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                $16, $17, $18, $19, $20, $21, $22, $23, $24, $25
            )
            "#,
            job.id,
            job.tenant_id,
            job.owner_id,
            job.account_id,
            job.source_mode,
            job.folder_name,
            job.selected_uids.as_deref(),
            job.source_uidvalidity,
            job.archive_since,
            job.archive_before,
            job.last_uid_validity,
            job.last_imported_uid,
            job.retention_days,
            job.retry_count,
            job.max_retries,
            job.status,
            job.total_messages,
            job.processed_messages,
            job.failed_messages,
            job.last_error.as_deref(),
            job.started_at,
            job.completed_at,
            job.deleted_at,
            job.created_at,
            job.updated_at,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Create a new mail import job.
    pub async fn create_mail_import_job(&self, job: &MailImportJob) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.create_mail_import_job_in_tx(&mut tx, job).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Find a mail import job by ID, scoped to the owning user.
    pub async fn get_mail_import_job(
        &self,
        id: MailImportJobId,
        owner_id: UserId,
    ) -> Result<Option<MailImportJob>> {
        let row = sqlx::query_as!(
            MailImportJobRow,
            r#"
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, folder_name,
                selected_uids AS "selected_uids: _",
                source_uidvalidity,
                archive_since, archive_before, last_uid_validity, last_imported_uid,
                retention_days, retry_count, max_retries,
                status, total_messages, processed_messages, failed_messages,
                last_error, started_at, completed_at, deleted_at, created_at, updated_at
            FROM mail_import_jobs
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(MailImportJobRow::into_domain))
    }

    /// Return the current status string of a mail import job, if it exists.
    pub async fn get_mail_import_job_status(
        &self,
        id: MailImportJobId,
        owner_id: UserId,
    ) -> Result<Option<String>> {
        let row = sqlx::query_scalar!(
            r#"
            SELECT status
            FROM mail_import_jobs
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// List active mail import jobs for a user, optionally filtered by account.
    pub async fn list_mail_import_jobs_by_owner(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        account_id: Option<MailAccountId>,
    ) -> Result<Vec<MailImportJob>> {
        if let Some(account_id) = account_id {
            let rows = sqlx::query_as!(
                MailImportJobRow,
                r#"
                SELECT
                    id, tenant_id, owner_id, account_id, source_mode, folder_name,
                    selected_uids AS "selected_uids: _",
                    source_uidvalidity,
                    archive_since, archive_before, last_uid_validity, last_imported_uid,
                    retention_days, retry_count, max_retries,
                    status, total_messages, processed_messages, failed_messages,
                    last_error, started_at, completed_at, deleted_at, created_at, updated_at
                FROM mail_import_jobs
                WHERE tenant_id = $1 AND owner_id = $2 AND account_id = $3
                  AND source_mode = 'imap_selected' AND deleted_at IS NULL
                ORDER BY created_at DESC
                LIMIT 50
                "#,
                tenant_id,
                owner_id,
                account_id
            )
            .fetch_all(&self.pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(MailImportJobRow::into_domain)
                .collect())
        } else {
            let rows = sqlx::query_as!(
                MailImportJobRow,
                r#"
                SELECT
                    id, tenant_id, owner_id, account_id, source_mode, folder_name,
                    selected_uids AS "selected_uids: _",
                    source_uidvalidity,
                    archive_since, archive_before, last_uid_validity, last_imported_uid,
                    retention_days, retry_count, max_retries,
                    status, total_messages, processed_messages, failed_messages,
                    last_error, started_at, completed_at, deleted_at, created_at, updated_at
                FROM mail_import_jobs
                WHERE tenant_id = $1 AND owner_id = $2
                  AND source_mode = 'imap_selected' AND deleted_at IS NULL
                ORDER BY created_at DESC
                LIMIT 50
                "#,
                tenant_id,
                owner_id
            )
            .fetch_all(&self.pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(MailImportJobRow::into_domain)
                .collect())
        }
    }

    /// List active IMAP archive jobs for a user, filtered by account.
    pub async fn list_mail_archive_jobs_by_owner(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        account_id: MailAccountId,
    ) -> Result<Vec<MailImportJob>> {
        let rows = sqlx::query_as!(
            MailImportJobRow,
            r#"
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, folder_name,
                selected_uids AS "selected_uids: _",
                source_uidvalidity,
                archive_since, archive_before, last_uid_validity, last_imported_uid,
                retention_days, retry_count, max_retries,
                status, total_messages, processed_messages, failed_messages,
                last_error, started_at, completed_at, deleted_at, created_at, updated_at
            FROM mail_import_jobs
            WHERE tenant_id = $1 AND owner_id = $2 AND account_id = $3
              AND source_mode = 'imap_archive'
              AND deleted_at IS NULL
            ORDER BY created_at DESC
            "#,
            tenant_id,
            owner_id,
            account_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(MailImportJobRow::into_domain)
            .collect())
    }

    /// Atomically claim the oldest pending mail import job for processing.
    ///
    /// Only claims jobs whose associated mail account is enabled, whose tenant
    /// has the mail module enabled, and whose job has not been soft-deleted.
    /// The SELECT, UPDATE, and RETURN are performed in a single CTE statement
    /// so the row transitions to `running` before the lock is released.
    pub async fn claim_next_pending_mail_import_job(&self) -> Result<Option<MailImportJob>> {
        let job = sqlx::query_as::<_, MailImportJobRow>(
            r#"
            WITH target AS (
                SELECT j.id
                FROM mail_import_jobs j
                JOIN mail_accounts a ON a.id = j.account_id
                JOIN application_enablements e
                  ON e.tenant_id = j.tenant_id
                 AND e.workspace_id = j.tenant_id
                 AND e.application_id = 'io.elembra.mail'
                WHERE j.status = 'pending'
                  AND j.deleted_at IS NULL
                  AND a.deleted_at IS NULL
                  AND a.is_enabled = true
                  AND e.enabled = true
                  AND (
                      j.source_mode != 'imap_archive'
                      OR j.completed_at IS NULL
                      OR j.completed_at <= NOW() - interval '1 minute'
                  )
                  AND (
                      j.source_mode != 'imap_archive'
                      OR (
                          j.retry_count < j.max_retries
                          AND (
                              j.retry_count = 0
                              OR j.updated_at <= NOW() - (interval '1 second' * POWER(2, j.retry_count))
                          )
                      )
                  )
                ORDER BY j.created_at ASC
                FOR UPDATE OF j SKIP LOCKED
                LIMIT 1
            ),
            updated AS (
                UPDATE mail_import_jobs
                SET status = 'running', started_at = NOW(), updated_at = NOW()
                FROM target
                WHERE mail_import_jobs.id = target.id
                RETURNING mail_import_jobs.*
            )
            SELECT
                id, tenant_id, owner_id, account_id, source_mode, folder_name,
                selected_uids AS "selected_uids: _",
                source_uidvalidity,
                archive_since, archive_before, last_uid_validity, last_imported_uid,
                retention_days, retry_count, max_retries,
                status, total_messages, processed_messages, failed_messages,
                last_error, started_at, completed_at, deleted_at, created_at, updated_at
            FROM updated
            "#,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(job.map(MailImportJobRow::into_domain))
    }

    /// Update the progress counters for a mail import job.
    pub async fn update_mail_import_job_progress(
        &self,
        id: MailImportJobId,
        processed: i32,
        failed: i32,
        last_error: Option<&str>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET
                processed_messages = $2,
                failed_messages = $3,
                last_error = $4,
                updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL
            "#,
            id,
            processed,
            failed,
            last_error
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Update the total number of messages an IMAP archive job expects to
    /// process, based on the UID list fetched from the server.
    pub async fn update_mail_archive_job_total(
        &self,
        id: MailImportJobId,
        total_messages: i32,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET total_messages = $1,
                updated_at = NOW()
            WHERE id = $2 AND deleted_at IS NULL
            "#,
            total_messages,
            id
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Update the progress counters and UID watermark for an IMAP archive job.
    pub async fn update_mail_archive_job_progress(
        &self,
        id: MailImportJobId,
        processed: i32,
        failed: i32,
        last_uid_validity: Option<i64>,
        last_imported_uid: Option<i64>,
        last_error: Option<&str>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET processed_messages = $1,
                failed_messages = $2,
                last_uid_validity = $3,
                last_imported_uid = $4,
                last_error = $5,
                updated_at = NOW()
            WHERE id = $6 AND deleted_at IS NULL
            "#,
            processed,
            failed,
            last_uid_validity,
            last_imported_uid,
            last_error,
            id
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Soft-delete a mail import job, but only if it is an `imap_archive` job.
    ///
    /// Also sets the status to `cancelled` atomically so a worker that is
    /// already inside the scan sees the cancellation and exits cleanly instead
    /// of getting stuck in `running` against a deleted row.
    ///
    /// Returns `true` if a row was updated.
    pub async fn soft_delete_mail_archive_job(
        &self,
        id: MailImportJobId,
        owner_id: UserId,
    ) -> Result<bool> {
        let rows = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET deleted_at = NOW(),
                status = 'cancelled',
                updated_at = NOW()
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
              AND source_mode = 'imap_archive'
            "#,
            id,
            owner_id
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(rows > 0)
    }

    /// Soft-delete archived mail messages and their visible artifacts that exceed the configured retention period.
    ///
    /// Returns the number of rows soft-deleted.
    pub async fn apply_archive_retention(
        &self,
        owner_id: UserId,
        account_id: MailAccountId,
        folder_name: &str,
        archive_job_id: MailImportJobId,
        retention_days: i32,
    ) -> Result<u64> {
        if retention_days <= 0 {
            return Err(anyhow::anyhow!("retention_days must be positive"));
        }
        let mut tx = self.pool.begin().await?;
        let target_filter = r#"
            owner_id = $1
              AND account_id = $2
              AND source_folder = $3
              AND archive_job_id = $4
              AND source_mode = 'imap_archive'
              AND imported_at < NOW() - (interval '1 day' * $5)
              AND deleted_at IS NULL
              AND EXISTS (
                  SELECT 1 FROM mail_import_jobs j
                  WHERE j.id = archive_job_id
                    AND j.deleted_at IS NULL
                    AND j.status = 'running'
              )
        "#;

        sqlx::query(&format!(
            r#"
            UPDATE files
            SET deleted_at = COALESCE(deleted_at, NOW()), starred_at = NULL
            WHERE owner_id = $1
              AND parent_folder_id IN (
                  SELECT folder_id FROM mail_messages
                  WHERE {target_filter} AND folder_id IS NOT NULL
              )
              AND deleted_at IS NULL
            "#
        ))
        .bind(owner_id)
        .bind(account_id)
        .bind(folder_name)
        .bind(archive_job_id)
        .bind(retention_days as f64)
        .execute(&mut *tx)
        .await?;

        sqlx::query(&format!(
            r#"
            UPDATE folders
            SET deleted_at = COALESCE(deleted_at, NOW()), starred_at = NULL
            WHERE owner_id = $1
              AND id IN (
                  SELECT folder_id FROM mail_messages
                  WHERE {target_filter} AND folder_id IS NOT NULL
              )
              AND deleted_at IS NULL
            "#
        ))
        .bind(owner_id)
        .bind(account_id)
        .bind(folder_name)
        .bind(archive_job_id)
        .bind(retention_days as f64)
        .execute(&mut *tx)
        .await?;

        // Remove internal message parts/attachments before soft-deleting the
        // parent rows. These tables do not have a deleted_at column, so they
        // are hard-deleted as part of retention; the visible artifacts above
        // are soft-deleted to match the rest of the trash semantics.
        sqlx::query(&format!(
            r#"
            DELETE FROM mail_message_parts
            WHERE message_id IN (
                SELECT id FROM mail_messages
                WHERE {target_filter}
            )
            "#
        ))
        .bind(owner_id)
        .bind(account_id)
        .bind(folder_name)
        .bind(archive_job_id)
        .bind(retention_days as f64)
        .execute(&mut *tx)
        .await?;

        sqlx::query(&format!(
            r#"
            DELETE FROM mail_attachments
            WHERE message_id IN (
                SELECT id FROM mail_messages
                WHERE {target_filter}
            )
            "#
        ))
        .bind(owner_id)
        .bind(account_id)
        .bind(folder_name)
        .bind(archive_job_id)
        .bind(retention_days as f64)
        .execute(&mut *tx)
        .await?;

        let rows = sqlx::query(&format!(
            r#"
            UPDATE mail_messages
            SET deleted_at = NOW(), updated_at = NOW()
            WHERE {target_filter}
            "#
        ))
        .bind(owner_id)
        .bind(account_id)
        .bind(folder_name)
        .bind(archive_job_id)
        .bind(retention_days as f64)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(rows)
    }

    /// Atomically update a mail import job's status, but only if its current
    /// status is one of `allowed_from`.
    ///
    /// Returns `true` if a row was updated.
    pub async fn update_mail_import_job_status(
        &self,
        id: MailImportJobId,
        status: &str,
        allowed_from: &[&str],
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = $2, updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL AND status = ANY($3)
            "#,
            id,
            status,
            allowed_from as &[&str],
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Mark a pending or already-running mail import job as running and record
    /// its start time.
    ///
    /// Returns `true` if the job was in the `pending` or `running` state and
    /// updated, `false` if it was already in a terminal state (e.g. cancelled).
    pub async fn mark_mail_import_job_running(&self, id: MailImportJobId) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = 'running', started_at = NOW(), updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL AND status IN ('pending', 'running')
            "#,
            id
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Reset mail import jobs stuck in the `running` state back to `pending`.
    ///
    /// Uses `updated_at` as a heartbeat: [`update_mail_import_job_progress`]
    /// refreshes it after each UID, so a live worker is not reset.
    pub async fn reset_stale_running_mail_import_jobs(
        &self,
        stale_threshold: Duration,
        exclude_ids: &[MailImportJobId],
    ) -> Result<u64> {
        let seconds = stale_threshold.as_secs_f64();
        let result = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = 'pending', started_at = NULL, last_error = 'stale running job reset by worker', updated_at = NOW()
            WHERE status = 'running'
              AND deleted_at IS NULL
              AND updated_at < NOW() - interval '1 second' * $1
              AND id != ALL($2)
            "#,
            seconds,
            exclude_ids as &[MailImportJobId],
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Mark a running mail import job as completed.
    ///
    /// Returns `true` if the job was in the `running` state and updated,
    /// `false` if it was already in a terminal state (e.g. cancelled).
    pub async fn mark_mail_import_job_completed(&self, id: MailImportJobId) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = 'completed', completed_at = NOW(), updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL AND status = 'running'
            "#,
            id
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Finish an archive scan and schedule the recurring job for another scan.
    pub async fn requeue_mail_archive_job(&self, id: MailImportJobId) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = 'pending',
                retry_count = 0,
                last_error = NULL,
                completed_at = NOW(),
                updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL
              AND source_mode = 'imap_archive' AND status = 'running'
            "#,
            id
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Mark a running mail import job as failed.
    ///
    /// Returns `true` if the job was in the `running` state and updated,
    /// `false` if it was already in a terminal state (e.g. cancelled).
    pub async fn mark_mail_import_job_failed(
        &self,
        id: MailImportJobId,
        error: &str,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = 'failed',
                last_error = $2,
                completed_at = NOW(),
                updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL AND status = 'running'
            "#,
            id,
            error
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Mark a running IMAP archive job as failed, with retry/backoff semantics.
    ///
    /// `max_retries` is interpreted as the maximum total number of attempts,
    /// including the initial attempt. This method transitions the job to
    /// `failed` once `retry_count + 1 >= max_retries`; otherwise it returns the
    /// job to `pending` with `started_at` cleared so it can be claimed again
    /// after the backoff delay. Once retries are exhausted, `completed_at` is
    /// recorded.
    ///
    /// Returns the new job status if the job was in the `running` state and
    /// updated.
    pub async fn mark_archive_job_failed_with_retry(
        &self,
        id: MailImportJobId,
        error: &str,
    ) -> Result<Option<String>> {
        let row = sqlx::query!(
            r#"
            UPDATE mail_import_jobs
            SET status = CASE
                    WHEN retry_count + 1 >= max_retries THEN 'failed'
                    ELSE 'pending'
                 END,
                last_error = $2,
                retry_count = retry_count + 1,
                started_at = CASE
                    WHEN retry_count + 1 >= max_retries THEN started_at
                    ELSE NULL
                 END,
                completed_at = CASE
                    WHEN retry_count + 1 >= max_retries THEN NOW()
                    ELSE NULL
                 END,
                updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL AND source_mode = 'imap_archive' AND status = 'running'
            RETURNING status
            "#,
            id,
            error
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| r.status))
    }

    fn parse_replication_state(value: &str) -> Result<ReplicationState> {
        value.parse().map_err(|error: String| {
            anyhow::anyhow!("invalid replication state `{value}`: {error}")
        })
    }

    fn parse_replication_job_status(value: &str) -> Result<ReplicationJobStatus> {
        value.parse().map_err(|error: String| {
            anyhow::anyhow!("invalid replication job status `{value}`: {error}")
        })
    }

    /// Create a new user in the projection table
    pub async fn create_user(&self, user: &User) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota, theme, created_at, updated_at, name, surname, avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, dashboard_config)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
            "#,
            user.id,
            user.username,
            user.email,
            user.password_hash,
            user.display_name,
            user.is_admin,
            user.storage_quota,
            user.theme.to_string(),
            user.created_at,
            user.updated_at,
            user.name.as_deref(),
            user.surname.as_deref(),
            user.avatar_path.as_deref(),
            user.email_sharing_enabled,
            user.trash_retention_days,
            user.tenant_id,
            serde_json::to_value(&user.dashboard_config).unwrap(),
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Create a new opaque browser session.
    pub async fn create_user_session(&self, session: &UserSession) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO user_sessions (
                id,
                user_id,
                session_token_hash,
                expires_at,
                created_at,
                last_seen_at,
                user_agent,
                ip_address,
                tenant_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            "#,
            session.id,
            session.user_id,
            session.session_token_hash,
            session.expires_at,
            session.created_at,
            session.last_seen_at,
            session.user_agent.as_deref(),
            session.ip_address.as_deref(),
            session.tenant_id,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Find a browser session by hashed token.
    pub async fn find_user_session_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<UserSession>> {
        let row = sqlx::query!(
            r#"
            SELECT
                id,
                user_id,
                session_token_hash,
                expires_at,
                created_at,
                last_seen_at,
                user_agent,
                ip_address,
                tenant_id
            FROM user_sessions
            WHERE session_token_hash = $1
            "#,
            token_hash
        )
        .fetch_optional(&self.pool)
        .await?;

        if let Some(row) = row {
            Ok(Some(UserSession {
                id: row.id,
                user_id: row.user_id,
                session_token_hash: row.session_token_hash,
                expires_at: row.expires_at,
                created_at: row.created_at,
                last_seen_at: row.last_seen_at,
                user_agent: row.user_agent,
                ip_address: row.ip_address,
                tenant_id: row.tenant_id,
            }))
        } else {
            Ok(None)
        }
    }

    /// Touch session activity for active browser sessions.
    pub async fn touch_user_session(&self, session_id: Uuid) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE user_sessions
            SET last_seen_at = NOW()
            WHERE id = $1
            "#,
            session_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Delete a browser session by hashed token.
    pub async fn delete_user_session_by_token_hash(&self, token_hash: &str) -> Result<()> {
        sqlx::query!(
            "DELETE FROM user_sessions WHERE session_token_hash = $1",
            token_hash
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// List stored browser sessions for a user, including expired sessions.
    pub async fn list_user_sessions(&self, user_id: Uuid) -> Result<Vec<UserSession>> {
        let rows = sqlx::query!(
            r#"
            SELECT
                id,
                user_id,
                session_token_hash,
                expires_at,
                created_at,
                last_seen_at,
                user_agent,
                ip_address,
                tenant_id
            FROM user_sessions
            WHERE user_id = $1
            ORDER BY last_seen_at DESC
            "#,
            user_id
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|row| {
                Ok(UserSession {
                    id: row.id,
                    user_id: row.user_id,
                    session_token_hash: row.session_token_hash,
                    expires_at: row.expires_at,
                    created_at: row.created_at,
                    last_seen_at: row.last_seen_at,
                    user_agent: row.user_agent,
                    ip_address: row.ip_address.map(|ip| ip.to_string()),
                    tenant_id: row.tenant_id,
                })
            })
            .collect()
    }

    /// Delete a browser session by session id, scoped to the owning user.
    pub async fn delete_user_session_by_id(&self, user_id: Uuid, session_id: Uuid) -> Result<()> {
        sqlx::query!(
            "DELETE FROM user_sessions WHERE user_id = $1 AND id = $2",
            user_id,
            session_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Create a security event entry for a user account.
    pub async fn create_user_security_event(
        &self,
        event: UserSecurityEventRecord<'_>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO user_security_events (
                id,
                user_id,
                event_type,
                description,
                ip_address,
                user_agent,
                session_id,
                occurred_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, NOW())
            "#,
            Uuid::new_v4(),
            event.user_id,
            event.event_type,
            event.description,
            event.ip_address,
            event.user_agent,
            event.session_id,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// List recent security events for a user account.
    pub async fn list_user_security_events(
        &self,
        user_id: Uuid,
        limit: i64,
    ) -> Result<Vec<UserSecurityEvent>> {
        let rows = sqlx::query!(
            r#"
            SELECT
                id,
                event_type,
                description,
                ip_address,
                user_agent,
                session_id,
                occurred_at
            FROM user_security_events
            WHERE user_id = $1
            ORDER BY occurred_at DESC
            LIMIT $2
            "#,
            user_id,
            limit
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|row| {
                Ok(UserSecurityEvent {
                    id: row.id,
                    event_type: row.event_type,
                    description: row.description,
                    ip_address: row.ip_address,
                    user_agent: row.user_agent,
                    session_id: row.session_id,
                    occurred_at: row.occurred_at,
                })
            })
            .collect()
    }

    /// Persist a short-lived OIDC login state.
    pub async fn create_oidc_login_state(&self, login_state: &OidcLoginState) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO oidc_login_states (
                state,
                pkce_verifier,
                nonce,
                redirect_to,
                expires_at,
                created_at
            )
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
            login_state.state,
            login_state.pkce_verifier,
            login_state.nonce,
            login_state.redirect_to,
            login_state.expires_at,
            login_state.created_at,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Load an OIDC login state by the opaque state token.
    pub async fn find_oidc_login_state(&self, state: &str) -> Result<Option<OidcLoginState>> {
        let row = sqlx::query!(
            r#"
            SELECT
                state,
                pkce_verifier,
                nonce,
                redirect_to,
                expires_at,
                created_at
            FROM oidc_login_states
            WHERE state = $1
            "#,
            state
        )
        .fetch_optional(&self.pool)
        .await?;

        if let Some(row) = row {
            Ok(Some(OidcLoginState {
                state: row.state,
                pkce_verifier: row.pkce_verifier,
                nonce: row.nonce,
                redirect_to: row.redirect_to,
                expires_at: row.expires_at,
                created_at: row.created_at,
            }))
        } else {
            Ok(None)
        }
    }

    /// Delete a consumed or expired OIDC login state.
    pub async fn delete_oidc_login_state(&self, state: &str) -> Result<()> {
        sqlx::query!("DELETE FROM oidc_login_states WHERE state = $1", state)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    /// Find user by email using the same case-insensitive semantics as the
    /// tenant-scoped email uniqueness index.
    ///
    /// This lookup is intentionally unscoped for legacy password-login
    /// fallback only. Callers must reject ambiguous cross-tenant matches before
    /// authenticating the returned user.
    pub async fn find_user_by_email(&self, email: &str) -> Result<Option<User>> {
        let user = sqlx::query_as::<_, UserRow>(
            r#"SELECT id, username, email, password_hash, display_name, is_admin, storage_quota, theme, created_at, updated_at, disabled_at, name, surname, avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, dashboard_config FROM users WHERE LOWER(email) = LOWER($1) LIMIT 1"#,
        )
        .bind(email)
        .fetch_optional(&self.pool)
        .await?;
        Ok(user.map(UserRow::into_domain).transpose()?)
    }

    /// Count users matching the given email using case-insensitive semantics.
    pub async fn count_users_by_email(&self, email: &str) -> Result<i64> {
        let count = sqlx::query_scalar::<_, i64>(
            r#"SELECT COUNT(*) FROM users WHERE LOWER(email) = LOWER($1)"#,
        )
        .bind(email)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    /// Find user by email scoped to a tenant (case-insensitive).
    pub async fn find_user_by_email_and_tenant(
        &self,
        email: &str,
        tenant_id: Uuid,
    ) -> Result<Option<User>> {
        let user = sqlx::query_as!(
            UserRow,
            r#"
            SELECT id, username, email, password_hash, display_name, is_admin, storage_quota, theme as "theme: _", created_at, updated_at, disabled_at, name, surname, avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, dashboard_config as "dashboard_config: _"
            FROM users
            WHERE LOWER(email) = LOWER($1) AND tenant_id = $2
            "#,
            email,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(user.map(UserRow::into_domain).transpose()?)
    }

    /// Find user by username.
    pub async fn find_user_by_username(&self, username: &str) -> Result<Option<User>> {
        let user = sqlx::query_as!(
            UserRow,
            r#"SELECT id, username, email, password_hash, display_name, is_admin, storage_quota, theme as "theme: _", created_at, updated_at, disabled_at, name, surname, avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, dashboard_config as "dashboard_config: _" FROM users WHERE username = $1"#,
            username
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(user.map(UserRow::into_domain).transpose()?)
    }

    /// Find user by ID
    pub async fn find_user_by_id(&self, id: Uuid) -> Result<Option<User>> {
        let user = sqlx::query_as!(
            UserRow,
            r#"SELECT id, username, email, password_hash, display_name, is_admin, storage_quota, theme as "theme: _", created_at, updated_at, disabled_at, name, surname, avatar_path, email_sharing_enabled, trash_retention_days, tenant_id, dashboard_config as "dashboard_config: _" FROM users WHERE id = $1"#,
            id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(user.map(UserRow::into_domain).transpose()?)
    }

    /// Update a user's password hash and bump the updated timestamp.
    pub async fn update_user_password_hash(&self, id: Uuid, password_hash: &str) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE users
            SET password_hash = $2, updated_at = NOW()
            WHERE id = $1
            "#,
            id,
            password_hash
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Reset credentials only when there is exactly one enabled administrator.
    ///
    /// This is for offline operator recovery when no authenticated administrator
    /// remains available. The operation is atomic and revokes existing sessions
    /// and device tokens along with changing the password.
    pub async fn recover_sole_enabled_admin_password_hash(
        &self,
        password_hash: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        let admin_ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM users WHERE is_admin = TRUE AND disabled_at IS NULL FOR UPDATE",
        )
        .fetch_all(&mut *tx)
        .await?;
        let admin_id = require_sole_enabled_admin(&admin_ids)?;
        let updated = sqlx::query(
            "UPDATE users SET password_hash = $2, credential_version = credential_version + 1, updated_at = NOW() WHERE id = $1 AND is_admin = TRUE AND disabled_at IS NULL",
        )
        .bind(admin_id)
        .bind(password_hash)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() != 1 {
            anyhow::bail!("admin recovery target changed; no changes made");
        }
        sqlx::query("DELETE FROM user_sessions WHERE user_id = $1")
            .bind(admin_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE device_tokens SET revoked_at = NOW() WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(admin_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Check if any users exist (for admin bootstrapping)
    pub async fn has_users(&self) -> Result<bool> {
        let count = sqlx::query_scalar!("SELECT COUNT(*) as \"count!\" FROM users")
            .fetch_one(&self.pool)
            .await?;

        Ok(count > 0)
    }

    /// Update user's theme preference
    pub async fn update_user_theme(&self, user_id: Uuid, theme: &str) -> Result<()> {
        sqlx::query!(
            r#"UPDATE users SET theme = $1, updated_at = NOW() WHERE id = $2"#,
            theme,
            user_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Update user profile fields
    pub async fn update_user_profile(
        &self,
        user_id: Uuid,
        name: Option<&str>,
        surname: Option<&str>,
        display_name: Option<&str>,
        email_sharing_enabled: Option<bool>,
        theme: Option<String>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE users SET
                name = COALESCE($1, name),
                surname = COALESCE($2, surname),
                display_name = COALESCE($3, display_name),
                email_sharing_enabled = COALESCE($4, email_sharing_enabled),
                theme = COALESCE($5, theme),
                updated_at = NOW()
            WHERE id = $6
            "#,
            name,
            surname,
            display_name,
            email_sharing_enabled,
            theme,
            user_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Update user's trash retention setting.
    pub async fn update_user_trash_retention(
        &self,
        user_id: Uuid,
        days: Option<i32>,
    ) -> Result<()> {
        sqlx::query!(
            r#"UPDATE users SET trash_retention_days = $1, updated_at = NOW() WHERE id = $2"#,
            days,
            user_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Update user's avatar path
    pub async fn update_user_avatar(&self, user_id: Uuid, avatar_path: Option<&str>) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE users
            SET avatar_path = $1,
                updated_at = NOW()
            WHERE id = $2
            "#,
            avatar_path,
            user_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Update user's dashboard configuration
    pub async fn update_user_dashboard_config(
        &self,
        user_id: Uuid,
        config: &rustshare_core::domain::DashboardConfig,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE users
            SET dashboard_config = $1,
                updated_at = NOW()
            WHERE id = $2
            "#,
            serde_json::to_value(config).unwrap(),
            user_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// List all users that have trash auto-clean enabled (trash_retention_days IS NOT NULL).
    pub async fn list_users_with_trash_retention(&self) -> Result<Vec<(Uuid, Uuid, i32)>> {
        let rows = sqlx::query!(
            r#"SELECT id, tenant_id, trash_retention_days as "trash_retention_days!" FROM users WHERE trash_retention_days IS NOT NULL"#
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| (r.id, r.tenant_id, r.trash_retention_days))
            .collect())
    }

    // -----------------------------------------------------------------
    // Login protection
    // -----------------------------------------------------------------

    /// Check if an IP address is currently blocked from logging in.
    pub async fn is_ip_blocked(&self, ip_address: &str) -> Result<bool> {
        Ok(sqlx::query!(
            r#"
            SELECT blocked_until
            FROM login_attempts
            WHERE ip_address = $1
            "#,
            ip_address
        )
        .fetch_optional(&self.pool)
        .await?
        .map(|r| r.blocked_until.map(|t| t > Utc::now()).unwrap_or(false))
        .unwrap_or(false))
    }

    /// Record a failed login attempt for an IP address.
    /// If failed_count reaches max_login_attempts, blocks the IP for login_block_duration_minutes.
    pub async fn record_login_failure(&self, ip_address: &str) -> Result<()> {
        let mut tx = self.pool.begin().await?;

        let config = sqlx::query!(
            r#"
            SELECT login_protection_enabled, max_login_attempts, login_block_duration_minutes
            FROM security_config
            WHERE id = 1
            "#,
        )
        .fetch_one(&mut *tx)
        .await?;

        let enabled = config.login_protection_enabled;
        if !enabled {
            tx.commit().await?;
            return Ok(());
        }

        let max_attempts = config.max_login_attempts;
        let block_duration = config.login_block_duration_minutes;

        // Check if an existing block has expired — if so, reset the count
        let existing = sqlx::query!(
            "SELECT blocked_until FROM login_attempts WHERE ip_address = $1",
            ip_address
        )
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(row) = existing {
            let blocked_until = row.blocked_until;
            if let Some(until) = blocked_until {
                if until <= Utc::now() {
                    // Block expired — reset count so user gets a fresh start
                    sqlx::query!(
                        "UPDATE login_attempts SET failed_count = 0, blocked_until = NULL WHERE ip_address = $1",
                        ip_address
                    )
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }

        let row = sqlx::query!(
            r#"
            INSERT INTO login_attempts (ip_address, failed_count, last_attempt_at)
            VALUES ($1, 1, NOW())
            ON CONFLICT (ip_address) DO UPDATE SET
                failed_count = login_attempts.failed_count + 1,
                last_attempt_at = NOW()
            RETURNING failed_count
            "#,
            ip_address
        )
        .fetch_one(&mut *tx)
        .await?;

        let failed_count = row.failed_count;

        if failed_count >= max_attempts {
            let block_until = Utc::now() + chrono::Duration::minutes(block_duration as i64);
            sqlx::query!(
                r#"
                UPDATE login_attempts
                SET blocked_until = $2
                WHERE ip_address = $1
                "#,
                ip_address,
                block_until
            )
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(())
    }

    /// Clear login attempts for an IP address after a successful login.
    pub async fn clear_login_attempts(&self, ip_address: &str) -> Result<()> {
        sqlx::query!(
            "DELETE FROM login_attempts WHERE ip_address = $1",
            ip_address
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Get the current security configuration.
    pub async fn get_security_config(&self) -> Result<Option<SecurityConfig>> {
        let row = sqlx::query!(
            r#"
            SELECT login_protection_enabled, max_login_attempts, login_block_duration_minutes, updated_at
            FROM security_config
            WHERE id = 1
            "#,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| SecurityConfig {
            login_protection_enabled: r.login_protection_enabled,
            max_login_attempts: r.max_login_attempts,
            login_block_duration_minutes: r.login_block_duration_minutes,
            updated_at: r.updated_at,
        }))
    }

    /// Update the security configuration.
    pub async fn update_security_config(
        &self,
        login_protection_enabled: Option<bool>,
        max_login_attempts: Option<i32>,
        login_block_duration_minutes: Option<i32>,
    ) -> Result<SecurityConfig> {
        let mut tx = self.pool.begin().await?;
        let config = self
            .update_security_config_in_tx(
                &mut tx,
                login_protection_enabled,
                max_login_attempts,
                login_block_duration_minutes,
            )
            .await?;
        tx.commit().await?;

        Ok(config)
    }

    /// Update the security configuration within an existing transaction.
    pub async fn update_security_config_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        login_protection_enabled: Option<bool>,
        max_login_attempts: Option<i32>,
        login_block_duration_minutes: Option<i32>,
    ) -> Result<SecurityConfig> {
        let row = sqlx::query!(
            r#"
            UPDATE security_config
            SET
                login_protection_enabled = COALESCE($1, login_protection_enabled),
                max_login_attempts = COALESCE($2, max_login_attempts),
                login_block_duration_minutes = COALESCE($3, login_block_duration_minutes),
                updated_at = NOW()
            WHERE id = 1
            RETURNING login_protection_enabled, max_login_attempts, login_block_duration_minutes, updated_at
            "#,
            login_protection_enabled,
            max_login_attempts,
            login_block_duration_minutes
        )
        .fetch_one(&mut **tx)
        .await?;

        Ok(SecurityConfig {
            login_protection_enabled: row.login_protection_enabled,
            max_login_attempts: row.max_login_attempts,
            login_block_duration_minutes: row.login_block_duration_minutes,
            updated_at: row.updated_at,
        })
    }

    /// Create a new file in the projection table inside a transaction.
    pub async fn create_file_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        file: &File,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO files (id, name, path, size, mime_type, content_hash, storage_key, owner_id, parent_folder_id, current_version, created_at, modified_at, tenant_id, starred_at, deleted_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, NULL, NULL)
            "#,
            file.id,
            &file.name,
            &file.path,
            file.size,
            &file.mime_type,
            &file.content_hash,
            file.storage_key(),
            file.owner_id,
            file.parent_folder_id,
            file.current_version,
            file.created_at,
            file.modified_at,
            file.tenant_id,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    /// Create a new file in the projection table
    pub async fn create_file(&self, file: &File) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.create_file_in_tx(&mut tx, file).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Find file by ID (owner-filtered)
    pub async fn find_file_by_id(&self, id: Uuid, owner_id: Uuid) -> Result<Option<File>> {
        let file = sqlx::query_as!(
            FileRow,
            r#"SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id FROM files WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL"#,
            id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(file.map(FileRow::into_domain))
    }

    /// Find a live file by ID within its tenant, regardless of owner.
    pub async fn find_file_by_id_for_tenant(
        &self,
        id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<File>> {
        let file = sqlx::query_as::<_, FileRow>(
            "SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id FROM files WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(tenant_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(file.map(FileRow::into_domain))
    }

    /// Find file by ID without owner check.
    ///
    /// ⚠️ WARNING: This bypasses ownership filtering. Only use for public-share
    /// endpoints or other cases where the caller has already verified access.
    pub async fn find_file_by_id_unchecked(&self, id: Uuid) -> Result<Option<File>> {
        let file = sqlx::query_as!(
            FileRow,
            r#"SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id FROM files WHERE id = $1 AND deleted_at IS NULL"#,
            id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(file.map(FileRow::into_domain))
    }

    /// Tenant-scoped name/path keyword search over live files (candidates only;
    /// the caller performs final source authorization). Returns at most `limit`
    /// rows. Deleted files are excluded.
    pub async fn search_files_by_name_path(
        &self,
        tenant_id: Uuid,
        query: &str,
        limit: usize,
    ) -> Result<Vec<File>> {
        self.search_files_by_name_path_scoped(tenant_id, query, None, None, limit)
            .await
    }

    pub async fn search_files_by_name_path_scoped(
        &self,
        tenant_id: Uuid,
        query: &str,
        source_file_ids: Option<&[Uuid]>,
        source_folder_ids: Option<&[Uuid]>,
        limit: usize,
    ) -> Result<Vec<File>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        // Escape ILIKE wildcards so the user's input is matched literally; the
        // bare escaped pattern in the ORDER BY also pins exact-name matches first.
        let pattern = escape_ilike(query);
        let limit = limit as i64;
        let rows = sqlx::query(
            r#"
            SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id
            FROM files
            WHERE tenant_id = $1 AND deleted_at IS NULL
              AND (name ILIKE '%' || $2 || '%' OR path ILIKE '%' || $2 || '%')
              AND ($4::uuid[] IS NULL OR id = ANY($4))
              AND ($5::uuid[] IS NULL OR parent_folder_id = ANY($5))
            ORDER BY (name ILIKE $2) DESC, (name ILIKE '%' || $2 || '%') DESC, path
            LIMIT $3
            "#,
        )
        .bind(tenant_id)
        .bind(&pattern)
        .bind(limit)
        .bind(source_file_ids.map(|ids| ids.to_vec()))
        .bind(source_folder_ids.map(|ids| ids.to_vec()))
        .fetch_all(&self.pool)
        .await?;
        let files = rows
            .iter()
            .map(|row| {
                Ok(File {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    path: row.try_get("path")?,
                    size: row.try_get("size")?,
                    mime_type: row.try_get("mime_type")?,
                    content_hash: row.try_get("content_hash")?,
                    owner_id: row.try_get("owner_id")?,
                    parent_folder_id: row.try_get("parent_folder_id")?,
                    current_version: row.try_get("current_version")?,
                    created_at: row.try_get("created_at")?,
                    modified_at: row.try_get("modified_at")?,
                    starred_at: row.try_get("starred_at")?,
                    deleted_at: row.try_get("deleted_at")?,
                    tenant_id: row.try_get("tenant_id")?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(files)
    }

    /// Find a file by its canonical path for a specific owner.
    pub async fn find_file_by_path(&self, path: &str, owner_id: Uuid) -> Result<Option<File>> {
        let file = sqlx::query_as!(
            FileRow,
            r#"
            SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id
            FROM files
            WHERE path = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            path,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(file.map(FileRow::into_domain))
    }

    /// Update a file in the projection table inside a transaction.
    pub async fn update_file_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        file: &File,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE files
            SET name = $2, path = $3, size = $4, mime_type = $5, content_hash = $6,
                storage_key = $7, parent_folder_id = $8, current_version = $9, modified_at = $10, tenant_id = $11
            WHERE id = $1 AND owner_id = $12
            "#,
            file.id,
            &file.name,
            &file.path,
            file.size,
            &file.mime_type,
            &file.content_hash,
            file.storage_key(),
            file.parent_folder_id,
            file.current_version,
            file.modified_at,
            file.tenant_id,
            file.owner_id,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    /// Update only a file's location within an existing transaction.
    pub async fn update_file_location_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        id: Uuid,
        owner_id: Uuid,
        expected_path: &str,
        parent_folder_id: Option<Uuid>,
        path: &str,
    ) -> Result<()> {
        let result = sqlx::query(
            "UPDATE files SET path = $4, parent_folder_id = $5 WHERE id = $1 AND owner_id = $2 AND path = $3 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(owner_id)
        .bind(expected_path)
        .bind(path)
        .bind(parent_folder_id)
        .execute(&mut **tx)
        .await?;
        if result.rows_affected() != 1 {
            anyhow::bail!("File not found while updating location");
        }
        Ok(())
    }

    /// Update a file in the projection table
    pub async fn update_file(&self, file: &File) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.update_file_in_tx(&mut tx, file).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Delete a file from the projection table inside a transaction.
    pub async fn delete_file_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        id: Uuid,
        owner_id: Uuid,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE files
            SET deleted_at = NOW(), starred_at = NULL
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    pub async fn delete_file_if_unchanged_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        id: Uuid,
        owner_id: Uuid,
        expected: &rustshare_core::services::FileDeleteSnapshot,
    ) -> Result<bool> {
        let result = sqlx::query(
            r#"UPDATE files
               SET deleted_at = NOW(), starred_at = NULL
               WHERE id = $1 AND owner_id = $2 AND content_hash = $3
                 AND current_version = $4 AND modified_at = $5 AND tenant_id = $6
                 AND deleted_at IS NULL"#,
        )
        .bind(id)
        .bind(owner_id)
        .bind(&expected.content_hash)
        .bind(expected.version)
        .bind(expected.modified_at)
        .bind(expected.tenant_id)
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Delete a file from the projection table
    pub async fn delete_file(&self, id: Uuid, owner_id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.delete_file_in_tx(&mut tx, id, owner_id).await?;
        tx.commit().await?;
        Ok(())
    }

    /// List files with optional filters
    ///
    /// Returns files owned by the specified user, optionally filtered by parent folder.
    /// Pass `None` for parent_id to get files in the root directory (no parent).
    pub async fn list_files(
        &self,
        parent_id: Option<Uuid>,
        owner_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<File>> {
        let files = sqlx::query_as!(
            FileRow,
            r#"
            SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id
            FROM files
            WHERE owner_id = $1
              AND tenant_id = $2
              AND deleted_at IS NULL
              AND (parent_folder_id = $3 OR ($3 IS NULL AND parent_folder_id IS NULL))
            ORDER BY name ASC
            "#,
            owner_id,
            tenant_id,
            parent_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(files.into_iter().map(FileRow::into_domain).collect())
    }

    /// Page all tenant Files rows, including soft-deleted rows, for Memory
    /// reconciliation. Deleted rows are the source tombstones used to clear
    /// stale note-index chunks.
    pub async fn list_files_for_memory_reconciliation(
        &self,
        tenant_id: Uuid,
        after_file_id: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<MemoryReconcileFile>> {
        let rows = sqlx::query(
            r#"SELECT f.id, f.name, f.path, f.content_hash, f.size, f.mime_type,
                      f.parent_folder_id, f.owner_id, f.current_version, f.created_at,
                      f.modified_at, f.starred_at, f.deleted_at, f.tenant_id,
                      EXISTS (
                          SELECT 1 FROM users u
                          WHERE u.id = f.owner_id AND u.tenant_id = f.tenant_id
                            AND u.disabled_at IS NULL
                      ) AS owner_available
               FROM files f
               WHERE f.tenant_id = $1 AND ($2::uuid IS NULL OR f.id > $2)
               ORDER BY f.id
               LIMIT $3"#,
        )
        .bind(tenant_id)
        .bind(after_file_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        rows.iter()
            .map(|row| {
                Ok(MemoryReconcileFile {
                    file: File {
                        id: row.try_get("id")?,
                        name: row.try_get("name")?,
                        path: row.try_get("path")?,
                        content_hash: row.try_get("content_hash")?,
                        size: row.try_get("size")?,
                        mime_type: row.try_get("mime_type")?,
                        parent_folder_id: row.try_get("parent_folder_id")?,
                        owner_id: row.try_get("owner_id")?,
                        current_version: row.try_get("current_version")?,
                        created_at: row.try_get("created_at")?,
                        modified_at: row.try_get("modified_at")?,
                        starred_at: row.try_get("starred_at")?,
                        deleted_at: row.try_get("deleted_at")?,
                        tenant_id: row.try_get("tenant_id")?,
                    },
                    owner_available: row.try_get("owner_available")?,
                })
            })
            .collect()
    }

    /// Lock a source row while its derived index is repaired or removed.
    /// The caller uses the returned active flag to distinguish a live source
    /// from a tombstone after waiting for any concurrent restore or delete.
    pub async fn lock_file_for_memory_reconciliation(
        &self,
        tenant_id: Uuid,
        file_id: Uuid,
    ) -> Result<Option<(sqlx::Transaction<'static, sqlx::Postgres>, bool)>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET LOCAL lock_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        let is_active = sqlx::query_scalar::<_, bool>(
            "SELECT deleted_at IS NULL FROM files WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(tenant_id)
        .bind(file_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(is_active) = is_active {
            Ok(Some((tx, is_active)))
        } else {
            tx.rollback().await?;
            Ok(None)
        }
    }

    /// List files by parent folder regardless of owner.
    ///
    /// This is used for collaborative folders where children may be created by
    /// different users but still belong to the same parent folder.
    pub async fn list_files_by_parent(
        &self,
        parent_id: Option<Uuid>,
        tenant_id: Uuid,
    ) -> Result<Vec<File>> {
        let files = sqlx::query_as!(
            FileRow,
            r#"
            SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id
            FROM files
            WHERE tenant_id = $1
              AND deleted_at IS NULL
              AND (parent_folder_id = $2 OR ($2 IS NULL AND parent_folder_id IS NULL))
            ORDER BY name ASC
            "#,
            tenant_id,
            parent_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(files.into_iter().map(FileRow::into_domain).collect())
    }

    /// Find all non-deleted files that belong to any of the given folders.
    pub async fn find_files_in_folders(
        &self,
        folder_ids: &[Uuid],
        owner_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<File>> {
        let files = sqlx::query_as::<_, FileRow>(
            r#"
            SELECT
                id, name, path, size, mime_type, content_hash,
                owner_id, parent_folder_id, current_version,
                created_at, modified_at, starred_at, deleted_at, tenant_id
            FROM files
            WHERE tenant_id = $1
              AND owner_id = $2
              AND deleted_at IS NULL
              AND parent_folder_id = ANY($3)
            ORDER BY path ASC
            "#,
        )
        .bind(tenant_id)
        .bind(owner_id)
        .bind(folder_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(files.into_iter().map(FileRow::into_domain).collect())
    }

    pub async fn set_file_starred(&self, id: Uuid, owner_id: Uuid, starred: bool) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE files
            SET starred_at = CASE WHEN $3 THEN NOW() ELSE NULL END
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id,
            starred,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    pub async fn restore_file(&self, id: Uuid, owner_id: Uuid, tenant_id: Uuid) -> Result<bool> {
        let row = sqlx::query!(
            r#"
            SELECT id, name, parent_folder_id
            FROM files
            WHERE id = $1 AND owner_id = $2 AND tenant_id = $3 AND deleted_at IS NOT NULL
            "#,
            id,
            owner_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(false);
        };

        let name: String = row.name;
        let parent_folder_id: Option<Uuid> = row.parent_folder_id;

        let parent_path = if let Some(parent_id) = parent_folder_id {
            sqlx::query_scalar::<_, String>(
                r#"
                SELECT path
                FROM folders
                WHERE id = $1 AND owner_id = $2 AND tenant_id = $3 AND deleted_at IS NULL
                "#,
            )
            .bind(parent_id)
            .bind(owner_id)
            .bind(tenant_id)
            .fetch_optional(&self.pool)
            .await?
        } else {
            None
        };

        let restored_parent_id = if parent_path.is_some() {
            parent_folder_id
        } else {
            None
        };
        let restored_path = if let Some(parent_path) = parent_path {
            if parent_path == "/" {
                format!("/{}", name)
            } else {
                format!("{}/{}", parent_path.trim_end_matches('/'), name)
            }
        } else {
            format!("/{}", name)
        };

        let result = sqlx::query(
            r#"
            UPDATE files
            SET deleted_at = NULL, parent_folder_id = $2, path = $3,
                modified_at = GREATEST(NOW(), modified_at + INTERVAL '1 microsecond')
            WHERE id = $1 AND owner_id = $4 AND tenant_id = $5 AND deleted_at IS NOT NULL
            "#,
        )
        .bind(id)
        .bind(restored_parent_id)
        .bind(restored_path)
        .bind(owner_id)
        .bind(tenant_id)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    pub async fn permanently_delete_file(&self, id: Uuid, owner_id: Uuid) -> Result<bool> {
        let result = sqlx::query!(
            "DELETE FROM files WHERE id = $1 AND owner_id = $2 AND deleted_at IS NOT NULL",
            id,
            owner_id,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Create a new file version in the projection table inside a transaction.
    ///
    /// Returns the persisted version id. Callers must use this id (not the
    /// version struct's id) for anything referencing the row afterwards,
    /// because the upsert may have kept an existing row's id.
    pub async fn create_file_version_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        version: &FileVersion,
    ) -> Result<Uuid> {
        let row = sqlx::query!(
            r#"
            INSERT INTO file_versions (
                id,
                file_id,
                version_number,
                content_hash,
                storage_key,
                size,
                replication_state,
                created_by,
                created_at,
                change_description,
                tenant_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            ON CONFLICT (file_id, version_number) DO UPDATE SET
                content_hash = EXCLUDED.content_hash,
                storage_key = EXCLUDED.storage_key,
                size = EXCLUDED.size,
                replication_state = EXCLUDED.replication_state,
                created_at = EXCLUDED.created_at,
                change_description = EXCLUDED.change_description
            RETURNING id
            "#,
            version.id,
            version.file_id,
            version.version_number,
            &version.content_hash,
            version.storage_key(),
            version.size,
            version.replication_state.as_str(),
            version.created_by,
            version.created_at,
            version.change_description.as_deref(),
            version.tenant_id,
        )
        .fetch_one(&mut **tx)
        .await?;

        Ok(row.id)
    }

    /// Create a new file version in the projection table
    pub async fn create_file_version(&self, version: &FileVersion) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.create_file_version_in_tx(&mut tx, version).await?;
        tx.commit().await?;
        Ok(())
    }

    /// List all versions for a file, ordered by version number descending (newest first)
    pub async fn list_file_versions(
        &self,
        file_id: Uuid,
        owner_id: Uuid,
    ) -> Result<Vec<FileVersion>> {
        let rows = sqlx::query!(
            r#"
            SELECT v.id, v.file_id, v.version_number, v.content_hash, v.size, v.replication_state, v.created_by, v.created_at, v.change_description, v.tenant_id
            FROM file_versions v
            JOIN files f ON v.file_id = f.id
            WHERE v.file_id = $1 AND f.owner_id = $2
            ORDER BY v.version_number DESC
            "#,
            file_id,
            owner_id
        )
        .fetch_all(&self.pool)
        .await?;

        let mut versions = Vec::new();
        for row in rows {
            let version = FileVersion {
                id: row.id,
                file_id: row.file_id,
                version_number: row.version_number,
                content_hash: row.content_hash,
                size: row.size,
                replication_state: Self::parse_replication_state(&row.replication_state)?,
                created_by: row.created_by,
                created_at: row.created_at,
                change_description: row.change_description,
                tenant_id: row.tenant_id,
            };
            versions.push(version);
        }

        Ok(versions)
    }

    /// Find a specific version of a file
    pub async fn find_file_version(
        &self,
        file_id: Uuid,
        version: i32,
        owner_id: Uuid,
    ) -> Result<Option<FileVersion>> {
        let row = sqlx::query!(
            r#"
            SELECT v.id, v.file_id, v.version_number, v.content_hash, v.size, v.replication_state, v.created_by, v.created_at, v.change_description, v.tenant_id
            FROM file_versions v
            JOIN files f ON v.file_id = f.id
            WHERE v.file_id = $1 AND v.version_number = $2 AND f.owner_id = $3
            "#,
            file_id,
            version,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;

        if let Some(row) = row {
            let version = FileVersion {
                id: row.id,
                file_id: row.file_id,
                version_number: row.version_number,
                content_hash: row.content_hash,
                size: row.size,
                replication_state: Self::parse_replication_state(&row.replication_state)?,
                created_by: row.created_by,
                created_at: row.created_at,
                change_description: row.change_description,
                tenant_id: row.tenant_id,
            };
            Ok(Some(version))
        } else {
            Ok(None)
        }
    }

    /// Count enabled replication targets.
    pub async fn count_enabled_replication_targets(&self) -> Result<i64> {
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) as "count!" FROM replication_targets WHERE enabled = TRUE"#
        )
        .fetch_one(&self.pool)
        .await
        .map_err(Into::into)
    }

    /// Count enabled replication targets inside a transaction.
    pub async fn count_enabled_replication_targets_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    ) -> Result<i64> {
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) as "count!" FROM replication_targets WHERE enabled = TRUE"#
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(Into::into)
    }

    /// Create a durable replication job for asynchronous workers.
    pub async fn create_replication_job(&self, job: &ReplicationJob) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO replication_jobs (
                id,
                file_id,
                file_version_id,
                storage_key,
                status,
                attempt_count,
                next_attempt_at,
                last_attempt_at,
                leased_at,
                lease_token,
                last_error,
                created_at,
                updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            "#,
            job.id,
            job.file_id,
            job.file_version_id,
            &job.storage_key,
            job.status.as_str(),
            job.attempt_count,
            job.next_attempt_at,
            job.last_attempt_at,
            job.leased_at,
            job.lease_token,
            job.last_error.as_deref(),
            job.created_at,
            job.updated_at,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Create a durable replication job for asynchronous workers inside a
    /// transaction, so the intent commits atomically with the file mutation.
    pub async fn create_replication_job_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        job: &ReplicationJob,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO replication_jobs (
                id,
                file_id,
                file_version_id,
                storage_key,
                status,
                attempt_count,
                next_attempt_at,
                last_attempt_at,
                leased_at,
                lease_token,
                last_error,
                created_at,
                updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            "#,
            job.id,
            job.file_id,
            job.file_version_id,
            &job.storage_key,
            job.status.as_str(),
            job.attempt_count,
            job.next_attempt_at,
            job.last_attempt_at,
            job.leased_at,
            job.lease_token,
            job.last_error.as_deref(),
            job.created_at,
            job.updated_at,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    /// Update replication state after queueing or worker progress.
    pub async fn update_file_version_replication_state(
        &self,
        version_id: Uuid,
        state: ReplicationState,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE file_versions
            SET replication_state = $2
            WHERE id = $1
            "#,
            version_id,
            state.as_str(),
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Update a version's replication state only when it still holds one of
    /// `expected_states` (compare-and-swap guard for worker-side transitions).
    ///
    /// Returns `false` when the current state is not in `expected_states`
    /// (another job advanced the version concurrently), in which case the
    /// caller must treat the write as a version-level lease conflict and skip
    /// any further authoritative writes for its job.
    pub async fn update_file_version_replication_state_if_current(
        &self,
        version_id: Uuid,
        expected_states: &[ReplicationState],
        new_state: ReplicationState,
    ) -> Result<bool> {
        let expected: Vec<String> = expected_states
            .iter()
            .map(|state| state.as_str().to_string())
            .collect();
        let result = sqlx::query!(
            r#"
            UPDATE file_versions
            SET replication_state = $3
            WHERE id = $1 AND replication_state = ANY($2)
            "#,
            version_id,
            &expected,
            new_state.as_str(),
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// List enabled replication targets that workers should copy into.
    pub async fn list_enabled_replication_targets(&self) -> Result<Vec<ReplicationTarget>> {
        let rows = sqlx::query!(
            r#"
            SELECT
                id,
                name,
                destination_type,
                endpoint,
                bucket,
                region,
                base_path,
                is_required,
                enabled,
                auth_config,
                health_status,
                last_healthy_at,
                last_error,
                created_at,
                updated_at
            FROM replication_targets
            WHERE enabled = TRUE
            ORDER BY created_at ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let mut targets = Vec::with_capacity(rows.len());
        for row in rows {
            targets.push(ReplicationTarget {
                id: row.id,
                name: row.name,
                destination_type: row.destination_type,
                endpoint: row.endpoint,
                bucket: row.bucket,
                region: row.region,
                base_path: row.base_path,
                is_required: row.is_required,
                enabled: row.enabled,
                auth_config: row.auth_config,
                health_status: row.health_status,
                last_healthy_at: row.last_healthy_at,
                last_error: row.last_error,
                created_at: row.created_at,
                updated_at: row.updated_at,
            });
        }

        Ok(targets)
    }

    /// Lease due replication jobs for background processing.
    ///
    /// Reclaims rows whose lease expired while still `syncing` (worker crash or
    /// stall), so a replacement worker can finish them. Recovery leases count
    /// toward `attempt_count` like any other claim: retry exhaustion therefore
    /// includes recovered attempts, which is intended.
    ///
    /// A `syncing` row with NULL `leased_at` is never reclaimed: its lease age
    /// is unknown and expiry cannot be proven, so it is left for manual or
    /// observability follow-up rather than risk double-processing.
    pub async fn lease_replication_jobs(
        &self,
        limit: i64,
        lease_timeout_secs: i64,
    ) -> Result<Vec<ReplicationJob>> {
        // Reclaiming `syncing` rows silently depends on `next_attempt_at <=
        // NOW()`; workers never schedule syncing rows into the future today.
        let rows = sqlx::query!(
            r#"
            WITH candidates AS (
                SELECT id
                FROM replication_jobs
                WHERE next_attempt_at <= NOW()
                  AND (
                    (
                      status IN ('queued', 'retrying')
                      AND (
                        leased_at IS NULL
                        OR leased_at < NOW() - make_interval(secs => $2)
                      )
                    )
                    OR (
                      status = 'syncing'
                      AND leased_at IS NOT NULL
                      AND leased_at < NOW() - make_interval(secs => $2)
                    )
                  )
                ORDER BY next_attempt_at ASC, created_at ASC
                LIMIT $1
                FOR UPDATE SKIP LOCKED
            )
            UPDATE replication_jobs
            SET
                status = 'syncing',
                leased_at = NOW(),
                lease_token = gen_random_uuid(),
                last_attempt_at = NOW(),
                attempt_count = attempt_count + 1,
                updated_at = NOW()
            WHERE id IN (SELECT id FROM candidates)
            RETURNING
                id,
                file_id,
                file_version_id,
                storage_key,
                status as "status!",
                attempt_count,
                next_attempt_at,
                last_attempt_at,
                leased_at,
                lease_token,
                last_error,
                created_at,
                updated_at
            "#,
            limit,
            lease_timeout_secs as f64,
        )
        .fetch_all(&self.pool)
        .await?;

        let mut jobs = Vec::with_capacity(rows.len());
        for row in rows {
            let status: String = row.status;
            jobs.push(ReplicationJob {
                id: row.id,
                file_id: row.file_id,
                file_version_id: row.file_version_id,
                storage_key: row.storage_key,
                status: Self::parse_replication_job_status(&status)?,
                attempt_count: row.attempt_count,
                next_attempt_at: row.next_attempt_at,
                last_attempt_at: row.last_attempt_at,
                leased_at: row.leased_at,
                lease_token: row.lease_token,
                last_error: row.last_error,
                created_at: row.created_at,
                updated_at: row.updated_at,
            });
        }

        Ok(jobs)
    }

    /// Mark a replication job as completed and release its lease.
    ///
    /// Fenced by `(id, lease_token, status = 'syncing')`: returns `false` when
    /// the lease was lost or the job was reclaimed (lease conflict), in which
    /// case the caller must not commit any further authoritative writes.
    pub async fn mark_replication_job_completed(
        &self,
        job_id: Uuid,
        lease_token: Uuid,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE replication_jobs
            SET
                status = 'completed',
                leased_at = NULL,
                lease_token = NULL,
                last_error = NULL,
                updated_at = NOW()
            WHERE id = $1 AND lease_token = $2 AND status = 'syncing'
            "#,
            job_id,
            lease_token,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Mark a replication job for retry after a transient failure.
    ///
    /// Returns `false` on a lease conflict (stale token or no longer
    /// `syncing`); the caller must not commit any further authoritative writes.
    pub async fn mark_replication_job_retrying(
        &self,
        job_id: Uuid,
        lease_token: Uuid,
        last_error: &str,
        next_attempt_at: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE replication_jobs
            SET
                status = 'retrying',
                leased_at = NULL,
                lease_token = NULL,
                last_error = $3,
                next_attempt_at = $4,
                updated_at = NOW()
            WHERE id = $1 AND lease_token = $2 AND status = 'syncing'
            "#,
            job_id,
            lease_token,
            last_error,
            next_attempt_at,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Mark a replication job as terminally failed.
    ///
    /// Returns `false` on a lease conflict (stale token or no longer
    /// `syncing`); the caller must not commit any further authoritative writes.
    pub async fn mark_replication_job_failed(
        &self,
        job_id: Uuid,
        lease_token: Uuid,
        last_error: &str,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE replication_jobs
            SET
                status = 'failed',
                leased_at = NULL,
                lease_token = NULL,
                last_error = $3,
                updated_at = NOW()
            WHERE id = $1 AND lease_token = $2 AND status = 'syncing'
            "#,
            job_id,
            lease_token,
            last_error,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Refresh a job's lease before processing it.
    ///
    /// Batch peers are leased as a whole, so a job picked late in the batch
    /// may already be near expiry; renewing keeps a second worker from
    /// reclaiming it mid-batch. The lease timeout is applied by the leaser
    /// when comparing lease age, so only `leased_at` is bumped here.
    ///
    /// Returns `false` when the lease is no longer held (stale token or the
    /// job was reclaimed); the caller must skip the job without any further
    /// authoritative writes.
    pub async fn renew_replication_job_lease(
        &self,
        job_id: Uuid,
        lease_token: Uuid,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE replication_jobs
            SET leased_at = NOW(), updated_at = NOW()
            WHERE id = $1 AND lease_token = $2 AND status = 'syncing'
            "#,
            job_id,
            lease_token,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Load a single replication job by id (plain SELECT).
    pub async fn get_replication_job(&self, job_id: Uuid) -> Result<Option<ReplicationJob>> {
        let row = sqlx::query!(
            r#"
            SELECT
                id,
                file_id,
                file_version_id,
                storage_key,
                status as "status!",
                attempt_count,
                next_attempt_at,
                last_attempt_at,
                leased_at,
                lease_token,
                last_error,
                created_at,
                updated_at
            FROM replication_jobs
            WHERE id = $1
            "#,
            job_id,
        )
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };
        let status: String = row.status;
        Ok(Some(ReplicationJob {
            id: row.id,
            file_id: row.file_id,
            file_version_id: row.file_version_id,
            storage_key: row.storage_key,
            status: Self::parse_replication_job_status(&status)?,
            attempt_count: row.attempt_count,
            next_attempt_at: row.next_attempt_at,
            last_attempt_at: row.last_attempt_at,
            leased_at: row.leased_at,
            lease_token: row.lease_token,
            last_error: row.last_error,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }))
    }

    /// Record the result of a single target replication attempt.
    pub async fn create_replication_attempt(
        &self,
        attempt: ReplicationAttemptRecord<'_>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO replication_attempts (
                id,
                job_id,
                target_id,
                attempt_number,
                status,
                error_message,
                started_at,
                completed_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            "#,
            Uuid::new_v4(),
            attempt.job_id,
            attempt.target_id,
            attempt.attempt_number,
            attempt.status,
            attempt.error_message,
            attempt.started_at,
            attempt.completed_at,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Update target health after a replication attempt.
    pub async fn update_replication_target_health(
        &self,
        target_id: Uuid,
        health_status: &str,
        last_error: Option<&str>,
        last_healthy_at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE replication_targets
            SET
                health_status = $2,
                last_error = $3,
                last_healthy_at = COALESCE($4, last_healthy_at),
                updated_at = NOW()
            WHERE id = $1
            "#,
            target_id,
            health_status,
            last_error,
            last_healthy_at,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Create a new folder in the projection table inside a transaction.
    pub async fn create_folder_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        folder: &Folder,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO folders (id, name, path, parent_folder_id, owner_id, created_at, updated_at, tenant_id, starred_at, deleted_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NULL, NULL)
            "#,
            folder.id,
            folder.name,
            folder.path,
            folder.parent_folder_id,
            folder.owner_id,
            folder.created_at,
            folder.updated_at,
            folder.tenant_id,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    /// Create a new folder in the projection table
    pub async fn create_folder(&self, folder: &Folder) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.create_folder_in_tx(&mut tx, folder).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Find folder by ID
    pub async fn find_folder_by_id(&self, id: Uuid, owner_id: Uuid) -> Result<Option<Folder>> {
        let folder = sqlx::query_as!(
            FolderRow,
            r#"
            SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id,
                   NULL::uuid[] as "ancestor_ids: _"
            FROM folders
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(folder.map(FolderRow::into_domain))
    }

    /// Find a folder by ID without owner filtering.
    ///
    /// ⚠️ WARNING: This bypasses ownership filtering. Only use for permission
    /// resolution or other cases where the caller has already verified access.
    pub async fn find_folder_by_id_unchecked(&self, id: Uuid) -> Result<Option<Folder>> {
        let folder = sqlx::query_as!(
            FolderRow,
            r#"
            SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id,
                   NULL::uuid[] as "ancestor_ids: _"
            FROM folders
            WHERE id = $1 AND deleted_at IS NULL
            "#,
            id
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(folder.map(FolderRow::into_domain))
    }

    /// Find a folder by its canonical path for a specific owner.
    pub async fn find_folder_by_path(&self, path: &str, owner_id: Uuid) -> Result<Option<Folder>> {
        let folder = sqlx::query_as!(
            FolderRow,
            r#"
            SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id,
                   NULL::uuid[] as "ancestor_ids: _"
            FROM folders
            WHERE path = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            path,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(folder.map(FolderRow::into_domain))
    }

    /// Update a folder in the projection table inside a transaction.
    pub async fn update_folder_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        folder: &Folder,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE folders
            SET name = $2, path = $3, parent_folder_id = $4, updated_at = $5, tenant_id = $6
            WHERE id = $1 AND owner_id = $7
            "#,
            folder.id,
            folder.name,
            folder.path,
            folder.parent_folder_id,
            folder.updated_at,
            folder.tenant_id,
            folder.owner_id,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    /// Update a folder in the projection table
    pub async fn update_folder(&self, folder: &Folder) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.update_folder_in_tx(&mut tx, folder).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Delete a folder from the projection table inside a transaction.
    pub async fn delete_folder_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        id: Uuid,
        owner_id: Uuid,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE folders
            SET deleted_at = NOW(), starred_at = NULL
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id,
        )
        .execute(&mut **tx)
        .await?;

        sqlx::query!(
            r#"
            UPDATE files
            SET deleted_at = COALESCE(deleted_at, NOW()), starred_at = NULL
            WHERE parent_folder_id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    /// Delete a folder and the files directly under it inside a transaction,
    /// without owner filtering.
    ///
    /// ⚠️ Only use when the caller has already verified access to the subtree
    /// (e.g. Admin via share), so shared-admin deletions work on
    /// mixed-ownership trees.
    pub async fn delete_folder_in_tx_unchecked(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        id: Uuid,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE folders
            SET deleted_at = NOW(), starred_at = NULL
            WHERE id = $1 AND deleted_at IS NULL
            "#,
            id,
        )
        .execute(&mut **tx)
        .await?;

        sqlx::query!(
            r#"
            UPDATE files
            SET deleted_at = COALESCE(deleted_at, NOW()), starred_at = NULL
            WHERE parent_folder_id = $1 AND deleted_at IS NULL
            "#,
            id,
        )
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    /// Delete a folder from the projection table
    pub async fn delete_folder(&self, id: Uuid, owner_id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.delete_folder_in_tx(&mut tx, id, owner_id).await?;
        tx.commit().await?;
        Ok(())
    }

    /// List folders with optional filters
    ///
    /// Returns folders owned by the specified user, optionally filtered by parent folder.
    /// Pass `None` for parent_id to get folders in the root directory (no parent).
    pub async fn list_folders(
        &self,
        parent_id: Option<Uuid>,
        owner_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<Folder>> {
        let folders = sqlx::query_as!(
            FolderRow,
            r#"
            SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id,
                   NULL::uuid[] as "ancestor_ids: _"
            FROM folders
            WHERE owner_id = $1
              AND tenant_id = $2
              AND deleted_at IS NULL
              AND (parent_folder_id = $3 OR ($3 IS NULL AND parent_folder_id IS NULL))
            ORDER BY name ASC
            "#,
            owner_id,
            tenant_id,
            parent_id
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(folders.into_iter().map(FolderRow::into_domain).collect())
    }

    /// List folders by parent folder regardless of owner.
    ///
    /// This preserves collaborative folder structure when shared folders contain
    /// children created by multiple users.
    pub async fn list_folders_by_parent(
        &self,
        parent_id: Option<Uuid>,
        tenant_id: Uuid,
    ) -> Result<Vec<Folder>> {
        let folders = sqlx::query_as!(
            FolderRow,
            r#"
            SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id,
                   NULL::uuid[] as "ancestor_ids: _"
            FROM folders
            WHERE tenant_id = $1
              AND deleted_at IS NULL
              AND (parent_folder_id = $2 OR ($2 IS NULL AND parent_folder_id IS NULL))
            ORDER BY name ASC
            "#,
            tenant_id,
            parent_id
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(folders.into_iter().map(FolderRow::into_domain).collect())
    }

    /// List folders with share counts
    ///
    /// Returns folders owned by the specified user with share information.
    pub async fn list_folders_with_shares(
        &self,
        parent_id: Option<Uuid>,
        owner_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<FolderWithShares>> {
        let rows = sqlx::query!(
            r#"
            SELECT 
                f.id, f.name, f.path, f.parent_folder_id, f.owner_id, 
                f.created_at, f.updated_at, f.tenant_id,
                f.starred_at, f.deleted_at,
                EXISTS (
                    SELECT 1 FROM shares 
                    WHERE folder_id = f.id 
                    AND revoked_at IS NULL
                ) as "is_shared!",
                (
                    SELECT COUNT(*) FROM shares
                    WHERE folder_id = f.id
                    AND revoked_at IS NULL
                ) as "share_count!",
                (
                    SELECT MIN(expires_at) FROM shares
                    WHERE folder_id = f.id
                    AND revoked_at IS NULL
                ) as share_expires_at
            FROM folders f
            WHERE f.owner_id = $1
              AND f.tenant_id = $2
              AND f.deleted_at IS NULL
              AND (f.parent_folder_id = $3 OR ($3 IS NULL AND f.parent_folder_id IS NULL))
            ORDER BY f.name ASC
            "#,
            owner_id,
            tenant_id,
            parent_id
        )
        .fetch_all(&self.pool)
        .await?;

        let mut folders = Vec::new();
        for row in rows {
            let folder = FolderWithShares {
                id: row.id,
                name: row.name,
                path: row.path,
                parent_folder_id: row.parent_folder_id,
                owner_id: row.owner_id,
                created_at: row.created_at,
                updated_at: row.updated_at,
                starred_at: row.starred_at,
                deleted_at: row.deleted_at,
                tenant_id: row.tenant_id,
                ancestor_ids: None,
                is_shared: row.is_shared,
                share_count: row.share_count,
                share_expires_at: row.share_expires_at,
            };
            folders.push(folder);
        }

        Ok(folders)
    }

    pub async fn set_folder_starred(
        &self,
        id: Uuid,
        owner_id: Uuid,
        starred: bool,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE folders
            SET starred_at = CASE WHEN $3 THEN NOW() ELSE NULL END
            WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL
            "#,
            id,
            owner_id,
            starred,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    pub async fn restore_folder(&self, id: Uuid, owner_id: Uuid, tenant_id: Uuid) -> Result<bool> {
        let row = sqlx::query!(
            r#"
            SELECT id, name, path, parent_folder_id
            FROM folders
            WHERE id = $1 AND owner_id = $2 AND tenant_id = $3 AND deleted_at IS NOT NULL
            "#,
            id,
            owner_id,
            tenant_id,
        )
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(false);
        };

        let name: String = row.name;
        let old_path: String = row.path;
        let parent_folder_id: Option<Uuid> = row.parent_folder_id;

        let parent_row = if let Some(parent_id) = parent_folder_id {
            sqlx::query!(
                r#"
                SELECT id, path
                FROM folders
                WHERE id = $1 AND owner_id = $2 AND tenant_id = $3 AND deleted_at IS NULL
                "#,
                parent_id,
                owner_id,
                tenant_id,
            )
            .fetch_optional(&self.pool)
            .await?
        } else {
            None
        };

        let restored_parent_id: Option<Uuid> = parent_row.as_ref().map(|value| value.id);
        let restored_path = if let Some(parent_row) = &parent_row {
            let parent_path: String = parent_row.path.clone();
            if parent_path == "/" {
                format!("/{}", name)
            } else {
                format!("{}/{}", parent_path.trim_end_matches('/'), name)
            }
        } else {
            format!("/{}", name)
        };

        let duplicate = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COUNT(*)
            FROM folders
            WHERE owner_id = $1
              AND tenant_id = $2
              AND deleted_at IS NULL
              AND parent_folder_id IS NOT DISTINCT FROM $3
              AND name = $4
              AND id <> $5
            "#,
        )
        .bind(owner_id)
        .bind(tenant_id)
        .bind(restored_parent_id)
        .bind(&name)
        .bind(id)
        .fetch_one(&self.pool)
        .await?;

        if duplicate > 0 {
            anyhow::bail!(
                "A folder named `{}` already exists in the restore destination",
                name
            );
        }

        sqlx::query(
            r#"
            UPDATE folders
            SET deleted_at = NULL, parent_folder_id = $2, path = $3
            WHERE id = $1 AND owner_id = $4 AND tenant_id = $5 AND deleted_at IS NOT NULL
            "#,
        )
        .bind(id)
        .bind(restored_parent_id)
        .bind(&restored_path)
        .bind(owner_id)
        .bind(tenant_id)
        .execute(&self.pool)
        .await?;

        let old_prefix = format!("{}/%", old_path.trim_end_matches('/'));
        let new_prefix = format!("{}/", restored_path.trim_end_matches('/'));

        sqlx::query(
            r#"
            UPDATE folders
            SET deleted_at = NULL,
                path = $2 || substr(path, length($3) + 1)
            WHERE owner_id = $1
              AND tenant_id = $4
              AND path LIKE $5
            "#,
        )
        .bind(owner_id)
        .bind(&new_prefix)
        .bind(&old_path)
        .bind(tenant_id)
        .bind(&old_prefix)
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            UPDATE files
            SET deleted_at = NULL,
                path = $2 || substr(path, length($3) + 1),
                modified_at = GREATEST(NOW(), modified_at + INTERVAL '1 microsecond')
            WHERE owner_id = $1
              AND tenant_id = $4
              AND path LIKE $5
            "#,
        )
        .bind(owner_id)
        .bind(&new_prefix)
        .bind(&old_path)
        .bind(tenant_id)
        .bind(&old_prefix)
        .execute(&self.pool)
        .await?;

        Ok(true)
    }

    pub async fn permanently_delete_folder(&self, id: Uuid, owner_id: Uuid) -> Result<bool> {
        let result = sqlx::query!(
            "DELETE FROM folders WHERE id = $1 AND owner_id = $2 AND deleted_at IS NOT NULL",
            id,
            owner_id,
        )
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Get a summary of trashed items for a user.
    pub async fn get_trash_summary(
        &self,
        owner_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<(i64, i64, i64)> {
        let file_row = sqlx::query!(
            r#"
            SELECT COUNT(*) as count, COALESCE(SUM(size), 0)::bigint as total_size
            FROM files
            WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL
            "#,
            owner_id,
            tenant_id,
        )
        .fetch_one(&self.pool)
        .await?;

        let file_count: i64 = file_row.count.unwrap_or(0);
        let total_size: i64 = file_row.total_size.unwrap_or(0);

        let folder_row = sqlx::query!(
            "SELECT COUNT(*) as count FROM folders WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL",
            owner_id,
            tenant_id,
        )
        .fetch_one(&self.pool)
        .await?;

        let folder_count: i64 = folder_row.count.unwrap_or(0);

        Ok((file_count, folder_count, total_size))
    }

    /// Permanently delete all trashed items for a user.
    ///
    /// Returns the IDs of the files that were actually deleted. Folder IDs are
    /// not returned because they do not have associated index chunks.
    pub async fn empty_trash(&self, owner_id: Uuid, tenant_id: Uuid) -> Result<Vec<Uuid>> {
        let mut tx = self.pool.begin().await?;

        // Delete trashed files directly and collect their IDs.
        let file_rows = sqlx::query!(
            "DELETE FROM files WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL RETURNING id",
            owner_id,
            tenant_id
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut deleted_file_ids: Vec<Uuid> = file_rows.into_iter().map(|r| r.id).collect();

        // Collect file IDs that will be cascade-deleted by folder deletion.
        let cascade_rows = sqlx::query!(
            r#"
            WITH RECURSIVE trashed_folders AS (
                SELECT id FROM folders
                WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL
                UNION ALL
                SELECT f.id FROM folders f
                INNER JOIN trashed_folders tf ON f.parent_folder_id = tf.id
                WHERE f.tenant_id = $2 AND f.owner_id = $1
            )
            SELECT files.id FROM files
            INNER JOIN trashed_folders tf ON files.parent_folder_id = tf.id
            WHERE files.tenant_id = $2 AND files.owner_id = $1
            "#,
            owner_id,
            tenant_id
        )
        .fetch_all(&mut *tx)
        .await?;
        deleted_file_ids.extend(cascade_rows.into_iter().map(|r| r.id));
        deleted_file_ids.sort_unstable();
        deleted_file_ids.dedup();

        // Delete trashed folders (cascade will handle any remaining child records)
        sqlx::query!(
            "DELETE FROM folders WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL",
            owner_id,
            tenant_id
        )
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(deleted_file_ids)
    }

    /// Permanently delete trashed items older than the given number of days for a user.
    ///
    /// Returns the IDs of the files that were actually deleted. Folder IDs are
    /// not returned because they do not have associated index chunks.
    pub async fn clean_old_trash(
        &self,
        owner_id: Uuid,
        tenant_id: Uuid,
        days: i32,
    ) -> Result<Vec<Uuid>> {
        let cutoff = chrono::Utc::now() - chrono::Duration::days(days.into());
        let mut tx = self.pool.begin().await?;

        // Delete old trashed files directly and collect their IDs.
        let file_rows = sqlx::query!(
            "DELETE FROM files WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL AND deleted_at < $3 RETURNING id",
            owner_id,
            tenant_id,
            cutoff
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut deleted_file_ids: Vec<Uuid> = file_rows.into_iter().map(|r| r.id).collect();

        // Collect file IDs that will be cascade-deleted by folder deletion.
        let cascade_rows = sqlx::query!(
            r#"
            WITH RECURSIVE trashed_folders AS (
                SELECT id FROM folders
                WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL AND deleted_at < $3
                UNION ALL
                SELECT f.id FROM folders f
                INNER JOIN trashed_folders tf ON f.parent_folder_id = tf.id
                WHERE f.tenant_id = $2 AND f.owner_id = $1
            )
            SELECT files.id FROM files
            INNER JOIN trashed_folders tf ON files.parent_folder_id = tf.id
            WHERE files.tenant_id = $2 AND files.owner_id = $1
            "#,
            owner_id,
            tenant_id,
            cutoff
        )
        .fetch_all(&mut *tx)
        .await?;
        deleted_file_ids.extend(cascade_rows.into_iter().map(|r| r.id));
        deleted_file_ids.sort_unstable();
        deleted_file_ids.dedup();

        // Delete old trashed folders (cascade will handle any remaining child records)
        sqlx::query!(
            "DELETE FROM folders WHERE owner_id = $1 AND tenant_id = $2 AND deleted_at IS NOT NULL AND deleted_at < $3",
            owner_id,
            tenant_id,
            cutoff
        )
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(deleted_file_ids)
    }

    /// Purge admin actions older than the configured retention window through
    /// the database's self-auditing maintenance function.
    pub async fn clean_audit_logs_older_than(&self, days: i64) -> Result<u64> {
        let cleaned: i64 = sqlx::query_scalar(
            "SELECT audit_maintenance.purge_audit_before('public.admin_actions'::regclass, NOW() - INTERVAL '1 day' * $1, $2)",
        )
        .bind(days as f64)
        .bind(format!("automated retention policy: {days} days"))
        .fetch_one(&self.pool)
        .await?;
        Ok(cleaned as u64)
    }

    /// Delete expired browser sessions older than the given number of days.
    pub async fn clean_expired_sessions_older_than(&self, days: i64) -> Result<u64> {
        let result = sqlx::query!(
            "DELETE FROM user_sessions WHERE expires_at < NOW() - INTERVAL '1 day' * $1",
            days as f64
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Delete expired shares older than the given number of days.
    pub async fn clean_expired_shares_older_than(&self, days: i64) -> Result<u64> {
        let result = sqlx::query!(
            "DELETE FROM shares WHERE expires_at IS NOT NULL AND expires_at < NOW() - INTERVAL '1 day' * $1",
            days as f64
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Delete old file versions older than the given number of days,
    /// keeping at least 3 versions per file.
    pub async fn clean_old_file_versions(&self, days: i64) -> Result<u64> {
        let result = sqlx::query!(
            r#"
            DELETE FROM file_versions
            WHERE id IN (
                SELECT fv.id
                FROM file_versions fv
                JOIN files f ON f.id = fv.file_id
                WHERE fv.created_at < NOW() - INTERVAL '1 day' * $1
                AND fv.version_number <= f.current_version - 3
            )
            "#,
            days as f64
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Delete replication attempt history older than the given number of days.
    pub async fn clean_replication_history_older_than(&self, days: i64) -> Result<u64> {
        let result = sqlx::query!(
            "DELETE FROM replication_attempts WHERE completed_at < NOW() - INTERVAL '1 day' * $1",
            days as f64
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Delete OIDC login states older than the given number of days.
    pub async fn clean_oidc_states_older_than(&self, days: i64) -> Result<u64> {
        let result = sqlx::query!(
            "DELETE FROM oidc_login_states WHERE created_at < NOW() - INTERVAL '1 day' * $1",
            days as f64
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Delete device pair requests older than the given number of days.
    pub async fn clean_device_pairs_older_than(&self, days: i64) -> Result<u64> {
        let result = sqlx::query!(
            "DELETE FROM device_pair_requests WHERE expires_at < NOW() - INTERVAL '1 day' * $1",
            days as f64
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Delete webhook delivery logs older than the given number of days.
    pub async fn clean_webhook_logs_older_than(&self, days: i64) -> Result<u64> {
        let result = sqlx::query!(
            "DELETE FROM webhook_logs WHERE created_at < NOW() - INTERVAL '1 day' * $1",
            days as f64
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Delete terminal-state object GC queue rows older than the given number
    /// of days so the table does not grow monotonically.
    pub async fn clean_terminal_object_gc_candidates(&self, days: i64) -> Result<u64> {
        let result = sqlx::query(
            r#"
            DELETE FROM object_gc_queue
            WHERE state IN ('deleted', 'missing', 'referenced', 'invalid_key')
              AND completed_at < NOW() - ($1 * INTERVAL '1 day')
            "#,
        )
        .bind(days as f64)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Read the queue row for one object key without claiming or modifying it.
    ///
    /// Used by the read-only orphan-discovery scan to distinguish keys that
    /// already have a durable candidate from keys the queue has never seen.
    pub async fn get_object_gc_candidate(
        &self,
        object_key: &str,
    ) -> Result<Option<ObjectGcCandidateRow>> {
        sqlx::query_as::<_, ObjectGcCandidateRow>(
            r#"
            SELECT id, object_key, reason, not_before, created_at, first_seen_at,
                last_seen_at, attempt_count, last_attempt_at, last_error, state,
                locked_at, locked_by, completed_at, updated_at, operator_hold
            FROM object_gc_queue
            WHERE object_key = $1
            "#,
        )
        .bind(object_key)
        .fetch_optional(&self.pool)
        .await
        .map_err(Into::into)
    }

    pub async fn enqueue_object_gc_candidate(
        &self,
        object_key: &str,
        reason: &str,
        grace_period_hours: i64,
    ) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO object_gc_queue (
                object_key, reason, first_seen_at, last_seen_at, not_before,
                state, created_at, updated_at
            ) VALUES (
                $1, $2, NOW(), NOW(), NOW() + ($3 * INTERVAL '1 hour'),
                'pending', NOW(), NOW()
            )
            ON CONFLICT (object_key) DO UPDATE SET
                reason = EXCLUDED.reason,
                last_seen_at = NOW(),
                not_before = GREATEST(object_gc_queue.not_before, EXCLUDED.not_before),
                state = 'pending',
                operator_hold = FALSE,
                locked_at = NULL,
                locked_by = NULL,
                completed_at = NULL,
                -- A re-referenced and released blob starts a fresh grace period,
                -- so its attempt history must reset too; otherwise a blob that
                -- was retried near max_attempts would be operator-held after a
                -- single transient failure on its next cycle.
                attempt_count = 0,
                last_attempt_at = NULL,
                updated_at = NOW()
            "#,
        )
        .bind(object_key)
        .bind(reason)
        .bind(grace_period_hours)
        .execute(&self.pool)
        .await?;
        metrics::counter!("object_gc_candidates_enqueued_total", "reason" => reason.to_string())
            .increment(1);
        Ok(())
    }

    /// Enqueue an object GC candidate only when the queue has no row for the
    /// key yet. Returns `true` when a fresh `pending` row was inserted and
    /// `false` when a row already existed and was left completely untouched.
    ///
    /// Unlike [`Self::enqueue_object_gc_candidate`], the insert-only variant
    /// never overrides `operator_hold`, never resets worker leases, attempt
    /// history, `not_before`, or terminal states, and never bumps `updated_at`
    /// on an existing row. It exists for reconciliation producers (for example
    /// orphan-blob discovery) that must record a durable candidate without
    /// disturbing holds or backoff schedules an operator or earlier worker
    /// already established.
    pub async fn enqueue_object_gc_candidate_if_absent(
        &self,
        object_key: &str,
        reason: &str,
        grace_period_hours: i64,
    ) -> Result<bool> {
        let result = sqlx::query(
            r#"
            INSERT INTO object_gc_queue (
                object_key, reason, first_seen_at, last_seen_at, not_before,
                state, created_at, updated_at
            ) VALUES (
                $1, $2, NOW(), NOW(), NOW() + ($3 * INTERVAL '1 hour'),
                'pending', NOW(), NOW()
            )
            ON CONFLICT (object_key) DO NOTHING
            "#,
        )
        .bind(object_key)
        .bind(reason)
        .bind(grace_period_hours)
        .execute(&self.pool)
        .await?;
        let inserted = result.rows_affected() == 1;
        if inserted {
            metrics::counter!(
                "object_gc_candidates_enqueued_total",
                "reason" => reason.to_string()
            )
            .increment(1);
        }
        Ok(inserted)
    }

    pub async fn lease_object_gc_candidates(
        &self,
        limit: i64,
        lease_seconds: i64,
        worker_id: &str,
        grace_period_hours: i64,
    ) -> Result<Vec<ObjectGcCandidate>> {
        sqlx::query_as::<_, ObjectGcCandidate>(
            r#"
            WITH due AS (
                SELECT object_key
                FROM object_gc_queue
                WHERE not_before <= NOW()
                  AND last_seen_at <= NOW() - ($4 * INTERVAL '1 hour')
                  AND operator_hold = FALSE
                  AND object_key LIKE 'blobs/%'
                  AND (
                    state IN ('pending', 'retry')
                    OR (state = 'processing' AND locked_at < NOW() - make_interval(secs => $2))
                  )
                ORDER BY not_before, created_at
                LIMIT $1
                FOR UPDATE SKIP LOCKED
            )
            UPDATE object_gc_queue q SET
                state = 'processing',
                locked_at = NOW(),
                locked_by = $3,
                last_attempt_at = NOW(),
                attempt_count = q.attempt_count + 1,
                updated_at = NOW()
            FROM due
            WHERE q.object_key = due.object_key
            RETURNING q.id, q.object_key, q.reason, q.attempt_count, q.locked_by
            "#,
        )
        .bind(limit)
        .bind(lease_seconds as f64)
        .bind(worker_id)
        .bind(grace_period_hours)
        .fetch_all(&self.pool)
        .await
        .map_err(Into::into)
    }

    pub async fn count_blob_references(&self, object_key: &str) -> Result<BlobReferenceSummary> {
        sqlx::query_as::<_, BlobReferenceSummary>(
            r#"
            SELECT
                (SELECT COUNT(*) FROM files WHERE storage_key = $1) AS files,
                (SELECT COUNT(*) FROM file_versions WHERE storage_key = $1) AS file_versions,
                (SELECT COUNT(*) FROM vault_files
                    WHERE $1 = 'blobs/' || sha256) AS vault_files,
                (SELECT COUNT(*) FROM mail_messages
                    WHERE blob_key = $1 OR object_key = $1) AS mail_messages,
                (SELECT COUNT(*) FROM mail_message_parts
                    WHERE blob_key = $1) AS mail_message_parts,
                (SELECT COUNT(*) FROM mail_attachments
                    WHERE blob_key = $1) AS mail_attachments,
                (SELECT COUNT(*) FROM replication_jobs
                    WHERE storage_key = $1
                      AND status IN ('queued', 'retrying', 'syncing', 'failed')) AS replication_jobs
            "#,
        )
        .bind(object_key)
        .fetch_one(&self.pool)
        .await
        .map_err(Into::into)
    }

    pub async fn complete_object_gc_candidate(
        &self,
        object_key: &str,
        worker_id: &str,
        state: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            r#"
            UPDATE object_gc_queue SET
                state = $3,
                locked_at = NULL,
                locked_by = NULL,
                completed_at = NOW(),
                last_error = NULL,
                updated_at = NOW()
            WHERE object_key = $1 AND locked_by = $2 AND state = 'processing'
            "#,
        )
        .bind(object_key)
        .bind(worker_id)
        .bind(state)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Verify that a candidate is still leased to this worker in `processing`
    /// state. Used before destructive operations so a stale worker does not
    /// delete an object after losing its lease.
    pub async fn has_valid_object_gc_lease(
        &self,
        object_key: &str,
        worker_id: &str,
    ) -> Result<bool> {
        sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM object_gc_queue
                WHERE object_key = $1 AND locked_by = $2 AND state = 'processing'
            )
            "#,
        )
        .bind(object_key)
        .bind(worker_id)
        .fetch_one(&self.pool)
        .await
        .map_err(Into::into)
    }

    pub async fn retry_object_gc_candidate(
        &self,
        object_key: &str,
        worker_id: &str,
        error: &str,
        backoff_seconds: i64,
    ) -> Result<bool> {
        let result = sqlx::query(
            r#"
            UPDATE object_gc_queue SET
                state = 'retry',
                locked_at = NULL,
                locked_by = NULL,
                not_before = NOW() + make_interval(secs => $4),
                last_error = LEFT($3, 1000),
                updated_at = NOW()
            WHERE object_key = $1 AND locked_by = $2 AND state = 'processing'
            "#,
        )
        .bind(object_key)
        .bind(worker_id)
        .bind(error)
        .bind(backoff_seconds as f64)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn hold_object_gc_candidate(
        &self,
        object_key: &str,
        worker_id: &str,
        error: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            r#"
            UPDATE object_gc_queue SET
                state = 'operator_hold',
                operator_hold = TRUE,
                locked_at = NULL,
                locked_by = NULL,
                last_error = LEFT($3, 1000),
                updated_at = NOW()
            WHERE object_key = $1 AND locked_by = $2 AND state = 'processing'
            "#,
        )
        .bind(object_key)
        .bind(worker_id)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn object_gc_backlog(&self) -> Result<(i64, Option<i64>)> {
        let row = sqlx::query_as::<_, (i64, Option<i64>)>(
            r#"
            SELECT COUNT(*)::BIGINT,
                EXTRACT(EPOCH FROM NOW() - MIN(first_seen_at))::BIGINT
            FROM object_gc_queue
            WHERE state IN ('pending', 'retry', 'processing')
            "#,
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    /// Legacy retention cleanup path for non-content-addressed objects.
    pub async fn list_ready_object_gc_candidates(&self, limit: i64) -> Result<Vec<String>> {
        sqlx::query_scalar(
            r#"
            SELECT object_key FROM object_gc_queue
            WHERE not_before <= NOW()
              AND state IN ('pending', 'retry')
              AND operator_hold = FALSE
              AND object_key !~* '^blobs/[0-9a-f]{64}$'
            ORDER BY not_before LIMIT $1
            "#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(Into::into)
    }

    pub async fn is_unreferenced_object_gc_candidate(&self, object_key: &str) -> Result<bool> {
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM object_gc_queue WHERE object_key = $1 AND not_before <= NOW())",
        )
        .bind(object_key)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists && self.count_blob_references(object_key).await?.total() == 0)
    }

    pub async fn remove_object_gc_candidate(&self, object_key: &str) -> Result<()> {
        sqlx::query("DELETE FROM object_gc_queue WHERE object_key = $1")
            .bind(object_key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Record the Bcc recipients of an outbound message on its local artifact.
    /// The transmitted EML correctly omits the Bcc header, so the recipients
    /// from the send request are stored here for the owner's own record.
    pub async fn set_mail_message_bcc_addresses(
        &self,
        message_id: Uuid,
        bcc_addresses: &serde_json::Value,
    ) -> Result<()> {
        sqlx::query("UPDATE mail_messages SET bcc_addresses = $2 WHERE id = $1")
            .bind(message_id)
            .bind(bcc_addresses)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Find all descendant folders of a given folder using recursive CTE
    ///
    /// Returns all folders in the subtree rooted at the specified folder,
    /// including the folder itself and all its direct and indirect children.
    /// Find all descendant folders of a given folder, filtered by owner.
    ///
    /// Use this for operations where the caller has already verified the user
    /// owns the root folder (e.g., delete, move).
    pub async fn find_descendant_folders(
        &self,
        folder_id: Uuid,
        owner_id: Uuid,
    ) -> Result<Vec<Folder>> {
        let rows = sqlx::query!(
            r#"
            WITH RECURSIVE folder_tree AS (
                -- Base case: start with the specified folder
                SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id
                FROM folders
                WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL

                UNION ALL

                -- Recursive case: get all direct children
                SELECT f.id, f.name, f.path, f.parent_folder_id, f.owner_id, f.created_at, f.updated_at, f.starred_at, f.deleted_at, f.tenant_id
                FROM folders f
                INNER JOIN folder_tree ft ON f.parent_folder_id = ft.id
                WHERE f.owner_id = $2 AND f.deleted_at IS NULL
            )
            SELECT id as "id!", name as "name!", path as "path!", parent_folder_id as "parent_folder_id", owner_id as "owner_id!", created_at as "created_at!", updated_at as "updated_at!", starred_at as "starred_at", deleted_at as "deleted_at", tenant_id as "tenant_id!",
                   NULL::uuid[] as "ancestor_ids: Vec<Uuid>"
            FROM folder_tree
            ORDER BY path ASC
            "#,
            folder_id,
            owner_id
        )
        .fetch_all(&self.pool)
        .await?;

        let mut folders = Vec::new();
        for row in rows {
            let folder = Folder {
                id: row.id,
                name: row.name,
                path: row.path,
                parent_folder_id: row.parent_folder_id,
                owner_id: row.owner_id,
                created_at: row.created_at,
                updated_at: row.updated_at,
                starred_at: row.starred_at,
                deleted_at: row.deleted_at,
                tenant_id: row.tenant_id,
                ancestor_ids: row.ancestor_ids,
            };
            folders.push(folder);
        }

        Ok(folders)
    }

    /// Find all descendant folders of a given folder without owner filtering.
    ///
    /// ⚠️ WARNING: This bypasses ownership filtering. Only use for public-share
    /// endpoints or other cases where the caller has already verified access.
    pub async fn find_descendant_folders_unchecked(&self, folder_id: Uuid) -> Result<Vec<Folder>> {
        let rows = sqlx::query!(
            r#"
            WITH RECURSIVE folder_tree AS (
                -- Base case: start with the specified folder
                SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id
                FROM folders
                WHERE id = $1 AND deleted_at IS NULL

                UNION ALL

                -- Recursive case: get all direct children
                SELECT f.id, f.name, f.path, f.parent_folder_id, f.owner_id, f.created_at, f.updated_at, f.starred_at, f.deleted_at, f.tenant_id
                FROM folders f
                INNER JOIN folder_tree ft ON f.parent_folder_id = ft.id
                WHERE f.deleted_at IS NULL
            )
            SELECT id as "id!", name as "name!", path as "path!", parent_folder_id as "parent_folder_id", owner_id as "owner_id!", created_at as "created_at!", updated_at as "updated_at!", starred_at as "starred_at", deleted_at as "deleted_at", tenant_id as "tenant_id!",
                   NULL::uuid[] as "ancestor_ids: Vec<Uuid>"
            FROM folder_tree
            ORDER BY path ASC
            "#,
            folder_id
        )
        .fetch_all(&self.pool)
        .await?;

        let mut folders = Vec::new();
        for row in rows {
            let folder = Folder {
                id: row.id,
                name: row.name,
                path: row.path,
                parent_folder_id: row.parent_folder_id,
                owner_id: row.owner_id,
                created_at: row.created_at,
                updated_at: row.updated_at,
                starred_at: row.starred_at,
                deleted_at: row.deleted_at,
                tenant_id: row.tenant_id,
                ancestor_ids: row.ancestor_ids,
            };
            folders.push(folder);
        }

        Ok(folders)
    }

    /// Find a live folder subtree without crossing the supplied tenant.
    pub async fn find_descendant_folders_for_tenant(
        &self,
        folder_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<Folder>> {
        let rows = sqlx::query_as::<_, FolderRow>(
            r#"
            WITH RECURSIVE folder_tree AS (
                SELECT id, name, path, parent_folder_id, owner_id, created_at,
                       updated_at, starred_at, deleted_at, tenant_id, NULL::uuid[] AS ancestor_ids
                FROM folders
                WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL
                UNION ALL
                SELECT f.id, f.name, f.path, f.parent_folder_id, f.owner_id,
                       f.created_at, f.updated_at, f.starred_at, f.deleted_at,
                       f.tenant_id, NULL::uuid[] AS ancestor_ids
                FROM folders f
                JOIN folder_tree parent ON f.parent_folder_id = parent.id
                WHERE f.tenant_id = $2 AND f.deleted_at IS NULL
            )
            SELECT id, name, path, parent_folder_id, owner_id, created_at,
                   updated_at, starred_at, deleted_at, tenant_id, ancestor_ids
            FROM folder_tree
            ORDER BY path ASC
            "#,
        )
        .bind(folder_id)
        .bind(tenant_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(FolderRow::into_domain).collect())
    }

    /// Create a new share link for a file
    pub async fn create_share(&self, share: &Share) -> Result<()> {
        self.create_share_with_correlation(share, None).await
    }

    pub async fn create_share_with_correlation(
        &self,
        share: &Share,
        correlation_id: Option<&str>,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            r#"
            INSERT INTO shares (id, file_id, folder_id, share_token, recipient_user_id, recipient_group_id, created_by, permissions, password_hash, expires_at, upload_only, access_count, created_at, tenant_id)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
            "#,
        )
        .bind(share.id)
        .bind(share.file_id)
        .bind(share.folder_id)
        .bind(&share.share_token)
        .bind(share.recipient_user_id)
        .bind(share.recipient_group_id)
        .bind(share.created_by)
        .bind(Self::permission_to_db_value(share.permissions))
        .bind(&share.password_hash)
        .bind(share.expires_at)
        .bind(share.upload_only)
        .bind(share.access_count)
        .bind(share.created_at)
        .bind(share.tenant_id)
        .execute(&mut *tx)
        .await?;

        let (target_type, target_id) = if let Some(file_id) = share.file_id {
            ("file", file_id)
        } else if let Some(folder_id) = share.folder_id {
            ("folder", folder_id)
        } else {
            anyhow::bail!("share must reference a file or folder")
        };
        sqlx::query(
            "INSERT INTO admin_actions
                (tenant_id, actor_id, actor_principal_id, action_type, target_type, target_id,
                 detail, correlation_id, outcome)
             VALUES ($1, $2, $2, 'share.created', $3, $4, $5, $6, 'success')",
        )
        .bind(share.tenant_id)
        .bind(share.created_by)
        .bind(target_type)
        .bind(target_id)
        .bind(serde_json::json!({
            "share_id": share.id,
            "permissions": Self::permission_to_db_value(share.permissions),
            "password_protected": share.password_hash.is_some(),
        }))
        .bind(correlation_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(())
    }

    /// Find a share by its token, scoped to a tenant.
    pub async fn get_share_by_token(&self, token: &str, tenant_id: Uuid) -> Result<Option<Share>> {
        let share = sqlx::query_as!(
            ShareRow,
            r#"
            SELECT id, file_id, folder_id, share_token, recipient_user_id, recipient_group_id, created_by, permissions, password_hash, expires_at, upload_only, access_count, created_at, revoked_at, tenant_id
            FROM shares
            WHERE share_token = $1 AND tenant_id = $2
            "#,
            token,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(share.map(ShareRow::into_domain).transpose()?)
    }

    /// Find a share by its token without tenant scoping.
    ///
    /// Public share tokens are globally unique, so this is safe to use for
    /// public-share endpoints that perform their own tenant verification.
    pub async fn get_share_by_token_unscoped(&self, token: &str) -> Result<Option<Share>> {
        let share = sqlx::query_as::<_, ShareRow>(
            r#"
            SELECT id, file_id, folder_id, share_token, recipient_user_id, recipient_group_id, created_by, permissions::text AS permissions, password_hash, expires_at, upload_only, access_count, created_at, revoked_at, tenant_id
            FROM shares
            WHERE share_token = $1
            "#,
        )
        .bind(token)
        .fetch_optional(&self.pool)
        .await?;
        Ok(share.map(ShareRow::into_domain).transpose()?)
    }

    /// Find a share by ID
    pub async fn get_share(&self, share_id: Uuid, actor_id: Uuid) -> Result<Option<Share>> {
        let share = sqlx::query_as!(
            ShareRow,
            r#"
            SELECT id, file_id, folder_id, share_token, recipient_user_id, recipient_group_id, created_by, permissions, password_hash, expires_at, upload_only, access_count, created_at, revoked_at, tenant_id
            FROM shares
            WHERE id = $1 AND (recipient_user_id = $2 OR created_by = $2)
            "#,
            share_id,
            actor_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(share.map(ShareRow::into_domain).transpose()?)
    }

    /// Find a share by ID without actor filtering.
    pub async fn get_share_unchecked(&self, share_id: Uuid) -> Result<Option<Share>> {
        let share = sqlx::query_as::<_, ShareRow>(
            r#"
            SELECT id, file_id, folder_id, share_token, recipient_user_id, recipient_group_id, created_by, permissions::text AS permissions, password_hash, expires_at, upload_only, access_count, created_at, revoked_at, tenant_id
            FROM shares
            WHERE id = $1
            "#
        )
        .bind(share_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(share.map(ShareRow::into_domain).transpose()?)
    }

    /// Get all active (non-revoked) shares for a file
    pub async fn get_file_shares(&self, file_id: Uuid) -> Result<Vec<Share>> {
        let shares = sqlx::query_as!(
            ShareRow,
            r#"
            SELECT id, file_id, folder_id, share_token, recipient_user_id, recipient_group_id, created_by, permissions, password_hash, expires_at, upload_only, access_count, created_at, revoked_at, tenant_id
            FROM shares
            WHERE file_id = $1 AND revoked_at IS NULL
            ORDER BY created_at DESC
            "#,
            file_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(shares
            .into_iter()
            .map(ShareRow::into_domain)
            .collect::<sqlx::Result<Vec<_>>>()?)
    }

    /// Get all active (non-revoked) shares for a folder.
    pub async fn get_folder_shares(&self, folder_id: Uuid) -> Result<Vec<Share>> {
        let shares = sqlx::query_as!(
            ShareRow,
            r#"
            SELECT id, file_id, folder_id, share_token, recipient_user_id, recipient_group_id, created_by, permissions, password_hash, expires_at, upload_only, access_count, created_at, revoked_at, tenant_id
            FROM shares
            WHERE folder_id = $1 AND revoked_at IS NULL
            ORDER BY created_at DESC
            "#,
            folder_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(shares
            .into_iter()
            .map(ShareRow::into_domain)
            .collect::<sqlx::Result<Vec<_>>>()?)
    }

    /// Get all active public shares created by a specific user, with file names.
    pub async fn get_user_public_shares(&self, user_id: Uuid) -> Result<Vec<OwnedPublicShare>> {
        let rows = sqlx::query!(
            r#"
            SELECT
                s.id,
                s.file_id,
                s.folder_id,
                s.share_token,
                s.recipient_user_id,
                s.recipient_group_id,
                s.created_by,
                s.permissions,
                s.password_hash,
                s.expires_at,
                s.upload_only,
                s.access_count,
                s.created_at,
                s.revoked_at,
                s.tenant_id,
                COALESCE(s.file_id, s.folder_id) AS "resource_id!",
                CASE
                    WHEN s.file_id IS NOT NULL THEN 'file'
                    ELSE 'folder'
                END AS "resource_type!",
                COALESCE(f.name, fo.name) AS "resource_name!"
            FROM shares s
            LEFT JOIN files f ON f.id = s.file_id
            LEFT JOIN folders fo ON fo.id = s.folder_id
            WHERE s.created_by = $1
              AND s.recipient_user_id IS NULL
              AND s.recipient_group_id IS NULL
              AND s.revoked_at IS NULL
            ORDER BY s.created_at DESC
            "#,
            user_id
        )
        .fetch_all(&self.pool)
        .await?;

        let mut shares = Vec::with_capacity(rows.len());
        for row in rows {
            let permissions = permission_from_db_value(&row.permissions)?;

            shares.push(OwnedPublicShare {
                share: Share {
                    id: row.id,
                    file_id: row.file_id,
                    folder_id: row.folder_id,
                    share_token: row.share_token,
                    recipient_user_id: row.recipient_user_id,
                    recipient_group_id: row.recipient_group_id,
                    created_by: row.created_by,
                    permissions,
                    password_hash: row.password_hash,
                    expires_at: row.expires_at,
                    upload_only: row.upload_only,
                    access_count: row.access_count,
                    created_at: row.created_at,
                    revoked_at: row.revoked_at,
                    tenant_id: row.tenant_id,
                },
                resource_id: row.resource_id,
                resource_type: row.resource_type,
                resource_name: row.resource_name,
            });
        }

        Ok(shares)
    }

    /// Get all active shares created by a specific user (public, user, and group shares).
    pub async fn get_user_all_shares(
        &self,
        user_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<OwnedPublicShare>> {
        let rows = sqlx::query!(
            r#"
            SELECT
                s.id,
                s.file_id,
                s.folder_id,
                s.share_token,
                s.recipient_user_id,
                s.recipient_group_id,
                s.created_by,
                s.permissions,
                s.password_hash,
                s.expires_at,
                s.upload_only,
                s.access_count,
                s.created_at,
                s.revoked_at,
                s.tenant_id,
                COALESCE(s.file_id, s.folder_id) AS "resource_id!",
                CASE
                    WHEN s.file_id IS NOT NULL THEN 'file'
                    ELSE 'folder'
                END AS "resource_type!",
                COALESCE(f.name, fo.name) AS "resource_name!"
            FROM shares s
            LEFT JOIN files f ON f.id = s.file_id
            LEFT JOIN folders fo ON fo.id = s.folder_id
            WHERE s.created_by = $1
              AND s.revoked_at IS NULL
            ORDER BY s.created_at DESC
            LIMIT $2 OFFSET $3
            "#,
            user_id,
            limit,
            offset
        )
        .fetch_all(&self.pool)
        .await?;

        let mut shares = Vec::with_capacity(rows.len());
        for row in rows {
            let permissions = permission_from_db_value(&row.permissions)?;

            shares.push(OwnedPublicShare {
                share: Share {
                    id: row.id,
                    file_id: row.file_id,
                    folder_id: row.folder_id,
                    share_token: row.share_token,
                    recipient_user_id: row.recipient_user_id,
                    recipient_group_id: row.recipient_group_id,
                    created_by: row.created_by,
                    permissions,
                    password_hash: row.password_hash,
                    expires_at: row.expires_at,
                    upload_only: row.upload_only,
                    access_count: row.access_count,
                    created_at: row.created_at,
                    revoked_at: row.revoked_at,
                    tenant_id: row.tenant_id,
                },
                resource_id: row.resource_id,
                resource_type: row.resource_type,
                resource_name: row.resource_name,
            });
        }

        Ok(shares)
    }

    /// Get access-log entries for a public share owned by a specific user.
    pub async fn get_public_share_access_log(
        &self,
        share_id: Uuid,
        owner_id: Uuid,
        limit: i64,
    ) -> Result<Vec<PublicShareAccessLogEntry>> {
        let rows = sqlx::query!(
            r#"
            SELECT
                sal.accessed_at,
                sal.action,
                sal.success,
                sal.ip_address,
                sal.user_agent,
                sal.actor_type,
                sal.actor_label,
                sal.share_session_id,
                sal.share_session_subject
            FROM share_access_log sal
            INNER JOIN shares s ON s.id = sal.share_id
            WHERE sal.share_id = $1
              AND s.created_by = $2
              AND s.recipient_user_id IS NULL
            ORDER BY sal.accessed_at DESC
            LIMIT $3
            "#,
            share_id,
            owner_id,
            limit
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|row| {
                Ok(PublicShareAccessLogEntry {
                    accessed_at: row.accessed_at,
                    action: row.action,
                    success: row.success,
                    ip_address: row.ip_address.map(|ip| ip.to_string()),
                    user_agent: row.user_agent,
                    actor_type: row.actor_type,
                    actor_label: row.actor_label,
                    share_session_id: row.share_session_id,
                    share_session_subject: row.share_session_subject,
                })
            })
            .collect()
    }

    /// Update a share's password, expiration, and permissions
    pub async fn update_share(&self, share: &Share) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE shares
            SET password_hash = $2, expires_at = $3, tenant_id = $4, permissions = $5
            WHERE id = $1 AND created_by = $6
            "#,
            share.id,
            share.password_hash,
            share.expires_at,
            share.tenant_id,
            Self::permission_to_db_value(share.permissions),
            share.created_by
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Revoke a share link (soft delete)
    pub async fn revoke_share(&self, share_id: Uuid, actor_id: Uuid) -> Result<()> {
        self.revoke_share_with_correlation(share_id, actor_id, None)
            .await
    }

    pub async fn revoke_share_with_correlation(
        &self,
        share_id: Uuid,
        actor_id: Uuid,
        correlation_id: Option<&str>,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let share = sqlx::query_as::<_, (Uuid, Option<Uuid>, Option<Uuid>, Uuid)>(
            "SELECT tenant_id, file_id, folder_id, created_by FROM shares WHERE id = $1 FOR UPDATE",
        )
        .bind(share_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((tenant_id, file_id, folder_id, _creator_id)) = share else {
            tx.rollback().await?;
            return Ok(());
        };
        let changed = sqlx::query(
            "UPDATE shares SET revoked_at = NOW() WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(share_id)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 1 {
            let (target_type, target_id) = if let Some(file_id) = file_id {
                ("file", file_id)
            } else if let Some(folder_id) = folder_id {
                ("folder", folder_id)
            } else {
                anyhow::bail!("share must reference a file or folder")
            };
            sqlx::query(
                "INSERT INTO admin_actions
                    (tenant_id, actor_id, actor_principal_id, action_type, target_type, target_id,
                     detail, correlation_id, outcome)
                 VALUES ($1, $2, $2, 'share.revoked', $3, $4, $5, $6, 'success')",
            )
            .bind(tenant_id)
            .bind(actor_id)
            .bind(target_type)
            .bind(target_id)
            .bind(serde_json::json!({ "share_id": share_id }))
            .bind(correlation_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;

        Ok(())
    }

    /// Increment share access count and update last_accessed_at
    pub async fn increment_share_access(&self, share_id: Uuid) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE shares
            SET access_count = access_count + 1, last_accessed_at = NOW()
            WHERE id = $1
            "#,
            share_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Log a share access attempt
    pub async fn log_share_access(&self, entry: ShareAccessLogEntry) -> Result<()> {
        // Validate IP address format before storage
        let validated_ip = entry
            .ip_address
            .and_then(|ip| ip.parse::<sqlx::types::ipnetwork::IpNetwork>().ok());

        sqlx::query!(
            r#"
            INSERT INTO share_access_log (
                share_id, ip_address, user_agent, action, success,
                actor_type, actor_label, share_session_id, share_session_subject
            )
            VALUES ($1, $2::inet, $3, $4, $5, $6, $7, $8, $9)
            "#,
            entry.share_id,
            validated_ip,
            entry.user_agent,
            entry.action,
            entry.success,
            entry.actor_type,
            entry.actor_label,
            entry.share_session_id,
            entry.share_session_subject
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// List all markdown files for a user across their entire library.
    pub async fn list_all_folders(&self, owner_id: Uuid, tenant_id: Uuid) -> Result<Vec<Folder>> {
        let folders = sqlx::query_as!(
            FolderRow,
            r#"
            SELECT id, name, path, parent_folder_id, owner_id, created_at, updated_at, starred_at, deleted_at, tenant_id,
                NULL::uuid[] as "ancestor_ids: _"
            FROM folders
            WHERE owner_id = $1
              AND tenant_id = $2
              AND deleted_at IS NULL
            ORDER BY path ASC
            "#,
            owner_id,
            tenant_id
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(folders.into_iter().map(FolderRow::into_domain).collect())
    }

    pub async fn list_all_markdown_files(
        &self,
        owner_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<File>> {
        let files = sqlx::query_as!(
            FileRow,
            r#"
            SELECT id, name, path, size, mime_type, content_hash, owner_id, parent_folder_id, current_version, created_at, modified_at, starred_at, deleted_at, tenant_id
            FROM files
            WHERE owner_id = $1
              AND tenant_id = $2
              AND deleted_at IS NULL
              AND (mime_type = 'text/markdown' OR name ILIKE '%.md')
            ORDER BY modified_at DESC
            "#,
            owner_id,
            tenant_id,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(files.into_iter().map(FileRow::into_domain).collect())
    }

    /// Find the organization (tenant) a group belongs to, if the group exists.
    pub async fn find_group_tenant_id(&self, group_id: Uuid) -> Result<Option<Uuid>> {
        let tenant_id = sqlx::query_scalar!(
            r#"
            SELECT tenant_id FROM user_groups WHERE id = $1
            "#,
            group_id
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(tenant_id)
    }

    /// Check if a user is a member of a group.
    pub async fn is_user_in_group(&self, user_id: Uuid, group_id: Uuid) -> Result<bool> {
        let exists = sqlx::query_scalar!(
            r#"
            SELECT EXISTS(
                SELECT 1 FROM group_members
                WHERE group_id = $1 AND user_id = $2
            ) as "exists!"
            "#,
            group_id,
            user_id
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(exists)
    }

    // -----------------------------------------------------------------
    // Vault sync
    // -----------------------------------------------------------------

    /// Obsidian is a trademark of Dynalist Inc. RustShare is not affiliated with,
    /// endorsed by, or sponsored by Obsidian.
    /// Create a new vault.
    pub async fn create_vault(&self, vault: &Vault) -> sqlx::Result<Vault> {
        sqlx::query!(
            r#"
            INSERT INTO vaults (id, tenant_id, owner_user_id, name, adapter, root_path, write_policy, server_rev, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
            vault.id,
            vault.tenant_id,
            vault.owner_user_id,
            vault.name,
            vault.adapter.to_string(),
            vault.root_path,
            vault.write_policy.to_string(),
            vault.server_rev,
            vault.created_at,
            vault.updated_at,
        )
        .execute(&self.pool)
        .await?;

        Ok(vault.clone())
    }

    /// Update an existing vault row.
    pub async fn update_vault(&self, vault: &Vault) -> sqlx::Result<Vault> {
        sqlx::query!(
            r#"
            UPDATE vaults
            SET name = $1, adapter = $2, root_path = $3, write_policy = $4, server_rev = $5, updated_at = $6
            WHERE id = $7 AND tenant_id = $8
            "#,
            vault.name,
            vault.adapter.to_string(),
            vault.root_path,
            vault.write_policy.to_string(),
            vault.server_rev,
            vault.updated_at,
            vault.id,
            vault.tenant_id,
        )
        .execute(&self.pool)
        .await?;
        Ok(vault.clone())
    }

    /// Update only the write policy for a vault, leaving server_rev untouched.
    pub async fn update_vault_write_policy(
        &self,
        vault_id: Uuid,
        tenant_id: Uuid,
        write_policy: &VaultWritePolicy,
        updated_at: DateTime<Utc>,
    ) -> sqlx::Result<Vault> {
        let vault = sqlx::query_as!(
            VaultRow,
            r#"
            UPDATE vaults
            SET write_policy = $1, updated_at = $2
            WHERE id = $3 AND tenant_id = $4
            RETURNING id, tenant_id, owner_user_id, name, adapter as "adapter: _", root_path, write_policy as "write_policy: _", server_rev, created_at, updated_at
            "#,
            write_policy.to_string(),
            updated_at,
            vault_id,
            tenant_id,
        )
        .fetch_one(&self.pool)
        .await?;
        vault.into_domain()
    }

    /// Find an existing WebUI device for a user/vault pair.
    pub async fn get_webui_device(
        &self,
        tenant_id: Uuid,
        user_id: Uuid,
        vault_id: Uuid,
    ) -> sqlx::Result<Option<VaultDevice>> {
        let device = sqlx::query_as!(
            VaultDeviceRow,
            r#"
            SELECT id, tenant_id, user_id, vault_id, device_name, client_type, client_version, last_sync_rev, revoked_at, created_at, last_seen_at
            FROM vault_devices
            WHERE tenant_id = $1 AND user_id = $2 AND vault_id = $3 AND client_type = 'web_ui' AND revoked_at IS NULL
            "#,
            tenant_id,
            user_id,
            vault_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(device.map(VaultDeviceRow::into_domain))
    }

    /// Create a WebUI device row for a vault.
    pub async fn create_webui_device(&self, device: &VaultDevice) -> sqlx::Result<VaultDevice> {
        sqlx::query!(
            r#"
            INSERT INTO vault_devices (id, tenant_id, user_id, vault_id, device_name, client_type, client_version, last_sync_rev, revoked_at, created_at, last_seen_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            ON CONFLICT DO NOTHING
            "#,
            device.id,
            device.tenant_id,
            device.user_id,
            device.vault_id,
            device.device_name,
            device.client_type,
            device.client_version,
            device.last_sync_rev,
            device.revoked_at,
            device.created_at,
            device.last_seen_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(device.clone())
    }

    /// Get a vault by ID.
    pub async fn get_vault(&self, vault_id: Uuid, tenant_id: Uuid) -> sqlx::Result<Option<Vault>> {
        let vault = sqlx::query_as!(
            VaultRow,
            r#"
            SELECT id, tenant_id, owner_user_id, name, adapter as "adapter: _", root_path, write_policy as "write_policy: _", server_rev, created_at, updated_at
            FROM vaults
            WHERE id = $1 AND tenant_id = $2
            "#,
            vault_id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;
        vault.map(VaultRow::into_domain).transpose()
    }

    /// List vaults for an owner within a tenant.
    pub async fn list_vaults(&self, tenant_id: Uuid, owner_id: Uuid) -> sqlx::Result<Vec<Vault>> {
        let vaults = sqlx::query_as!(
            VaultRow,
            r#"
            SELECT id, tenant_id, owner_user_id, name, adapter as "adapter: _", root_path, write_policy as "write_policy: _", server_rev, created_at, updated_at
            FROM vaults
            WHERE tenant_id = $1 AND owner_user_id = $2
            ORDER BY name ASC
            "#,
            tenant_id,
            owner_id
        )
        .fetch_all(&self.pool)
        .await?;
        vaults
            .into_iter()
            .map(VaultRow::into_domain)
            .collect::<sqlx::Result<Vec<_>>>()
    }

    /// Atomically increment the server revision of a vault.
    pub async fn increment_vault_rev(&self, vault_id: Uuid, tenant_id: Uuid) -> sqlx::Result<i64> {
        let row = sqlx::query!(
            r#"
            UPDATE vaults
            SET server_rev = server_rev + 1, updated_at = NOW()
            WHERE id = $1 AND tenant_id = $2
            RETURNING server_rev
            "#,
            vault_id,
            tenant_id
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(row.server_rev)
    }

    /// Get a file by vault ID and relative path.
    pub async fn get_vault_file(
        &self,
        vault_id: Uuid,
        relative_path: &str,
        tenant_id: Uuid,
    ) -> sqlx::Result<Option<VaultFile>> {
        let file = sqlx::query_as!(
            VaultFileRow,
            r#"
            SELECT id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            FROM vault_files
            WHERE vault_id = $1 AND relative_path = $2 AND tenant_id = $3 AND deleted = false
            "#,
            vault_id,
            relative_path,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(file.map(VaultFileRow::into_domain))
    }

    /// Get a file by vault ID and relative path, including tombstones.
    pub async fn get_vault_file_including_deleted(
        &self,
        vault_id: Uuid,
        relative_path: &str,
        tenant_id: Uuid,
    ) -> sqlx::Result<Option<VaultFile>> {
        let file = sqlx::query_as::<_, VaultFileRow>(
            r#"
            SELECT id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            FROM vault_files
            WHERE vault_id = $1 AND relative_path = $2 AND tenant_id = $3
            ORDER BY deleted ASC, server_rev DESC
            LIMIT 1
            "#,
        )
        .bind(vault_id)
        .bind(relative_path)
        .bind(tenant_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(file.map(VaultFileRow::into_domain))
    }

    /// List all files in a vault.
    pub async fn list_vault_files(
        &self,
        vault_id: Uuid,
        tenant_id: Uuid,
        limit: Option<i64>,
    ) -> sqlx::Result<Vec<VaultFile>> {
        let limit = limit.unwrap_or(i64::MAX);
        let files = sqlx::query_as!(
            VaultFileRow,
            r#"
            SELECT id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            FROM vault_files
            WHERE vault_id = $1 AND tenant_id = $2
            ORDER BY relative_path ASC
            LIMIT $3
            "#,
            vault_id,
            tenant_id,
            limit
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(files.into_iter().map(VaultFileRow::into_domain).collect())
    }

    /// Insert a new file in a vault.
    pub async fn insert_vault_file(&self, file: &VaultFile) -> sqlx::Result<VaultFile> {
        let row = sqlx::query!(
            r#"
            INSERT INTO vault_files (id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            file.id,
            file.tenant_id,
            file.vault_id,
            file.relative_path,
            file.content_type,
            file.sha256,
            file.size,
            file.server_rev,
            file.mtime_client,
            file.mtime_server,
            file.deleted,
            file.deleted_at,
            file.last_writer_device_id,
            file.created_at,
            file.updated_at,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(VaultFile {
            id: row.id,
            tenant_id: row.tenant_id,
            vault_id: row.vault_id,
            relative_path: row.relative_path,
            content_type: row.content_type,
            sha256: row.sha256,
            size: row.size,
            server_rev: row.server_rev,
            mtime_client: row.mtime_client,
            mtime_server: row.mtime_server,
            deleted: row.deleted,
            deleted_at: row.deleted_at,
            last_writer_device_id: row.last_writer_device_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    /// Insert a new file atomically, incrementing the vault revision in the
    /// same transaction so the revision cannot leak on conflict.
    pub async fn insert_vault_file_atomic(&self, file: &VaultFile) -> sqlx::Result<VaultFile> {
        let mut tx = self.pool.begin().await?;

        let rev_row = sqlx::query!(
            r#"
            UPDATE vaults SET server_rev = server_rev + 1, updated_at = NOW()
            WHERE id = $1 AND tenant_id = $2
            RETURNING server_rev
            "#,
            file.vault_id,
            file.tenant_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        let row = sqlx::query!(
            r#"
            INSERT INTO vault_files (id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            file.id,
            file.tenant_id,
            file.vault_id,
            file.relative_path,
            file.content_type,
            file.sha256,
            file.size,
            rev_row.server_rev,
            file.mtime_client,
            file.mtime_server,
            file.deleted,
            file.deleted_at,
            file.last_writer_device_id,
            file.created_at,
            file.updated_at,
        )
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(VaultFile {
            id: row.id,
            tenant_id: row.tenant_id,
            vault_id: row.vault_id,
            relative_path: row.relative_path,
            content_type: row.content_type,
            sha256: row.sha256,
            size: row.size,
            server_rev: row.server_rev,
            mtime_client: row.mtime_client,
            mtime_server: row.mtime_server,
            deleted: row.deleted,
            deleted_at: row.deleted_at,
            last_writer_device_id: row.last_writer_device_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    /// Upsert a file in a vault.
    pub async fn upsert_vault_file(&self, file: &VaultFile) -> sqlx::Result<VaultFile> {
        let row = sqlx::query!(
            r#"
            INSERT INTO vault_files (id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            ON CONFLICT (vault_id, relative_path) WHERE deleted_at IS NULL DO UPDATE SET
                content_type = EXCLUDED.content_type,
                sha256 = EXCLUDED.sha256,
                size = EXCLUDED.size,
                server_rev = EXCLUDED.server_rev,
                mtime_client = EXCLUDED.mtime_client,
                mtime_server = EXCLUDED.mtime_server,
                deleted = EXCLUDED.deleted,
                deleted_at = EXCLUDED.deleted_at,
                last_writer_device_id = EXCLUDED.last_writer_device_id,
                updated_at = EXCLUDED.updated_at
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            file.id,
            file.tenant_id,
            file.vault_id,
            file.relative_path,
            file.content_type,
            file.sha256,
            file.size,
            file.server_rev,
            file.mtime_client,
            file.mtime_server,
            file.deleted,
            file.deleted_at,
            file.last_writer_device_id,
            file.created_at,
            file.updated_at,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(VaultFile {
            id: row.id,
            tenant_id: row.tenant_id,
            vault_id: row.vault_id,
            relative_path: row.relative_path,
            content_type: row.content_type,
            sha256: row.sha256,
            size: row.size,
            server_rev: row.server_rev,
            mtime_client: row.mtime_client,
            mtime_server: row.mtime_server,
            deleted: row.deleted,
            deleted_at: row.deleted_at,
            last_writer_device_id: row.last_writer_device_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    /// Update an existing vault file ONLY if its current server_rev matches base_rev.
    /// Returns true if updated, false if the revision didn't match (conflict).
    pub async fn update_vault_file_conditional(
        &self,
        file: &VaultFile,
        base_server_rev: i64,
    ) -> sqlx::Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE vault_files
            SET sha256 = $1, size = $2, server_rev = $3, mtime_server = NOW(),
                updated_at = NOW(), last_writer_device_id = $4, content_type = $5
            WHERE vault_id = $6 AND relative_path = $7 AND tenant_id = $8
              AND server_rev = $9 AND deleted = false
            "#,
            file.sha256,
            file.size,
            file.server_rev,
            file.last_writer_device_id,
            file.content_type,
            file.vault_id,
            file.relative_path,
            file.tenant_id,
            base_server_rev,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Atomically increment vault revision and update an existing file ONLY if
    /// its current server_rev matches base_server_rev.  Returns the updated
    /// file on success, or `None` if the revision did not match.
    pub async fn update_vault_file_conditional_atomic(
        &self,
        file: &VaultFile,
        base_server_rev: i64,
    ) -> sqlx::Result<Option<VaultFile>> {
        let mut tx = self.pool.begin().await?;

        let rev_row = sqlx::query!(
            r#"
            UPDATE vaults SET server_rev = server_rev + 1, updated_at = NOW()
            WHERE id = $1 AND tenant_id = $2
            RETURNING server_rev
            "#,
            file.vault_id,
            file.tenant_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        let row = sqlx::query!(
            r#"
            UPDATE vault_files
            SET sha256 = $1, size = $2, server_rev = $3, mtime_server = NOW(),
                updated_at = NOW(), last_writer_device_id = $4, content_type = $5
            WHERE vault_id = $6 AND relative_path = $7 AND tenant_id = $8
              AND server_rev = $9 AND deleted = false
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            file.sha256,
            file.size,
            rev_row.server_rev,
            file.last_writer_device_id,
            file.content_type,
            file.vault_id,
            file.relative_path,
            file.tenant_id,
            base_server_rev,
        )
        .fetch_optional(&mut *tx)
        .await?;

        match row {
            Some(r) => {
                tx.commit().await?;
                Ok(Some(VaultFile {
                    id: r.id,
                    tenant_id: r.tenant_id,
                    vault_id: r.vault_id,
                    relative_path: r.relative_path,
                    content_type: r.content_type,
                    sha256: r.sha256,
                    size: r.size,
                    server_rev: r.server_rev,
                    mtime_client: r.mtime_client,
                    mtime_server: r.mtime_server,
                    deleted: r.deleted,
                    deleted_at: r.deleted_at,
                    last_writer_device_id: r.last_writer_device_id,
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                }))
            }
            None => {
                tx.rollback().await?;
                Ok(None)
            }
        }
    }

    /// Atomically increment vault revision and update an existing file ONLY if
    /// the vault's write_policy is `web_editing_enabled` and the file's current
    /// server_rev matches base_server_rev.
    pub async fn update_vault_file_conditional_atomic_for_webui(
        &self,
        file: &VaultFile,
        base_server_rev: i64,
    ) -> Result<Option<VaultFile>, VaultSyncError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| VaultSyncError::Database(e.to_string()))?;

        let rev_row = sqlx::query!(
            r#"
            UPDATE vaults SET server_rev = server_rev + 1, updated_at = NOW()
            WHERE id = $1 AND tenant_id = $2 AND write_policy = 'web_editing_enabled'
            RETURNING server_rev
            "#,
            file.vault_id,
            file.tenant_id,
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| VaultSyncError::Database(e.to_string()))?;

        let Some(rev_row) = rev_row else {
            tx.rollback()
                .await
                .map_err(|e| VaultSyncError::Database(e.to_string()))?;
            return Err(VaultSyncError::WritePolicyDenied {
                policy: "web_editing_enabled".to_string(),
            });
        };

        let row = sqlx::query!(
            r#"
            UPDATE vault_files
            SET sha256 = $1, size = $2, server_rev = $3, mtime_server = NOW(),
                updated_at = NOW(), last_writer_device_id = $4, content_type = $5
            WHERE vault_id = $6 AND relative_path = $7 AND tenant_id = $8
              AND server_rev = $9 AND deleted = false
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            file.sha256,
            file.size,
            rev_row.server_rev,
            file.last_writer_device_id,
            file.content_type,
            file.vault_id,
            file.relative_path,
            file.tenant_id,
            base_server_rev,
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| VaultSyncError::Database(e.to_string()))?;

        match row {
            Some(r) => {
                tx.commit()
                    .await
                    .map_err(|e| VaultSyncError::Database(e.to_string()))?;
                Ok(Some(VaultFile {
                    id: r.id,
                    tenant_id: r.tenant_id,
                    vault_id: r.vault_id,
                    relative_path: r.relative_path,
                    content_type: r.content_type,
                    sha256: r.sha256,
                    size: r.size,
                    server_rev: r.server_rev,
                    mtime_client: r.mtime_client,
                    mtime_server: r.mtime_server,
                    deleted: r.deleted,
                    deleted_at: r.deleted_at,
                    last_writer_device_id: r.last_writer_device_id,
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                }))
            }
            None => {
                tx.rollback()
                    .await
                    .map_err(|e| VaultSyncError::Database(e.to_string()))?;
                Ok(None)
            }
        }
    }

    /// Tombstone (soft-delete) a file in a vault.
    pub async fn tombstone_vault_file(
        &self,
        vault_id: Uuid,
        relative_path: &str,
        tenant_id: Uuid,
        new_rev: i64,
        device_id: &str,
    ) -> Result<VaultFile> {
        let row = sqlx::query!(
            r#"
            UPDATE vault_files
            SET deleted = true, deleted_at = NOW(), server_rev = $4, last_writer_device_id = $5, updated_at = NOW()
            WHERE vault_id = $1 AND relative_path = $2 AND tenant_id = $3
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            vault_id,
            relative_path,
            tenant_id,
            new_rev,
            device_id,
        )
        .fetch_optional(&self.pool)
        .await?;

        let row = match row {
            Some(r) => r,
            None => return Err(VaultFileStoreError::NotFound.into()),
        };

        Ok(VaultFile {
            id: row.id,
            tenant_id: row.tenant_id,
            vault_id: row.vault_id,
            relative_path: row.relative_path,
            content_type: row.content_type,
            sha256: row.sha256,
            size: row.size,
            server_rev: row.server_rev,
            mtime_client: row.mtime_client,
            mtime_server: row.mtime_server,
            deleted: row.deleted,
            deleted_at: row.deleted_at,
            last_writer_device_id: row.last_writer_device_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    /// Tombstone a vault file ONLY if its current server_rev matches base_rev.
    /// Returns true if tombstoned, false if revision didn't match.
    pub async fn tombstone_vault_file_conditional(
        &self,
        vault_id: Uuid,
        relative_path: &str,
        tenant_id: Uuid,
        base_server_rev: i64,
        new_rev: i64,
        device_id: &str,
    ) -> sqlx::Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE vault_files
            SET deleted = true, deleted_at = NOW(), server_rev = $1,
                last_writer_device_id = $2, updated_at = NOW()
            WHERE vault_id = $3 AND relative_path = $4 AND tenant_id = $5
              AND server_rev = $6 AND deleted = false
            "#,
            new_rev,
            device_id,
            vault_id,
            relative_path,
            tenant_id,
            base_server_rev,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Atomically increment vault revision and tombstone a file ONLY if its
    /// current server_rev matches base_server_rev.  Returns the updated file
    /// on success, or `None` if the revision did not match.
    pub async fn tombstone_vault_file_conditional_atomic(
        &self,
        vault_id: Uuid,
        relative_path: &str,
        tenant_id: Uuid,
        base_server_rev: i64,
        device_id: &str,
    ) -> sqlx::Result<Option<VaultFile>> {
        let mut tx = self.pool.begin().await?;

        let rev_row = sqlx::query!(
            r#"
            UPDATE vaults SET server_rev = server_rev + 1, updated_at = NOW()
            WHERE id = $1 AND tenant_id = $2
            RETURNING server_rev
            "#,
            vault_id,
            tenant_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        let row = sqlx::query!(
            r#"
            UPDATE vault_files
            SET deleted = true, deleted_at = NOW(), server_rev = $1,
                last_writer_device_id = $2, updated_at = NOW()
            WHERE vault_id = $3 AND relative_path = $4 AND tenant_id = $5
              AND server_rev = $6 AND deleted = false
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            rev_row.server_rev,
            device_id,
            vault_id,
            relative_path,
            tenant_id,
            base_server_rev,
        )
        .fetch_optional(&mut *tx)
        .await?;

        match row {
            Some(r) => {
                tx.commit().await?;
                Ok(Some(VaultFile {
                    id: r.id,
                    tenant_id: r.tenant_id,
                    vault_id: r.vault_id,
                    relative_path: r.relative_path,
                    content_type: r.content_type,
                    sha256: r.sha256,
                    size: r.size,
                    server_rev: r.server_rev,
                    mtime_client: r.mtime_client,
                    mtime_server: r.mtime_server,
                    deleted: r.deleted,
                    deleted_at: r.deleted_at,
                    last_writer_device_id: r.last_writer_device_id,
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                }))
            }
            None => {
                tx.rollback().await?;
                Ok(None)
            }
        }
    }

    /// Rename a file within a vault.
    pub async fn rename_vault_file(
        &self,
        vault_id: Uuid,
        old_path: &str,
        new_path: &str,
        tenant_id: Uuid,
        new_rev: i64,
        device_id: &str,
    ) -> Result<VaultFile> {
        let mut tx = self.pool.begin().await?;

        // Check if an active file already exists at the destination path
        let existing = sqlx::query!(
            r#"SELECT id FROM vault_files WHERE vault_id = $1 AND relative_path = $2 AND tenant_id = $3 AND deleted = false"#,
            vault_id,
            new_path,
            tenant_id
        )
        .fetch_optional(&mut *tx)
        .await?;

        if existing.is_some() {
            tx.rollback().await?;
            return Err(VaultFileStoreError::DestinationExists.into());
        }

        // Update the old row to the new path
        let row = sqlx::query!(
            r#"
            UPDATE vault_files
            SET relative_path = $4, server_rev = $5, last_writer_device_id = $6, updated_at = NOW()
            WHERE vault_id = $1 AND relative_path = $2 AND tenant_id = $3
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            vault_id,
            old_path,
            tenant_id,
            new_path,
            new_rev,
            device_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(VaultFile {
            id: row.id,
            tenant_id: row.tenant_id,
            vault_id: row.vault_id,
            relative_path: row.relative_path,
            content_type: row.content_type,
            sha256: row.sha256,
            size: row.size,
            server_rev: row.server_rev,
            mtime_client: row.mtime_client,
            mtime_server: row.mtime_server,
            deleted: row.deleted,
            deleted_at: row.deleted_at,
            last_writer_device_id: row.last_writer_device_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    /// Rename a vault file ONLY if its current server_rev matches base_rev.
    /// Returns `true` if renamed, `false` if revision didn't match.
    /// Returns `Err(VaultFileStoreError::DestinationExists)` if destination already exists.
    #[allow(clippy::too_many_arguments)]
    pub async fn rename_vault_file_conditional(
        &self,
        vault_id: Uuid,
        old_path: &str,
        new_path: &str,
        tenant_id: Uuid,
        base_server_rev: i64,
        new_rev: i64,
        device_id: &str,
    ) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;

        // First check destination does NOT exist (active file)
        let existing = sqlx::query!(
            r#"SELECT 1 as one FROM vault_files WHERE vault_id = $1 AND relative_path = $2 AND tenant_id = $3 AND deleted = false"#,
            vault_id,
            new_path,
            tenant_id,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if existing.is_some() {
            tx.rollback().await?;
            return Err(VaultFileStoreError::DestinationExists.into());
        }

        let result = sqlx::query!(
            r#"
            UPDATE vault_files
            SET relative_path = $1, server_rev = $2, last_writer_device_id = $3, updated_at = NOW()
            WHERE vault_id = $4 AND relative_path = $5 AND tenant_id = $6
              AND server_rev = $7 AND deleted = false
            "#,
            new_path,
            new_rev,
            device_id,
            vault_id,
            old_path,
            tenant_id,
            base_server_rev,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(result.rows_affected() > 0)
    }

    /// Atomically increment vault revision and rename a file ONLY if its
    /// current server_rev matches base_server_rev.  Returns the updated file
    /// on success, or `None` if the revision did not match.
    /// Returns `Err(VaultFileStoreError::DestinationExists)` if destination
    /// already occupied by an active file.
    pub async fn rename_vault_file_conditional_atomic(
        &self,
        vault_id: Uuid,
        old_path: &str,
        new_path: &str,
        tenant_id: Uuid,
        base_server_rev: i64,
        device_id: &str,
    ) -> anyhow::Result<Option<VaultFile>> {
        let mut tx = self.pool.begin().await?;

        let existing = sqlx::query!(
            r#"SELECT 1 as one FROM vault_files WHERE vault_id = $1 AND relative_path = $2 AND tenant_id = $3 AND deleted = false"#,
            vault_id,
            new_path,
            tenant_id,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if existing.is_some() {
            tx.rollback().await?;
            return Err(VaultFileStoreError::DestinationExists.into());
        }

        let rev_row = sqlx::query!(
            r#"
            UPDATE vaults SET server_rev = server_rev + 1, updated_at = NOW()
            WHERE id = $1 AND tenant_id = $2
            RETURNING server_rev
            "#,
            vault_id,
            tenant_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        let row = sqlx::query!(
            r#"
            UPDATE vault_files
            SET relative_path = $1, server_rev = $2, last_writer_device_id = $3, updated_at = NOW()
            WHERE vault_id = $4 AND relative_path = $5 AND tenant_id = $6
              AND server_rev = $7 AND deleted = false
            RETURNING id, tenant_id, vault_id, relative_path, content_type, sha256, size, server_rev, mtime_client, mtime_server, deleted, deleted_at, last_writer_device_id, created_at, updated_at
            "#,
            new_path,
            rev_row.server_rev,
            device_id,
            vault_id,
            old_path,
            tenant_id,
            base_server_rev,
        )
        .fetch_optional(&mut *tx)
        .await?;

        match row {
            Some(r) => {
                tx.commit().await?;
                Ok(Some(VaultFile {
                    id: r.id,
                    tenant_id: r.tenant_id,
                    vault_id: r.vault_id,
                    relative_path: r.relative_path,
                    content_type: r.content_type,
                    sha256: r.sha256,
                    size: r.size,
                    server_rev: r.server_rev,
                    mtime_client: r.mtime_client,
                    mtime_server: r.mtime_server,
                    deleted: r.deleted,
                    deleted_at: r.deleted_at,
                    last_writer_device_id: r.last_writer_device_id,
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                }))
            }
            None => {
                tx.rollback().await?;
                Ok(None)
            }
        }
    }

    /// Register a new device for vault sync.
    pub async fn create_vault_device(&self, device: &VaultDevice) -> sqlx::Result<VaultDevice> {
        sqlx::query!(
            r#"
            INSERT INTO vault_devices (id, tenant_id, user_id, vault_id, device_name, client_type, client_version, last_sync_rev, revoked_at, created_at, last_seen_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
            device.id,
            device.tenant_id,
            device.user_id,
            device.vault_id,
            device.device_name,
            device.client_type,
            device.client_version,
            device.last_sync_rev,
            device.revoked_at,
            device.created_at,
            device.last_seen_at,
        )
        .execute(&self.pool)
        .await?;

        Ok(device.clone())
    }

    /// Get a device by its ID string.
    pub async fn get_vault_device(
        &self,
        device_id: &str,
        tenant_id: Uuid,
    ) -> sqlx::Result<Option<VaultDevice>> {
        let id = Uuid::parse_str(device_id).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;

        let device = sqlx::query_as!(
            VaultDeviceRow,
            r#"
            SELECT id, tenant_id, user_id, vault_id, device_name, client_type, client_version, last_sync_rev, revoked_at, created_at, last_seen_at
            FROM vault_devices
            WHERE id = $1 AND tenant_id = $2
            "#,
            id,
            tenant_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(device.map(VaultDeviceRow::into_domain))
    }

    /// Bind a device to a vault.
    pub async fn bind_vault_device_to_vault(
        &self,
        device_id: &str,
        tenant_id: Uuid,
        vault_id: Uuid,
    ) -> sqlx::Result<VaultDevice> {
        let id = Uuid::parse_str(device_id).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;

        let device = sqlx::query_as::<_, VaultDeviceRow>(
            r#"
            UPDATE vault_devices
            SET vault_id = $3, last_seen_at = NOW()
            WHERE id = $1 AND tenant_id = $2 AND revoked_at IS NULL AND (vault_id IS NULL OR vault_id = $3)
            RETURNING id, tenant_id, user_id, vault_id, device_name, client_type, client_version, last_sync_rev, revoked_at, created_at, last_seen_at
            "#,
        )
        .bind(id)
        .bind(tenant_id)
        .bind(vault_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(device.into_domain())
    }

    /// Revoke a device.
    pub async fn revoke_vault_device(&self, device_id: Uuid, tenant_id: Uuid) -> sqlx::Result<()> {
        let result = sqlx::query!(
            r#"
            UPDATE vault_devices
            SET revoked_at = NOW()
            WHERE id = $1 AND tenant_id = $2
            "#,
            device_id,
            tenant_id
        )
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Update the last_seen_at timestamp for a device.
    pub async fn update_vault_device_last_seen(
        &self,
        device_id: &str,
        tenant_id: Uuid,
    ) -> sqlx::Result<()> {
        let id = Uuid::parse_str(device_id).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;

        let result = sqlx::query!(
            r#"
            UPDATE vault_devices
            SET last_seen_at = NOW()
            WHERE id = $1 AND tenant_id = $2 AND revoked_at IS NULL
            "#,
            id,
            tenant_id
        )
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Update the last_seen_at timestamp of a vault device to an explicit value.
    pub async fn update_vault_device_last_seen_at(
        &self,
        device_id: Uuid,
        last_seen_at: DateTime<Utc>,
    ) -> sqlx::Result<()> {
        sqlx::query!(
            r#"
            UPDATE vault_devices
            SET last_seen_at = $1
            WHERE id = $2
            "#,
            last_seen_at,
            device_id,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lazily materialize the implicit `internal` calendar source for a user.
    ///
    /// Idempotent via the partial unique index on `(tenant_id, owner_id)`.
    pub async fn ensure_internal_calendar_source(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
    ) -> Result<CalendarSource> {
        let row = sqlx::query_as!(
            CalendarSourceRow,
            r#"
            INSERT INTO calendar_sources (tenant_id, owner_id, kind, display_name)
            VALUES ($1, $2, 'internal', 'Calendar')
            ON CONFLICT (tenant_id, owner_id)
                WHERE kind = 'internal' AND deleted_at IS NULL
            DO NOTHING
            RETURNING
                id, tenant_id, owner_id, kind, display_name, external_account,
                external_calendar_id, refresh_token_enc, access_token_enc,
                access_token_expires_at, scopes, is_enabled, last_synced_at,
                last_error, status, deleted_at, created_at, updated_at
            "#,
            tenant_id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        match row {
            Some(source) => Ok(source.into_domain()),
            None => self.get_internal_calendar_source(tenant_id, owner_id).await,
        }
    }
    async fn get_internal_calendar_source(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
    ) -> Result<CalendarSource> {
        let row = sqlx::query_as!(
            CalendarSourceRow,
            r#"
            SELECT
                id, tenant_id, owner_id, kind, display_name, external_account,
                external_calendar_id, refresh_token_enc, access_token_enc,
                access_token_expires_at, scopes, is_enabled, last_synced_at,
                last_error, status, deleted_at, created_at, updated_at
            FROM calendar_sources
            WHERE tenant_id = $1 AND owner_id = $2 AND kind = 'internal'
              AND deleted_at IS NULL
            "#,
            tenant_id,
            owner_id
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into_domain())
    }

    /// List all active calendar sources for a user, internal source first.
    pub async fn list_calendar_sources(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
    ) -> Result<Vec<CalendarSource>> {
        let rows = sqlx::query_as!(
            CalendarSourceRow,
            r#"
            SELECT
                id, tenant_id, owner_id, kind, display_name, external_account,
                external_calendar_id, refresh_token_enc, access_token_enc,
                access_token_expires_at, scopes, is_enabled, last_synced_at,
                last_error, status, deleted_at, created_at, updated_at
            FROM calendar_sources
            WHERE tenant_id = $1 AND owner_id = $2 AND deleted_at IS NULL
            ORDER BY (kind = 'internal') DESC, created_at ASC
            "#,
            tenant_id,
            owner_id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(CalendarSourceRow::into_domain)
            .collect())
    }

    /// Find a calendar source by ID, scoped to the owning user.
    pub async fn get_calendar_source(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        id: Uuid,
    ) -> Result<Option<CalendarSource>> {
        let row = sqlx::query_as!(
            CalendarSourceRow,
            r#"
            SELECT
                id, tenant_id, owner_id, kind, display_name, external_account,
                external_calendar_id, refresh_token_enc, access_token_enc,
                access_token_expires_at, scopes, is_enabled, last_synced_at,
                last_error, status, deleted_at, created_at, updated_at
            FROM calendar_sources
            WHERE id = $1 AND tenant_id = $2 AND owner_id = $3 AND deleted_at IS NULL
            "#,
            id,
            tenant_id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(CalendarSourceRow::into_domain))
    }

    /// Create an `ical_import` source. Duplicate active rows are the caller's
    /// concern (the service returns 409 before calling this).
    pub async fn create_ical_import_source(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        display_name: &str,
    ) -> Result<CalendarSource> {
        let row = sqlx::query_as!(
            CalendarSourceRow,
            r#"
            INSERT INTO calendar_sources (tenant_id, owner_id, kind, display_name)
            VALUES ($1, $2, 'ical_import', $3)
            RETURNING
                id, tenant_id, owner_id, kind, display_name, external_account,
                external_calendar_id, refresh_token_enc, access_token_enc,
                access_token_expires_at, scopes, is_enabled, last_synced_at,
                last_error, status, deleted_at, created_at, updated_at
            "#,
            tenant_id,
            owner_id,
            display_name
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into_domain())
    }

    /// Update a calendar source's display name and enabled state.
    pub async fn update_calendar_source(&self, source: &CalendarSource) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE calendar_sources
            SET display_name = $2, is_enabled = $3, updated_at = now()
            WHERE id = $1 AND tenant_id = $4 AND owner_id = $5 AND deleted_at IS NULL
            "#,
            source.id,
            source.display_name,
            source.is_enabled,
            source.tenant_id,
            source.owner_id,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Soft-delete a calendar source, clear its stored tokens, and soft-delete
    /// every event mirrored from it. Returns `true` when a row was deleted.
    pub async fn soft_delete_calendar_source(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        id: Uuid,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_sources
            SET deleted_at = now(),
                refresh_token_enc = NULL,
                access_token_enc = NULL,
                access_token_expires_at = NULL,
                scopes = NULL,
                updated_at = now()
            WHERE id = $1 AND tenant_id = $2 AND owner_id = $3 AND deleted_at IS NULL
            "#,
            id,
            tenant_id,
            owner_id
        )
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query!(
            r#"
            UPDATE calendar_events
            SET deleted_at = now(), updated_at = now()
            WHERE source_id = $1 AND deleted_at IS NULL
            "#,
            id
        )
        .execute(&self.pool)
        .await?;
        Ok(true)
    }

    /// Insert a calendar event.
    pub async fn create_calendar_event(&self, event: &CalendarEvent) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        self.create_calendar_event_in_tx(&mut tx, event).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Insert a calendar event inside an existing transaction (so the caller
    /// can atomically publish an integration-outbox event, issue #315).
    pub async fn create_calendar_event_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        event: &CalendarEvent,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO calendar_events (
                id, tenant_id, owner_id, source_id, external_uid, external_etag,
                recurrence_id, title, description, location, starts_at, ends_at,
                all_day, original_date, timezone, rrule, status, read_only, raw,
                deleted_at, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                    $15, $16, $17, $18, $19, $20, $21, $22)
            "#,
            event.id,
            event.tenant_id,
            event.owner_id,
            event.source_id,
            event.external_uid,
            event.external_etag,
            event.recurrence_id,
            event.title,
            event.description,
            event.location,
            event.starts_at,
            event.ends_at,
            event.all_day,
            event.original_date,
            event.timezone,
            event.rrule,
            event.status,
            event.read_only,
            event.raw,
            event.deleted_at,
            event.created_at,
            event.updated_at,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Find a calendar event by ID, scoped to the owning user.
    pub async fn get_calendar_event(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        id: Uuid,
    ) -> Result<Option<CalendarEvent>> {
        let row = sqlx::query_as!(
            CalendarEventRow,
            r#"
            SELECT
                id, tenant_id, owner_id, source_id, external_uid, external_etag,
                recurrence_id, title, description, location, starts_at, ends_at,
                all_day, original_date, timezone, rrule, status, read_only, raw,
                deleted_at, created_at, updated_at
            FROM calendar_events
            WHERE id = $1 AND tenant_id = $2 AND owner_id = $3 AND deleted_at IS NULL
            "#,
            id,
            tenant_id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(CalendarEventRow::into_domain))
    }

    /// Load only events matching imported UIDs in one already-authorized
    /// destination, for the import preview's duplicate/update classification.
    pub async fn list_calendar_import_matches(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        source_id: Uuid,
        external_uids: &[String],
    ) -> Result<Vec<CalendarEvent>> {
        let events = sqlx::query_as::<_, CalendarEventRow>(
            r#"SELECT id, tenant_id, owner_id, source_id, external_uid, external_etag,
                      recurrence_id, title, description, location, starts_at, ends_at,
                      all_day, original_date, timezone, rrule, status, read_only, raw,
                      deleted_at, created_at, updated_at
               FROM calendar_events
               WHERE tenant_id = $1 AND owner_id = $2 AND source_id = $3
                 AND external_uid = ANY($4) AND recurrence_id IS NULL
                 AND deleted_at IS NULL"#,
        )
        .bind(tenant_id)
        .bind(owner_id)
        .bind(source_id)
        .bind(external_uids)
        .fetch_all(&self.pool)
        .await?;
        Ok(events
            .into_iter()
            .map(CalendarEventRow::into_domain)
            .collect())
    }

    /// Whether an active calendar event row exists with this ID **in the
    /// caller's tenant**, regardless of owner. Used to distinguish a foreign
    /// but same-tenant ID (404) from an already-deleted/never-existing one
    /// (idempotent delete success). Scoping to the tenant is what keeps the
    /// check from becoming a cross-tenant existence oracle.
    pub async fn calendar_event_exists_in_tenant(&self, tenant_id: Uuid, id: Uuid) -> Result<bool> {
        let exists = sqlx::query_scalar!(
            r#"SELECT EXISTS(SELECT 1 FROM calendar_events
                             WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL)"#,
            id,
            tenant_id,
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(exists.unwrap_or(false))
    }

    /// Update the mutable columns of a calendar event inside an existing
    /// transaction (atomic outbox publish, issue #315).
    ///
    /// Returns `true` when a live row was updated. A `false` result means the
    /// row was concurrently soft-deleted (or no longer belongs to the caller),
    /// so callers must skip publishing an `updated.v1` envelope rather than
    /// announce a change that did not happen.
    pub async fn update_calendar_event_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        event: &CalendarEvent,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_events
            SET title = $2, description = $3, location = $4, starts_at = $5,
                ends_at = $6, all_day = $7, original_date = $8, timezone = $9,
                rrule = $10, status = $11, updated_at = now()
            WHERE id = $1 AND tenant_id = $12 AND owner_id = $13 AND deleted_at IS NULL
            "#,
            event.id,
            event.title,
            event.description,
            event.location,
            event.starts_at,
            event.ends_at,
            event.all_day,
            event.original_date,
            event.timezone,
            event.rrule,
            event.status,
            event.tenant_id,
            event.owner_id,
        )
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Soft-delete a calendar event. Returns `true` when a row was deleted.
    pub async fn soft_delete_calendar_event(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        id: Uuid,
    ) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let deleted = self
            .soft_delete_calendar_event_in_tx(&mut tx, tenant_id, owner_id, id)
            .await?;
        tx.commit().await?;
        Ok(deleted)
    }

    /// Soft-delete a calendar event inside an existing transaction (atomic
    /// outbox publish, issue #315).
    pub async fn soft_delete_calendar_event_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        tenant_id: Uuid,
        owner_id: UserId,
        id: Uuid,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_events
            SET deleted_at = now(), updated_at = now()
            WHERE id = $1 AND tenant_id = $2 AND owner_id = $3 AND deleted_at IS NULL
            "#,
            id,
            tenant_id,
            owner_id
        )
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// List events for the range query: non-recurring events overlapping
    /// `[from, to)` plus every recurring master (for service-side expansion).
    /// Cancelled events are excluded unless requested, and events of disabled
    /// sources are excluded unless their source is explicitly requested.
    pub async fn list_calendar_events_in_range(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        source_ids: &[Uuid],
        include_cancelled: bool,
    ) -> Result<Vec<CalendarEvent>> {
        let rows = sqlx::query_as!(
            CalendarEventRow,
            r#"
            SELECT
                e.id, e.tenant_id, e.owner_id, e.source_id, e.external_uid,
                e.external_etag, e.recurrence_id, e.title, e.description,
                e.location, e.starts_at, e.ends_at, e.all_day, e.original_date,
                e.timezone, e.rrule, e.status, e.read_only, e.raw, e.deleted_at,
                e.created_at, e.updated_at
            FROM calendar_events e
            WHERE e.tenant_id = $1 AND e.owner_id = $2 AND e.deleted_at IS NULL
              AND ($5::bool OR e.status <> 'cancelled')
              AND (cardinality($6::uuid[]) = 0 OR e.source_id = ANY($6))
              AND (
                e.source_id = ANY($6)
                OR e.source_id IN (
                  SELECT s.id FROM calendar_sources s
                  WHERE s.owner_id = $2 AND s.is_enabled AND s.deleted_at IS NULL
                )
              )
              AND (
                e.rrule IS NOT NULL
                OR (e.starts_at < $4 AND e.ends_at > $3)
              )
            "#,
            tenant_id,
            owner_id,
            from,
            to,
            include_cancelled,
            source_ids
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(CalendarEventRow::into_domain)
            .collect())
    }

    /// Every recurring-event override visible to the caller, independently of
    /// the status/window filters applied by `list_calendar_events_in_range`.
    ///
    /// A cancelled or moved occurrence of a recurring master is stored as an
    /// override row (`recurrence_id IS NOT NULL`) that may fall outside the
    /// requested time window or carry `status = 'cancelled'`, so the range
    /// listing can return the master without its overrides. Expansion then
    /// renders a phantom occurrence for a cancelled/moved instance. This query
    /// returns the full `(source_id, external_uid, recurrence_id)` key set for
    /// the caller's own non-deleted mirrored rows (optionally restricted to
    /// `source_ids`; an empty slice means all enabled-or-requested sources,
    /// matching `list_calendar_events_in_range`'s own source disjunction),
    /// regardless of status and regardless of time window, so the service can
    /// suppress those occurrences.
    pub async fn list_calendar_event_overrides(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        source_ids: &[Uuid],
    ) -> Result<Vec<CalendarEventOverrideKey>> {
        let rows = sqlx::query_as!(
            CalendarEventOverrideKey,
            r#"
            SELECT
                e.source_id,
                e.external_uid AS "external_uid!",
                e.recurrence_id AS "recurrence_id!"
            FROM calendar_events e
            WHERE e.tenant_id = $1 AND e.owner_id = $2 AND e.deleted_at IS NULL
              AND e.external_uid IS NOT NULL
              AND e.recurrence_id IS NOT NULL
              AND (cardinality($3::uuid[]) = 0 OR e.source_id = ANY($3))
              AND (
                e.source_id = ANY($3)
                OR e.source_id IN (
                  SELECT s.id FROM calendar_sources s
                  WHERE s.owner_id = $2 AND s.is_enabled AND s.deleted_at IS NULL
                )
              )
            "#,
            tenant_id,
            owner_id,
            source_ids,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Insert a calendar import job with the uploaded file bytes so the
    /// worker can re-read them on every attempt.
    pub async fn create_calendar_import_job(
        &self,
        job: &CalendarImportJob,
        content: &[u8],
        preview_digest: Option<&str>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO calendar_import_jobs (
                id, tenant_id, owner_id, source_id, status, filename,
                size_bytes, content, preview_digest, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
            job.id,
            job.tenant_id,
            job.owner_id,
            job.source_id,
            job.status,
            job.filename,
            job.size_bytes,
            content,
            preview_digest,
            job.created_at,
            job.updated_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetch the uploaded .ics bytes for an import job.
    pub async fn get_calendar_import_job_content(&self, id: Uuid) -> Result<Option<Vec<u8>>> {
        let content = sqlx::query_scalar!(
            r#"SELECT content FROM calendar_import_jobs WHERE id = $1 AND deleted_at IS NULL"#,
            id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(content)
    }

    /// Expected destination snapshot for the confirmed import, when the job
    /// was created by the preview-and-confirm API.
    pub async fn get_calendar_import_job_preview_digest(&self, id: Uuid) -> Result<Option<String>> {
        let digest = sqlx::query_scalar::<_, Option<String>>(
            "SELECT preview_digest FROM calendar_import_jobs WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(digest.flatten())
    }

    /// List the most recent active import jobs for a user (bounded).
    pub async fn list_calendar_import_jobs_by_owner(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
    ) -> Result<Vec<CalendarImportJob>> {
        let rows = sqlx::query_as!(
            CalendarImportJobRow,
            r#"
            SELECT
                id, tenant_id, owner_id, source_id, status, filename, size_bytes,
                total_events, processed_events, failed_events, last_error, claim_token,
                started_at, completed_at, deleted_at, created_at, updated_at
            FROM calendar_import_jobs
            WHERE tenant_id = $1 AND owner_id = $2 AND deleted_at IS NULL
            ORDER BY created_at DESC
            LIMIT $3
            "#,
            tenant_id,
            owner_id,
            CALENDAR_IMPORT_JOBS_LIST_LIMIT
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(CalendarImportJobRow::into_domain)
            .collect())
    }

    /// Find an import job by ID, scoped to the owning user.
    pub async fn get_calendar_import_job(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        id: Uuid,
    ) -> Result<Option<CalendarImportJob>> {
        let row = sqlx::query_as!(
            CalendarImportJobRow,
            r#"
            SELECT
                id, tenant_id, owner_id, source_id, status, filename, size_bytes,
                total_events, processed_events, failed_events, last_error, claim_token,
                started_at, completed_at, deleted_at, created_at, updated_at
            FROM calendar_import_jobs
            WHERE id = $1 AND tenant_id = $2 AND owner_id = $3 AND deleted_at IS NULL
            "#,
            id,
            tenant_id,
            owner_id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(CalendarImportJobRow::into_domain))
    }

    /// Atomically claim the oldest pending calendar import job for
    /// processing. Only claims jobs whose source is enabled, whose tenant has
    /// the calendar module enabled, and whose job has not been soft-deleted.
    pub async fn claim_next_pending_calendar_import_job(
        &self,
    ) -> Result<Option<CalendarImportJob>> {
        let job = sqlx::query_as!(
            CalendarImportJobRow,
            r#"
            WITH target AS (
                SELECT j.id
                FROM calendar_import_jobs j
                JOIN calendar_sources s ON s.id = j.source_id
                JOIN application_enablements e
                  ON e.tenant_id = j.tenant_id
                 AND e.workspace_id = j.tenant_id
                 AND e.application_id = 'io.elembra.calendar'
                WHERE j.status = 'pending'
                  AND j.deleted_at IS NULL
                  AND s.deleted_at IS NULL
                  AND s.is_enabled = true
                  AND e.enabled = true
                  AND NOT EXISTS (
                    SELECT 1 FROM calendar_import_jobs running
                    WHERE running.source_id = j.source_id
                      AND running.status = 'running'
                      AND running.deleted_at IS NULL
                  )
                ORDER BY j.created_at ASC
                FOR UPDATE OF s, j SKIP LOCKED
                LIMIT 1
            ),
            updated AS (
                UPDATE calendar_import_jobs
                SET status = 'running', claim_token = gen_random_uuid(), started_at = NOW(), updated_at = NOW()
                FROM target
                WHERE calendar_import_jobs.id = target.id
                RETURNING calendar_import_jobs.*
            )
            SELECT
                id, tenant_id, owner_id, source_id, status, filename, size_bytes,
                total_events, processed_events, failed_events, last_error, claim_token,
                started_at, completed_at, deleted_at, created_at, updated_at
            FROM updated
            "#,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(job.map(CalendarImportJobRow::into_domain))
    }

    /// Reset running jobs whose heartbeat (`updated_at`) has gone stale,
    /// excluding jobs this worker is actively processing.
    pub async fn reset_stale_running_calendar_import_jobs(
        &self,
        stale_threshold: Duration,
        exclude_ids: &[Uuid],
    ) -> Result<u64> {
        let seconds = stale_threshold.as_secs_f64();
        let result = sqlx::query!(
            r#"
            UPDATE calendar_import_jobs
            SET status = 'pending', claim_token = NULL, started_at = NULL, last_error = 'stale running job reset by worker', updated_at = NOW()
            WHERE status = 'running'
              AND deleted_at IS NULL
              AND updated_at < NOW() - interval '1 second' * $1
              AND id != ALL($2)
            "#,
            seconds,
            exclude_ids,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Update the progress counters (and heartbeat) for an import job.
    pub async fn update_calendar_import_job_progress(
        &self,
        id: Uuid,
        claim_token: Uuid,
        total: i32,
        processed: i32,
        failed: i32,
        last_error: Option<&str>,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_import_jobs
            SET
                total_events = $3,
                processed_events = $4,
                failed_events = $5,
                last_error = $6,
                updated_at = NOW()
            WHERE id = $1 AND claim_token = $2 AND status = 'running' AND deleted_at IS NULL
            "#,
            id,
            claim_token,
            total,
            processed,
            failed,
            last_error
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Mark a running calendar import job as completed. Returns `true` only
    /// when the job was still running (a concurrent cancel wins).
    pub async fn mark_calendar_import_job_completed(
        &self,
        id: Uuid,
        claim_token: Uuid,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_import_jobs
            SET status = 'completed', claim_token = NULL, completed_at = NOW(), updated_at = NOW()
            WHERE id = $1 AND claim_token = $2 AND deleted_at IS NULL AND status = 'running'
            "#,
            id,
            claim_token
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Mark a calendar import job as failed with a bounded error sample.
    pub async fn mark_calendar_import_job_failed(
        &self,
        id: Uuid,
        claim_token: Uuid,
        error: &str,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_import_jobs
            SET status = 'failed', claim_token = NULL, last_error = $3, completed_at = NOW(), updated_at = NOW()
            WHERE id = $1 AND claim_token = $2 AND deleted_at IS NULL AND status = 'running'
            "#,
            id,
            claim_token,
            error
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Upsert by the selected import destination's external identity. Events
    /// in other sources are outside this key and cannot be overwritten.
    /// Unchanged re-imports do not bump timestamps; returns `true` for insert
    /// or content update.
    pub async fn upsert_calendar_imported_event(
        &self,
        job_id: Uuid,
        event: &CalendarEvent,
        claim_token: Uuid,
        total_events: i32,
    ) -> Result<Option<bool>> {
        let result = sqlx::query_as::<_, (bool, bool, bool)>(
            r#"
            WITH claim AS MATERIALIZED (
                SELECT id
                FROM calendar_import_jobs
                WHERE id = $1 AND claim_token = $2 AND source_id = $6
                  AND tenant_id = $4 AND owner_id = $5
                  AND status = 'running' AND deleted_at IS NULL
                FOR UPDATE
            ), upserted AS (
            INSERT INTO calendar_events (
                id, tenant_id, owner_id, source_id, external_uid, external_etag,
                recurrence_id, title, description, location, starts_at, ends_at,
                all_day, original_date, timezone, rrule, status, read_only, raw,
                deleted_at, created_at, updated_at
            )
            SELECT $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                   $17, $18, $19, $20, $21, $22, $23, $24
            FROM claim
            ON CONFLICT (source_id, external_uid, COALESCE(recurrence_id, ''))
                WHERE deleted_at IS NULL
            DO UPDATE SET
                title = EXCLUDED.title,
                description = EXCLUDED.description,
                location = EXCLUDED.location,
                starts_at = EXCLUDED.starts_at,
                ends_at = EXCLUDED.ends_at,
                all_day = EXCLUDED.all_day,
                original_date = EXCLUDED.original_date,
                timezone = EXCLUDED.timezone,
                rrule = EXCLUDED.rrule,
                status = EXCLUDED.status,
                updated_at = EXCLUDED.updated_at
            WHERE
                calendar_events.title IS DISTINCT FROM EXCLUDED.title
                OR calendar_events.description IS DISTINCT FROM EXCLUDED.description
                OR calendar_events.location IS DISTINCT FROM EXCLUDED.location
                OR calendar_events.starts_at IS DISTINCT FROM EXCLUDED.starts_at
                OR calendar_events.ends_at IS DISTINCT FROM EXCLUDED.ends_at
                OR calendar_events.all_day IS DISTINCT FROM EXCLUDED.all_day
                OR calendar_events.original_date IS DISTINCT FROM EXCLUDED.original_date
                OR calendar_events.timezone IS DISTINCT FROM EXCLUDED.timezone
                OR calendar_events.rrule IS DISTINCT FROM EXCLUDED.rrule
                OR calendar_events.status IS DISTINCT FROM EXCLUDED.status
            RETURNING id
            ), progress AS (
                UPDATE calendar_import_jobs
                SET total_events = $25, processed_events = processed_events + 1, updated_at = NOW()
                WHERE id = $1 AND claim_token = $2 AND status = 'running' AND deleted_at IS NULL
                RETURNING id
            )
            SELECT EXISTS(SELECT 1 FROM claim), EXISTS(SELECT 1 FROM progress),
                   EXISTS(SELECT 1 FROM upserted)
            "#,
        )
        .bind(job_id)
        .bind(claim_token)
        .bind(event.id)
        .bind(event.tenant_id)
        .bind(event.owner_id)
        .bind(event.source_id)
        .bind(&event.external_uid)
        .bind(&event.external_etag)
        .bind(&event.recurrence_id)
        .bind(&event.title)
        .bind(&event.description)
        .bind(&event.location)
        .bind(event.starts_at)
        .bind(event.ends_at)
        .bind(event.all_day)
        .bind(event.original_date)
        .bind(&event.timezone)
        .bind(&event.rrule)
        .bind(&event.status)
        .bind(event.read_only)
        .bind(&event.raw)
        .bind(event.deleted_at)
        .bind(event.created_at)
        .bind(event.updated_at)
        .bind(total_events)
        .fetch_one(&self.pool)
        .await?;
        Ok((result.0 && result.1).then_some(result.2))
    }

    /// Persist a single-use, user-bound OAuth state for the connect flow.
    pub async fn insert_calendar_oauth_state(
        &self,
        state: &str,
        tenant_id: Uuid,
        owner_id: UserId,
        kind: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO calendar_oauth_states (state, tenant_id, owner_id, kind, expires_at)
            VALUES ($1, $2, $3, $4, $5)
            "#,
            state,
            tenant_id,
            owner_id,
            kind,
            expires_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Validate-and-consume an OAuth state: deletes the row and returns it
    /// only when it exists and has not expired. Single-use by construction.
    pub async fn consume_calendar_oauth_state(
        &self,
        state: &str,
    ) -> Result<Option<CalendarOauthState>> {
        let row = sqlx::query_as!(
            CalendarOauthStateRow,
            r#"
            DELETE FROM calendar_oauth_states
            WHERE state = $1 AND expires_at > NOW()
            RETURNING state, tenant_id, owner_id, kind, expires_at, created_at
            "#,
            state,
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(CalendarOauthStateRow::into_domain))
    }

    /// Create (or token-refresh on reconnect of) an OAuth-backed external
    /// calendar source, and ensure its sync-state row exists with the source
    /// due immediately. The token columns carry AES-256-GCM ciphertext
    /// produced by the caller.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_oauth_calendar_source(
        &self,
        tenant_id: Uuid,
        owner_id: UserId,
        kind: &str,
        display_name: &str,
        external_account: &str,
        external_calendar_id: &str,
        refresh_token_enc: &str,
        access_token_enc: &str,
        access_token_expires_at: DateTime<Utc>,
        scopes: &str,
    ) -> Result<CalendarSource> {
        let source = sqlx::query_as!(
            CalendarSourceRow,
            r#"
            INSERT INTO calendar_sources (
                tenant_id, owner_id, kind, display_name, external_account,
                external_calendar_id, refresh_token_enc, access_token_enc,
                access_token_expires_at, scopes
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            ON CONFLICT (owner_id, kind, external_account, external_calendar_id)
                WHERE kind <> 'internal' AND deleted_at IS NULL
            DO UPDATE SET
                refresh_token_enc = EXCLUDED.refresh_token_enc,
                access_token_enc = EXCLUDED.access_token_enc,
                access_token_expires_at = EXCLUDED.access_token_expires_at,
                scopes = EXCLUDED.scopes,
                is_enabled = true,
                status = 'healthy',
                last_error = NULL,
                updated_at = now()
            RETURNING
                id, tenant_id, owner_id, kind, display_name, external_account,
                external_calendar_id, refresh_token_enc, access_token_enc,
                access_token_expires_at, scopes, is_enabled, last_synced_at,
                last_error, status, deleted_at, created_at, updated_at
            "#,
            tenant_id,
            owner_id,
            kind,
            display_name,
            external_account,
            external_calendar_id,
            refresh_token_enc,
            access_token_enc,
            access_token_expires_at,
            scopes,
        )
        .fetch_one(&self.pool)
        .await?;
        sqlx::query!(
            r#"
            INSERT INTO calendar_sync_states (source_id, next_sync_at)
            VALUES ($1, NOW())
            ON CONFLICT (source_id) DO UPDATE SET next_sync_at = NOW(), updated_at = now()
            "#,
            source.id,
        )
        .execute(&self.pool)
        .await?;
        Ok(source.into_domain())
    }

    /// Fetch the sync state row for a source, if any.
    pub async fn get_calendar_sync_state(
        &self,
        source_id: Uuid,
    ) -> Result<Option<CalendarSyncState>> {
        let row = sqlx::query_as!(
            CalendarSyncStateRow,
            r#"
            SELECT
                source_id, next_sync_at, locked_at, locked_by, cursor_kind,
                cursor_value, cursor_expires_at, last_synced_at, last_error,
                created_at, updated_at
            FROM calendar_sync_states
            WHERE source_id = $1
            "#,
            source_id,
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(CalendarSyncStateRow::into_domain))
    }

    /// Atomically claim the next due external source, acquiring the sync
    /// lease. `stale` bounds how recently another worker must have heartbeat
    /// a still-locked source before it becomes claimable again.
    pub async fn claim_due_calendar_source(
        &self,
        worker_id: &str,
        stale: Duration,
    ) -> Result<Option<CalendarSource>> {
        let stale_secs = stale.as_secs_f64();
        let source = sqlx::query_as!(
            CalendarSourceRow,
            r#"
            WITH target AS (
                SELECT s.id
                FROM calendar_sources s
                JOIN calendar_sync_states st ON st.source_id = s.id
                JOIN application_enablements e
                  ON e.tenant_id = s.tenant_id
                 AND e.workspace_id = s.tenant_id
                 AND e.application_id = 'io.elembra.calendar'
                WHERE s.is_enabled
                  AND s.deleted_at IS NULL
                  AND s.kind IN ('google', 'outlook')
                  AND e.enabled = true
                  AND st.next_sync_at <= NOW()
                  AND (st.locked_at IS NULL OR st.locked_at < NOW() - interval '1 second' * $1)
                ORDER BY st.next_sync_at ASC
                FOR UPDATE OF st SKIP LOCKED
                LIMIT 1
            ),
            updated AS (
                UPDATE calendar_sync_states
                SET locked_at = NOW(), locked_by = $2, updated_at = NOW()
                FROM target
                WHERE calendar_sync_states.source_id = target.id
                RETURNING calendar_sync_states.source_id
            )
            SELECT
                s.id, s.tenant_id, s.owner_id, s.kind, s.display_name,
                s.external_account, s.external_calendar_id, s.refresh_token_enc,
                s.access_token_enc, s.access_token_expires_at, s.scopes,
                s.is_enabled, s.last_synced_at, s.last_error, s.status,
                s.deleted_at, s.created_at, s.updated_at
            FROM calendar_sources s
            JOIN updated u ON u.source_id = s.id
            "#,
            stale_secs,
            worker_id,
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(source.map(CalendarSourceRow::into_domain))
    }

    /// Refresh the lease heartbeat for a claimed source. Returns `true` while
    /// the caller still holds the lease; `false` means the lease was lost
    /// (stale takeover) and the run must abort without writing status,
    /// watermark, or cursor, and without publishing.
    pub async fn heartbeat_calendar_source_lease(
        &self,
        source_id: Uuid,
        worker_id: &str,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_sync_states
            SET locked_at = NOW(), updated_at = NOW()
            WHERE source_id = $1 AND locked_by = $2
            "#,
            source_id,
            worker_id,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Release the sync lease and record the outcome of a run: the next due
    /// time, the (possibly nulled) cursor, the health status, and last-sync
    /// bookkeeping. `mark_synced` gates the `calendar_sources.last_synced_at`
    /// watermark so failed runs do not advance it; `status` is written in the
    /// same `calendar_sources` update (`None` leaves the current status alone).
    ///
    /// The whole write is lease-guarded and transactional: when the caller no
    /// longer owns the lease (`locked_by` no longer matches — a stale takeover
    /// handed the source to another worker) nothing is written and `Ok(false)`
    /// is returned. In particular the `calendar_sources` status/watermark
    /// update is skipped, so a worker that lost its lease cannot clobber the
    /// new lease holder's bookkeeping. The caller must not publish an imported
    /// event when this returns `Ok(false)`.
    #[allow(clippy::too_many_arguments)]
    pub async fn finish_calendar_source_sync(
        &self,
        source_id: Uuid,
        worker_id: &str,
        next_sync_at: DateTime<Utc>,
        cursor_kind: Option<&str>,
        cursor_value: Option<&str>,
        last_error: Option<&str>,
        status: Option<&str>,
        mark_synced: bool,
    ) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let lease = sqlx::query!(
            r#"
            UPDATE calendar_sync_states
            SET locked_at = NULL, locked_by = NULL, next_sync_at = $3,
                cursor_kind = $4, cursor_value = $5, last_error = $6,
                last_synced_at = NOW(), updated_at = NOW()
            WHERE source_id = $1 AND locked_by = $2
            "#,
            source_id,
            worker_id,
            next_sync_at,
            cursor_kind,
            cursor_value,
            last_error,
        )
        .execute(&mut *tx)
        .await?;
        if lease.rows_affected() == 0 {
            // Lost the lease: roll back and leave the source entirely to the
            // current holder (no status/watermark write, no cursor write).
            tx.rollback().await?;
            return Ok(false);
        }
        sqlx::query!(
            r#"
            UPDATE calendar_sources
            SET last_synced_at = CASE WHEN $4 THEN NOW() ELSE last_synced_at END,
                last_error = $2,
                status = COALESCE($3, status),
                updated_at = now()
            WHERE id = $1
            "#,
            source_id,
            last_error,
            status,
            mark_synced,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Release the sync lease for a run that did no work (a parked
    /// `auth_required` source) without recording any bookkeeping: it clears
    /// `locked_at`/`locked_by` and reschedules the source on the normal
    /// interval, but leaves the cursor, watermark, status, and last-error
    /// untouched. Lease-guarded, so a stale former holder cannot release the
    /// current holder's lease. Returns `false` when the lease was lost.
    pub async fn release_calendar_source_lease(
        &self,
        source_id: Uuid,
        worker_id: &str,
        next_sync_at: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_sync_states
            SET locked_at = NULL, locked_by = NULL, next_sync_at = $3, updated_at = NOW()
            WHERE source_id = $1 AND locked_by = $2
            "#,
            source_id,
            worker_id,
            next_sync_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Delete expired single-use OAuth states (abandoned consents); returns
    /// the number of rows reaped. Called periodically by the sync worker.
    pub async fn delete_expired_calendar_oauth_states(&self) -> Result<u64> {
        let result =
            sqlx::query!(r#"DELETE FROM calendar_oauth_states WHERE expires_at <= NOW()"#,)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected())
    }

    /// Ensure a sync-state row exists for a source (resync of a source whose
    /// row is missing, e.g. pre-worker data).
    pub async fn ensure_calendar_sync_state(&self, source_id: Uuid) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO calendar_sync_states (source_id, next_sync_at)
            VALUES ($1, NOW())
            ON CONFLICT (source_id) DO NOTHING
            "#,
            source_id,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Whether a source currently holds a live (non-stale) sync lease.
    pub async fn calendar_source_is_locked(
        &self,
        source_id: Uuid,
        stale: Duration,
    ) -> Result<bool> {
        let stale_secs = stale.as_secs_f64();
        let locked = sqlx::query_scalar!(
            r#"
            SELECT EXISTS(
                SELECT 1 FROM calendar_sync_states
                WHERE source_id = $1
                  AND locked_at IS NOT NULL
                  AND locked_at >= NOW() - interval '1 second' * $2
            )
            "#,
            source_id,
            stale_secs,
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(locked.unwrap_or(false))
    }

    /// Clear the stored cursor and force the source due now. Returns false
    /// when the source is lease-locked (the caller maps that to a 409).
    pub async fn force_calendar_source_resync(
        &self,
        source_id: Uuid,
        stale: Duration,
    ) -> Result<bool> {
        let stale_secs = stale.as_secs_f64();
        let result = sqlx::query!(
            r#"
            UPDATE calendar_sync_states
            SET cursor_kind = NULL, cursor_value = NULL, next_sync_at = NOW(),
                updated_at = NOW()
            WHERE source_id = $1
              AND (locked_at IS NULL OR locked_at < NOW() - interval '1 second' * $2)
            "#,
            source_id,
            stale_secs,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Persist a refreshed token pair (newer wins) after a refresh. A rotated
    /// refresh token overwrites the stored one; a provider that omits it keeps
    /// the existing ciphertext.
    ///
    /// Lease-guarded: the write only applies while `worker_id` still holds the
    /// source's sync lease (`calendar_sync_states.locked_by`). A stale former
    /// holder that lost its lease to a takeover must not overwrite the new
    /// holder's rotated refresh token with its own (older) rotation. Returns
    /// `false` when the lease was lost and nothing was written.
    pub async fn update_calendar_source_tokens(
        &self,
        source_id: Uuid,
        worker_id: &str,
        refresh_token_enc: Option<&str>,
        access_token_enc: &str,
        access_token_expires_at: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            UPDATE calendar_sources
            SET refresh_token_enc = COALESCE($3, refresh_token_enc),
                access_token_enc = $4,
                access_token_expires_at = $5,
                updated_at = now()
            WHERE id = $1
              AND EXISTS (
                SELECT 1 FROM calendar_sync_states st
                WHERE st.source_id = $1 AND st.locked_by = $2
              )
            "#,
            source_id,
            worker_id,
            refresh_token_enc,
            access_token_enc,
            access_token_expires_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Wipe stored tokens and set `auth_required` (disconnect).
    ///
    /// Lease-guarded: the wipe applies only while the source holds no live
    /// (non-stale) sync lease, using the same staleness threshold the worker
    /// uses. Folding the liveness check into the write makes check-and-wipe
    /// atomic — a worker that claimed the source between the caller's
    /// pre-check and this update wins, so an in-flight run's terminal status
    /// write cannot resurrect a source whose tokens were just wiped. Returns
    /// `false` when nothing was written (a live lease, or the row was
    /// concurrently soft-deleted); the caller maps that to a 409.
    pub async fn wipe_calendar_source_tokens(
        &self,
        source_id: Uuid,
        stale: Duration,
    ) -> Result<bool> {
        let stale_secs = stale.as_secs_f64();
        let result = sqlx::query!(
            r#"
            UPDATE calendar_sources
            SET refresh_token_enc = NULL, access_token_enc = NULL,
                access_token_expires_at = NULL, scopes = NULL,
                status = 'auth_required', updated_at = now()
            WHERE id = $1 AND deleted_at IS NULL
              AND NOT EXISTS (
                  SELECT 1 FROM calendar_sync_states st
                  WHERE st.source_id = $1
                    AND st.locked_at IS NOT NULL
                    AND st.locked_at >= NOW() - interval '1 second' * $2
              )
            "#,
            source_id,
            stale_secs,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Set the health status column on a source.
    pub async fn update_calendar_source_status(
        &self,
        source_id: Uuid,
        status: &str,
        last_error: Option<&str>,
    ) -> Result<()> {
        sqlx::query!(
            r#"
            UPDATE calendar_sources
            SET status = $2, last_error = $3, updated_at = now()
            WHERE id = $1
            "#,
            source_id,
            status,
            last_error,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Upsert one mirrored external event by
    /// `(source_id, external_uid, COALESCE(recurrence_id, ''))`.
    ///
    /// Returns `true` when a row was inserted or actually changed; `false` for
    /// an unchanged re-sync (the conflict path is guarded by an
    /// `IS DISTINCT FROM` comparison so `updated_at` is not bumped for a
    /// no-op). Sync callers count a successful call as one materialized event
    /// regardless of this flag (best-effort imported.v1 count).
    pub async fn upsert_calendar_synced_event(&self, event: &CalendarEvent) -> Result<bool> {
        let result = sqlx::query!(
            r#"
            INSERT INTO calendar_events (
                id, tenant_id, owner_id, source_id, external_uid, external_etag,
                recurrence_id, title, description, location, starts_at, ends_at,
                all_day, original_date, timezone, rrule, status, read_only, raw,
                deleted_at, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                    $15, $16, $17, $18, $19, $20, $21, $22)
            ON CONFLICT (source_id, external_uid, COALESCE(recurrence_id, ''))
                WHERE deleted_at IS NULL
            DO UPDATE SET
                external_etag = EXCLUDED.external_etag,
                title = EXCLUDED.title,
                description = EXCLUDED.description,
                location = EXCLUDED.location,
                starts_at = EXCLUDED.starts_at,
                ends_at = EXCLUDED.ends_at,
                all_day = EXCLUDED.all_day,
                original_date = EXCLUDED.original_date,
                timezone = EXCLUDED.timezone,
                rrule = EXCLUDED.rrule,
                status = EXCLUDED.status,
                updated_at = NOW()
            -- Update only on a real change so a no-op re-sync does not bump
            -- updated_at (spec §Sync loop); the import upsert uses the same
            -- IS DISTINCT FROM guard.
            WHERE calendar_events.external_etag IS DISTINCT FROM EXCLUDED.external_etag
               OR calendar_events.title IS DISTINCT FROM EXCLUDED.title
               OR calendar_events.description IS DISTINCT FROM EXCLUDED.description
               OR calendar_events.location IS DISTINCT FROM EXCLUDED.location
               OR calendar_events.starts_at IS DISTINCT FROM EXCLUDED.starts_at
               OR calendar_events.ends_at IS DISTINCT FROM EXCLUDED.ends_at
               OR calendar_events.all_day IS DISTINCT FROM EXCLUDED.all_day
               OR calendar_events.original_date IS DISTINCT FROM EXCLUDED.original_date
               OR calendar_events.timezone IS DISTINCT FROM EXCLUDED.timezone
               OR calendar_events.rrule IS DISTINCT FROM EXCLUDED.rrule
               OR calendar_events.status IS DISTINCT FROM EXCLUDED.status
            "#,
            event.id,
            event.tenant_id,
            event.owner_id,
            event.source_id,
            event.external_uid,
            event.external_etag,
            event.recurrence_id,
            event.title,
            event.description,
            event.location,
            event.starts_at,
            event.ends_at,
            event.all_day,
            event.original_date,
            event.timezone,
            event.rrule,
            event.status,
            event.read_only,
            event.raw,
            event.deleted_at,
            event.created_at,
            event.updated_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Soft-delete every mirrored event of the source whose
    /// `external_uid|recurrence_id` key is absent from a FULL window sync
    /// payload (provider deletion propagation). Callers must only run this on
    /// full runs: incremental deltas contain only changed entries, so an
    /// absent-key sweep there would delete every unchanged mirrored event.
    ///
    /// The start-time window restriction applies to single events only.
    /// Recurring masters are exempt: a provider returns the master with its
    /// original DTSTART even when only its in-window instances are relevant,
    /// so a master predating the window would otherwise never be swept and a
    /// series deleted upstream would expand phantom occurrences forever.
    ///
    /// Once a master is swept, its override rows (`recurrence_id IS NOT NULL`)
    /// are swept with it even when their stored `starts_at` falls outside the
    /// window: an orphaned override would otherwise still be listed as a
    /// standalone event and returned as a stale suppression key. Overrides are
    /// *not* blanket-exempt from the window — only those sharing the swept
    /// master's `external_uid` are removed.
    pub async fn soft_delete_calendar_events_absent(
        &self,
        source_id: Uuid,
        present_keys: &[String],
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> Result<u64> {
        let row = sqlx::query!(
            r#"
            WITH swept_masters AS (
                UPDATE calendar_events
                SET deleted_at = now(), updated_at = now()
                WHERE source_id = $1
                  AND deleted_at IS NULL
                  AND external_uid IS NOT NULL
                  AND (rrule IS NOT NULL OR (starts_at >= $3 AND starts_at < $4))
                  AND (external_uid || '|' || COALESCE(recurrence_id, '')) != ALL($2)
                RETURNING external_uid, rrule
            ),
            swept_overrides AS (
                UPDATE calendar_events
                SET deleted_at = now(), updated_at = now()
                WHERE source_id = $1
                  AND deleted_at IS NULL
                  AND recurrence_id IS NOT NULL
                  AND rrule IS NULL
                  AND NOT (starts_at >= $3 AND starts_at < $4)
                  AND (external_uid || '|' || recurrence_id) != ALL($2)
                  AND external_uid IN (
                      SELECT external_uid FROM swept_masters WHERE rrule IS NOT NULL
                  )
                RETURNING id
            )
            SELECT
                (SELECT count(*) FROM swept_masters)
                    + (SELECT count(*) FROM swept_overrides) AS "count!"
            "#,
            source_id,
            present_keys,
            window_start,
            window_end,
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.count as u64)
    }
}

// Service-layer metadata-store trait bridges.
// These live next to the concrete type so the storage crate root stays small.
#[allow(async_fn_in_trait)]
impl rustshare_core::services::FileMetadataStoreOps for MetadataStore {
    type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

    async fn create_file(&self, file: &rustshare_core::domain::File) -> anyhow::Result<()> {
        self.create_file(file).await
    }

    async fn create_file_in_tx(
        &self,
        tx: &mut Self::Tx,
        file: &rustshare_core::domain::File,
    ) -> anyhow::Result<()> {
        self.create_file_in_tx(tx, file).await
    }

    async fn find_file_by_path(
        &self,
        path: &str,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::File>> {
        self.find_file_by_path(path, owner_id).await
    }

    async fn create_file_version(
        &self,
        version: &rustshare_core::domain::FileVersion,
    ) -> anyhow::Result<()> {
        self.create_file_version(version).await
    }

    async fn create_file_version_in_tx(
        &self,
        tx: &mut Self::Tx,
        version: &rustshare_core::domain::FileVersion,
    ) -> anyhow::Result<uuid::Uuid> {
        self.create_file_version_in_tx(tx, version).await
    }

    async fn find_folder_by_id(
        &self,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Folder>> {
        self.find_folder_by_id(id, owner_id).await
    }

    async fn find_folder_by_id_unchecked(
        &self,
        id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Folder>> {
        self.find_folder_by_id_unchecked(id).await
    }

    async fn find_file_by_id(
        &self,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::File>> {
        self.find_file_by_id(id, owner_id).await
    }

    async fn find_file_by_id_unchecked(
        &self,
        id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::File>> {
        self.find_file_by_id_unchecked(id).await
    }

    async fn update_file(&self, file: &rustshare_core::domain::File) -> anyhow::Result<()> {
        self.update_file(file).await
    }

    async fn update_file_in_tx(
        &self,
        tx: &mut Self::Tx,
        file: &rustshare_core::domain::File,
    ) -> anyhow::Result<()> {
        self.update_file_in_tx(tx, file).await
    }

    async fn update_file_location_in_tx(
        &self,
        tx: &mut Self::Tx,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
        expected_path: &str,
        parent_folder_id: Option<uuid::Uuid>,
        path: &str,
    ) -> anyhow::Result<()> {
        self.update_file_location_in_tx(tx, id, owner_id, expected_path, parent_folder_id, path)
            .await
    }

    async fn delete_file(&self, id: uuid::Uuid, owner_id: uuid::Uuid) -> anyhow::Result<()> {
        self.delete_file(id, owner_id).await
    }

    async fn delete_file_in_tx(
        &self,
        tx: &mut Self::Tx,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<()> {
        self.delete_file_in_tx(tx, id, owner_id).await
    }

    async fn delete_file_if_unchanged_in_tx(
        &self,
        tx: &mut Self::Tx,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
        expected: &rustshare_core::services::FileDeleteSnapshot,
    ) -> anyhow::Result<bool> {
        self.delete_file_if_unchanged_in_tx(tx, id, owner_id, expected)
            .await
    }

    async fn list_file_versions(
        &self,
        file_id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::FileVersion>> {
        self.list_file_versions(file_id, owner_id).await
    }

    async fn find_file_version(
        &self,
        file_id: uuid::Uuid,
        version: i32,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::FileVersion>> {
        self.find_file_version(file_id, version, owner_id).await
    }

    async fn count_enabled_replication_targets(&self) -> anyhow::Result<i64> {
        self.count_enabled_replication_targets().await
    }

    async fn create_replication_job(
        &self,
        job: &rustshare_core::domain::ReplicationJob,
    ) -> anyhow::Result<()> {
        self.create_replication_job(job).await
    }

    async fn count_enabled_replication_targets_in_tx(
        &self,
        tx: &mut Self::Tx,
    ) -> anyhow::Result<i64> {
        self.count_enabled_replication_targets_in_tx(tx).await
    }

    async fn create_replication_job_in_tx(
        &self,
        tx: &mut Self::Tx,
        job: &rustshare_core::domain::ReplicationJob,
    ) -> anyhow::Result<()> {
        self.create_replication_job_in_tx(tx, job).await
    }

    async fn update_file_version_replication_state(
        &self,
        version_id: uuid::Uuid,
        state: rustshare_core::domain::ReplicationState,
    ) -> anyhow::Result<()> {
        self.update_file_version_replication_state(version_id, state)
            .await
    }
}

#[allow(async_fn_in_trait)]
impl rustshare_core::services::FolderMetadataStoreOps for MetadataStore {
    type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

    async fn create_folder(&self, folder: &rustshare_core::domain::Folder) -> anyhow::Result<()> {
        self.create_folder(folder).await
    }

    async fn create_folder_in_tx(
        &self,
        tx: &mut Self::Tx,
        folder: &rustshare_core::domain::Folder,
    ) -> std::result::Result<(), rustshare_core::services::FolderMetadataError> {
        match self.create_folder_in_tx(tx, folder).await {
            Ok(()) => Ok(()),
            Err(error)
                if matches!(
                    error.downcast_ref::<sqlx::Error>(),
                    Some(sqlx::Error::Database(database_error))
                        if database_error.constraint() == Some("idx_folders_unique_name")
                ) =>
            {
                Err(rustshare_core::services::FolderMetadataError::DuplicateName)
            }
            Err(error) => Err(rustshare_core::services::FolderMetadataError::Failed(
                error.to_string(),
            )),
        }
    }

    async fn find_folder_by_id(
        &self,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Folder>> {
        self.find_folder_by_id(id, owner_id).await
    }

    async fn find_folder_by_id_unchecked(
        &self,
        id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Folder>> {
        self.find_folder_by_id_unchecked(id).await
    }

    async fn update_folder(&self, folder: &rustshare_core::domain::Folder) -> anyhow::Result<()> {
        self.update_folder(folder).await
    }

    async fn update_folder_in_tx(
        &self,
        tx: &mut Self::Tx,
        folder: &rustshare_core::domain::Folder,
    ) -> anyhow::Result<()> {
        self.update_folder_in_tx(tx, folder).await
    }

    async fn delete_folder(&self, id: uuid::Uuid, owner_id: uuid::Uuid) -> anyhow::Result<()> {
        self.delete_folder(id, owner_id).await
    }

    async fn delete_folder_in_tx(
        &self,
        tx: &mut Self::Tx,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<()> {
        self.delete_folder_in_tx(tx, id, owner_id).await
    }

    async fn delete_folder_in_tx_unchecked(
        &self,
        tx: &mut Self::Tx,
        id: uuid::Uuid,
    ) -> anyhow::Result<()> {
        self.delete_folder_in_tx_unchecked(tx, id).await
    }

    async fn list_folders(
        &self,
        parent_id: Option<uuid::Uuid>,
        owner_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.list_folders(parent_id, owner_id, tenant_id).await
    }

    async fn list_folders_by_parent(
        &self,
        parent_id: Option<uuid::Uuid>,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.list_folders_by_parent(parent_id, tenant_id).await
    }

    async fn find_descendant_folders(
        &self,
        folder_id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.find_descendant_folders(folder_id, owner_id).await
    }

    async fn find_descendant_folders_unchecked(
        &self,
        folder_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.find_descendant_folders_unchecked(folder_id).await
    }

    async fn list_files(
        &self,
        parent_id: Option<uuid::Uuid>,
        owner_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::File>> {
        self.list_files(parent_id, owner_id, tenant_id).await
    }

    async fn list_files_by_parent(
        &self,
        parent_id: Option<uuid::Uuid>,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::File>> {
        self.list_files_by_parent(parent_id, tenant_id).await
    }
}

#[allow(async_fn_in_trait)]
impl rustshare_core::services::ShareMetadataStoreOps for MetadataStore {
    async fn find_descendant_folders_for_tenant(
        &self,
        folder_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.find_descendant_folders_for_tenant(folder_id, tenant_id)
            .await
    }

    async fn find_user_by_id(
        &self,
        id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::User>> {
        self.find_user_by_id(id).await
    }

    async fn find_file_by_id(
        &self,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::File>> {
        self.find_file_by_id(id, owner_id).await
    }

    async fn find_file_by_id_unchecked(
        &self,
        id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::File>> {
        self.find_file_by_id_unchecked(id).await
    }

    async fn find_folder_by_id(
        &self,
        id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Folder>> {
        self.find_folder_by_id(id, owner_id).await
    }

    async fn find_folder_by_id_unchecked(
        &self,
        id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Folder>> {
        self.find_folder_by_id_unchecked(id).await
    }

    async fn create_share(&self, share: &rustshare_core::domain::Share) -> anyhow::Result<()> {
        self.create_share(share).await
    }

    async fn create_share_with_correlation(
        &self,
        share: &rustshare_core::domain::Share,
        correlation_id: Option<&str>,
    ) -> anyhow::Result<()> {
        self.create_share_with_correlation(share, correlation_id)
            .await
    }

    async fn get_share_by_id(
        &self,
        id: uuid::Uuid,
        actor_id: rustshare_core::domain::UserId,
    ) -> anyhow::Result<Option<rustshare_core::domain::Share>> {
        self.get_share(id, actor_id).await
    }

    async fn get_share_by_id_unchecked(
        &self,
        id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Share>> {
        self.get_share_unchecked(id).await
    }

    async fn get_share_by_token(
        &self,
        token: &str,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Option<rustshare_core::domain::Share>> {
        self.get_share_by_token(token, tenant_id).await
    }

    async fn get_share_by_token_unscoped(
        &self,
        token: &str,
    ) -> anyhow::Result<Option<rustshare_core::domain::Share>> {
        self.get_share_by_token_unscoped(token).await
    }

    async fn get_file_shares(
        &self,
        file_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Share>> {
        self.get_file_shares(file_id).await
    }

    async fn get_folder_shares(
        &self,
        folder_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Share>> {
        self.get_folder_shares(folder_id).await
    }

    async fn list_files(
        &self,
        parent_id: Option<uuid::Uuid>,
        owner_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::File>> {
        self.list_files(parent_id, owner_id, tenant_id).await
    }

    async fn list_files_by_parent(
        &self,
        parent_id: Option<uuid::Uuid>,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::File>> {
        self.list_files_by_parent(parent_id, tenant_id).await
    }

    async fn list_folders(
        &self,
        parent_id: Option<uuid::Uuid>,
        owner_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.list_folders(parent_id, owner_id, tenant_id).await
    }

    async fn list_folders_by_parent(
        &self,
        parent_id: Option<uuid::Uuid>,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.list_folders_by_parent(parent_id, tenant_id).await
    }

    async fn find_descendant_folders(
        &self,
        folder_id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.find_descendant_folders(folder_id, owner_id).await
    }

    async fn find_descendant_folders_unchecked(
        &self,
        folder_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Folder>> {
        self.find_descendant_folders_unchecked(folder_id).await
    }

    async fn revoke_share(
        &self,
        share_id: uuid::Uuid,
        actor_id: rustshare_core::domain::UserId,
    ) -> anyhow::Result<()> {
        self.revoke_share(share_id, actor_id).await
    }

    async fn revoke_share_with_correlation(
        &self,
        share_id: uuid::Uuid,
        actor_id: rustshare_core::domain::UserId,
        correlation_id: Option<&str>,
    ) -> anyhow::Result<()> {
        self.revoke_share_with_correlation(share_id, actor_id, correlation_id)
            .await
    }

    async fn update_share(&self, share: &rustshare_core::domain::Share) -> anyhow::Result<()> {
        self.update_share(share).await
    }

    async fn is_user_in_group(
        &self,
        user_id: rustshare_core::domain::UserId,
        group_id: uuid::Uuid,
    ) -> anyhow::Result<bool> {
        self.is_user_in_group(user_id, group_id).await
    }

    async fn find_group_tenant_id(
        &self,
        group_id: uuid::Uuid,
    ) -> anyhow::Result<Option<uuid::Uuid>> {
        self.find_group_tenant_id(group_id).await
    }
}

#[allow(async_fn_in_trait, clippy::too_many_arguments)]
impl rustshare_core::services::VaultStore for MetadataStore {
    async fn enqueue_object_gc_candidate(
        &self,
        object_key: &str,
        reason: &str,
        grace_period_hours: i64,
    ) -> anyhow::Result<(), rustshare_core::services::VaultSyncError> {
        self.enqueue_object_gc_candidate(object_key, reason, grace_period_hours)
            .await
            .map_err(|error| rustshare_core::services::VaultSyncError::Database(error.to_string()))
    }

    async fn create_vault(
        &self,
        vault: &rustshare_core::domain::Vault,
    ) -> anyhow::Result<rustshare_core::domain::Vault, rustshare_core::services::VaultSyncError>
    {
        self.create_vault(vault)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn get_vault(
        &self,
        vault_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<rustshare_core::domain::Vault, rustshare_core::services::VaultSyncError>
    {
        self.get_vault(vault_id, tenant_id)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))?
            .ok_or(rustshare_core::services::VaultSyncError::VaultNotFound(
                vault_id,
            ))
    }

    async fn list_vaults(
        &self,
        tenant_id: uuid::Uuid,
        owner_id: uuid::Uuid,
    ) -> anyhow::Result<Vec<rustshare_core::domain::Vault>, rustshare_core::services::VaultSyncError>
    {
        self.list_vaults(tenant_id, owner_id)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn get_file(
        &self,
        vault_id: uuid::Uuid,
        relative_path: &str,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<rustshare_core::domain::VaultFile, rustshare_core::services::VaultSyncError>
    {
        self.get_vault_file(vault_id, relative_path, tenant_id)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))?
            .ok_or_else(|| {
                rustshare_core::services::VaultSyncError::FileNotFound(relative_path.to_string())
            })
    }

    async fn get_file_including_deleted(
        &self,
        vault_id: uuid::Uuid,
        relative_path: &str,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<rustshare_core::domain::VaultFile, rustshare_core::services::VaultSyncError>
    {
        self.get_vault_file_including_deleted(vault_id, relative_path, tenant_id)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))?
            .ok_or_else(|| {
                rustshare_core::services::VaultSyncError::FileNotFound(relative_path.to_string())
            })
    }

    async fn list_files(
        &self,
        vault_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
        limit: Option<i64>,
    ) -> anyhow::Result<
        Vec<rustshare_core::domain::VaultFile>,
        rustshare_core::services::VaultSyncError,
    > {
        self.list_vault_files(vault_id, tenant_id, limit)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn insert_file_atomic(
        &self,
        file: &rustshare_core::domain::VaultFile,
    ) -> anyhow::Result<rustshare_core::domain::VaultFile, rustshare_core::services::VaultSyncError>
    {
        self.insert_vault_file_atomic(file)
            .await
            .map_err(|e| match e {
                sqlx::Error::RowNotFound => {
                    rustshare_core::services::VaultSyncError::VaultNotFound(file.vault_id)
                }
                _ => rustshare_core::services::VaultSyncError::Database(e.to_string()),
            })
    }

    async fn update_file_conditional_atomic(
        &self,
        file: &rustshare_core::domain::VaultFile,
        base_server_rev: i64,
    ) -> anyhow::Result<
        Option<rustshare_core::domain::VaultFile>,
        rustshare_core::services::VaultSyncError,
    > {
        self.update_vault_file_conditional_atomic(file, base_server_rev)
            .await
            .map_err(|e| match e {
                sqlx::Error::RowNotFound => {
                    rustshare_core::services::VaultSyncError::VaultNotFound(file.vault_id)
                }
                _ => rustshare_core::services::VaultSyncError::Database(e.to_string()),
            })
    }

    async fn update_file_conditional_atomic_for_webui(
        &self,
        file: &rustshare_core::domain::VaultFile,
        base_server_rev: i64,
    ) -> anyhow::Result<
        Option<rustshare_core::domain::VaultFile>,
        rustshare_core::services::VaultSyncError,
    > {
        self.update_vault_file_conditional_atomic_for_webui(file, base_server_rev)
            .await
    }

    async fn tombstone_file_conditional_atomic(
        &self,
        vault_id: uuid::Uuid,
        relative_path: &str,
        tenant_id: uuid::Uuid,
        base_server_rev: i64,
        device_id: &str,
    ) -> anyhow::Result<
        Option<rustshare_core::domain::VaultFile>,
        rustshare_core::services::VaultSyncError,
    > {
        self.tombstone_vault_file_conditional_atomic(
            vault_id,
            relative_path,
            tenant_id,
            base_server_rev,
            device_id,
        )
        .await
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => {
                rustshare_core::services::VaultSyncError::VaultNotFound(vault_id)
            }
            _ => rustshare_core::services::VaultSyncError::Database(e.to_string()),
        })
    }

    async fn rename_file_conditional_atomic(
        &self,
        vault_id: uuid::Uuid,
        old_path: &str,
        new_path: &str,
        tenant_id: uuid::Uuid,
        base_server_rev: i64,
        device_id: &str,
    ) -> anyhow::Result<
        Option<rustshare_core::domain::VaultFile>,
        rustshare_core::services::VaultSyncError,
    > {
        self.rename_vault_file_conditional_atomic(
            vault_id,
            old_path,
            new_path,
            tenant_id,
            base_server_rev,
            device_id,
        )
        .await
        .map_err(|e| {
            if let Some(err) = e.downcast_ref::<VaultFileStoreError>() {
                match err {
                    VaultFileStoreError::NotFound => {
                        rustshare_core::services::VaultSyncError::FileNotFound(old_path.to_string())
                    }
                    VaultFileStoreError::DestinationExists => {
                        rustshare_core::services::VaultSyncError::FileAlreadyExists(
                            new_path.to_string(),
                        )
                    }
                }
            } else if e
                .downcast_ref::<sqlx::Error>()
                .map(|se| matches!(se, sqlx::Error::RowNotFound))
                .unwrap_or(false)
            {
                rustshare_core::services::VaultSyncError::VaultNotFound(vault_id)
            } else {
                rustshare_core::services::VaultSyncError::Database(e.to_string())
            }
        })
    }

    async fn register_device(
        &self,
        device: &rustshare_core::domain::VaultDevice,
    ) -> anyhow::Result<rustshare_core::domain::VaultDevice, rustshare_core::services::VaultSyncError>
    {
        self.create_vault_device(device)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn get_device(
        &self,
        device_id: &str,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<rustshare_core::domain::VaultDevice, rustshare_core::services::VaultSyncError>
    {
        self.get_vault_device(device_id, tenant_id)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))?
            .ok_or_else(|| {
                rustshare_core::services::VaultSyncError::DeviceNotFound(device_id.to_string())
            })
    }

    async fn bind_device_to_vault(
        &self,
        device_id: &str,
        tenant_id: uuid::Uuid,
        vault_id: uuid::Uuid,
    ) -> anyhow::Result<rustshare_core::domain::VaultDevice, rustshare_core::services::VaultSyncError>
    {
        match self
            .bind_vault_device_to_vault(device_id, tenant_id, vault_id)
            .await
        {
            Ok(device) => Ok(device),
            Err(sqlx::Error::RowNotFound) => {
                match self.get_vault_device(device_id, tenant_id).await {
                    Ok(Some(device)) if device.revoked_at.is_some() => {
                        Err(rustshare_core::services::VaultSyncError::DeviceRevoked)
                    }
                    Ok(Some(_)) => Err(rustshare_core::services::VaultSyncError::Unauthorized),
                    Ok(None) => Err(rustshare_core::services::VaultSyncError::DeviceNotFound(
                        device_id.to_string(),
                    )),
                    Err(e) => Err(rustshare_core::services::VaultSyncError::Database(
                        e.to_string(),
                    )),
                }
            }
            Err(e) => Err(rustshare_core::services::VaultSyncError::Database(
                e.to_string(),
            )),
        }
    }

    async fn update_vault(
        &self,
        vault: &rustshare_core::domain::Vault,
    ) -> anyhow::Result<rustshare_core::domain::Vault, rustshare_core::services::VaultSyncError>
    {
        self.update_vault(vault)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn update_vault_write_policy(
        &self,
        vault_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
        write_policy: &rustshare_core::domain::VaultWritePolicy,
        updated_at: chrono::DateTime<chrono::Utc>,
    ) -> anyhow::Result<rustshare_core::domain::Vault, rustshare_core::services::VaultSyncError>
    {
        self.update_vault_write_policy(vault_id, tenant_id, write_policy, updated_at)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn get_webui_device(
        &self,
        tenant_id: uuid::Uuid,
        user_id: uuid::Uuid,
        vault_id: uuid::Uuid,
    ) -> anyhow::Result<
        Option<rustshare_core::domain::VaultDevice>,
        rustshare_core::services::VaultSyncError,
    > {
        self.get_webui_device(tenant_id, user_id, vault_id)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn create_webui_device(
        &self,
        device: &rustshare_core::domain::VaultDevice,
    ) -> anyhow::Result<rustshare_core::domain::VaultDevice, rustshare_core::services::VaultSyncError>
    {
        self.create_webui_device(device)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }

    async fn revoke_device(
        &self,
        device_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<(), rustshare_core::services::VaultSyncError> {
        self.revoke_vault_device(device_id, tenant_id)
            .await
            .map_err(|e| match e {
                sqlx::Error::RowNotFound => {
                    rustshare_core::services::VaultSyncError::DeviceNotFound(device_id.to_string())
                }
                _ => rustshare_core::services::VaultSyncError::Database(e.to_string()),
            })
    }

    async fn update_device_last_seen(
        &self,
        device_id: &str,
        tenant_id: uuid::Uuid,
    ) -> anyhow::Result<(), rustshare_core::services::VaultSyncError> {
        self.update_vault_device_last_seen(device_id, tenant_id)
            .await
            .map_err(|e| match e {
                sqlx::Error::RowNotFound => rustshare_core::services::VaultSyncError::DeviceRevoked,
                _ => rustshare_core::services::VaultSyncError::Database(e.to_string()),
            })
    }

    async fn update_vault_device_last_seen_at(
        &self,
        device_id: uuid::Uuid,
        last_seen_at: chrono::DateTime<chrono::Utc>,
    ) -> anyhow::Result<(), rustshare_core::services::VaultSyncError> {
        self.update_vault_device_last_seen_at(device_id, last_seen_at)
            .await
            .map_err(|e| rustshare_core::services::VaultSyncError::Database(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustshare_core::domain::{File, FileVersion, Folder, Share, SharePermissions, User};

    #[test]
    fn admin_recovery_requires_exactly_one_enabled_admin() {
        let admin_id = Uuid::new_v4();
        assert_eq!(require_sole_enabled_admin(&[admin_id]).unwrap(), admin_id);
        assert!(require_sole_enabled_admin(&[]).is_err());
        assert!(require_sole_enabled_admin(&[admin_id, Uuid::new_v4()]).is_err());
    }

    #[test]
    fn file_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let modified_at = created_at + chrono::Duration::seconds(1);
        let starred_at = Some(created_at + chrono::Duration::seconds(2));
        let deleted_at = Some(created_at + chrono::Duration::seconds(3));
        let id = Uuid::new_v4();
        let parent_folder_id = Some(Uuid::new_v4());
        let owner_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let row = FileRow {
            id,
            name: "document.pdf".to_string(),
            path: "/Documents/document.pdf".to_string(),
            content_hash: "abc123".to_string(),
            size: 1024,
            mime_type: "application/pdf".to_string(),
            parent_folder_id,
            owner_id,
            current_version: 3,
            created_at,
            modified_at,
            starred_at,
            deleted_at,
            tenant_id,
        };

        let file = row.into_domain();

        assert_eq!(file.id, id);
        assert_eq!(file.name, "document.pdf");
        assert_eq!(file.path, "/Documents/document.pdf");
        assert_eq!(file.content_hash, "abc123");
        assert_eq!(file.size, 1024);
        assert_eq!(file.mime_type, "application/pdf");
        assert_eq!(file.parent_folder_id, parent_folder_id);
        assert_eq!(file.owner_id, owner_id);
        assert_eq!(file.current_version, 3);
        assert_eq!(file.created_at, created_at);
        assert_eq!(file.modified_at, modified_at);
        assert_eq!(file.starred_at, starred_at);
        assert_eq!(file.deleted_at, deleted_at);
        assert_eq!(file.tenant_id, tenant_id);
    }

    #[test]
    fn folder_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let starred_at = Some(created_at + chrono::Duration::seconds(2));
        let deleted_at = Some(created_at + chrono::Duration::seconds(3));
        let id = Uuid::new_v4();
        let parent_folder_id = Some(Uuid::new_v4());
        let owner_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let ancestor_ids = Some(vec![Uuid::new_v4(), Uuid::new_v4()]);
        let row = FolderRow {
            id,
            name: "Documents".to_string(),
            path: "/Documents".to_string(),
            parent_folder_id,
            owner_id,
            created_at,
            updated_at,
            starred_at,
            deleted_at,
            tenant_id,
            ancestor_ids: ancestor_ids.clone(),
        };

        let folder = row.into_domain();

        assert_eq!(folder.id, id);
        assert_eq!(folder.name, "Documents");
        assert_eq!(folder.path, "/Documents");
        assert_eq!(folder.parent_folder_id, parent_folder_id);
        assert_eq!(folder.owner_id, owner_id);
        assert_eq!(folder.created_at, created_at);
        assert_eq!(folder.updated_at, updated_at);
        assert_eq!(folder.starred_at, starred_at);
        assert_eq!(folder.deleted_at, deleted_at);
        assert_eq!(folder.tenant_id, tenant_id);
        assert_eq!(folder.ancestor_ids, ancestor_ids);
    }

    #[test]
    fn user_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let disabled_at = Some(created_at + chrono::Duration::seconds(2));
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let dashboard_config = DashboardConfig {
            enabled_applications: vec!["io.elembra.notes".to_string()],
            application_order: vec!["io.elembra.notes".to_string()],
            sections: vec![serde_json::json!({"id": "section-1"})],
        };
        let row = UserRow {
            id,
            username: "alice".to_string(),
            display_name: "Alice".to_string(),
            password_hash: "hash".to_string(),
            email: "alice@example.com".to_string(),
            is_admin: true,
            storage_quota: 2048,
            theme: "dark".to_string(),
            created_at,
            updated_at,
            disabled_at,
            name: Some("Alice".to_string()),
            surname: Some("Example".to_string()),
            avatar_path: Some("/avatars/alice.png".to_string()),
            email_sharing_enabled: false,
            trash_retention_days: Some(14),
            tenant_id,
            dashboard_config: sqlx::types::Json(dashboard_config.clone()),
        };

        let user = row.into_domain().expect("valid user row");

        assert_eq!(user.id, id);
        assert_eq!(user.username, "alice");
        assert_eq!(user.display_name, "Alice");
        assert_eq!(user.password_hash, "hash");
        assert_eq!(user.email, "alice@example.com");
        assert!(user.is_admin);
        assert_eq!(user.storage_quota, 2048);
        assert_eq!(user.theme, Theme::Dark);
        assert_eq!(user.created_at, created_at);
        assert_eq!(user.updated_at, updated_at);
        assert_eq!(user.disabled_at, disabled_at);
        assert_eq!(user.name.as_deref(), Some("Alice"));
        assert_eq!(user.surname.as_deref(), Some("Example"));
        assert_eq!(user.avatar_path.as_deref(), Some("/avatars/alice.png"));
        assert!(!user.email_sharing_enabled);
        assert_eq!(user.trash_retention_days, Some(14));
        assert_eq!(user.tenant_id, tenant_id);
        assert_eq!(user.dashboard_config, dashboard_config);
    }

    #[test]
    fn user_row_rejects_invalid_theme() {
        for invalid in ["sepia", "Dark", "DARK", " dark", ""] {
            let row = UserRow {
                id: Uuid::new_v4(),
                username: "alice".to_string(),
                display_name: "Alice".to_string(),
                password_hash: "hash".to_string(),
                email: "alice@example.com".to_string(),
                is_admin: false,
                storage_quota: 0,
                theme: invalid.to_string(),
                created_at: Utc::now(),
                updated_at: Utc::now(),
                disabled_at: None,
                name: None,
                surname: None,
                avatar_path: None,
                email_sharing_enabled: true,
                trash_retention_days: None,
                tenant_id: Uuid::new_v4(),
                dashboard_config: sqlx::types::Json(DashboardConfig::default()),
            };

            let error = row.into_domain().expect_err("invalid theme should fail");
            assert!(
                matches!(error, sqlx::Error::Decode(_)),
                "{invalid:?}: {error}"
            );
        }
    }

    #[test]
    fn share_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let expires_at = Some(created_at + chrono::Duration::seconds(10));
        let revoked_at = Some(created_at + chrono::Duration::seconds(20));
        let id = Uuid::new_v4();
        let file_id = Some(Uuid::new_v4());
        let folder_id = Some(Uuid::new_v4());
        let recipient_user_id = Some(Uuid::new_v4());
        let recipient_group_id = Some(Uuid::new_v4());
        let created_by = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let row = ShareRow {
            id,
            file_id,
            folder_id,
            share_token: Some("token".to_string()),
            permissions: "Edit".to_string(),
            password_hash: Some("password-hash".to_string()),
            expires_at,
            upload_only: true,
            access_count: 7,
            recipient_user_id,
            recipient_group_id,
            created_by,
            created_at,
            revoked_at,
            tenant_id,
        };

        let share = row.into_domain().expect("valid share row");

        assert_eq!(share.id, id);
        assert_eq!(share.file_id, file_id);
        assert_eq!(share.folder_id, folder_id);
        assert_eq!(share.share_token.as_deref(), Some("token"));
        assert_eq!(share.permissions, SharePermissions::Edit);
        assert_eq!(share.password_hash.as_deref(), Some("password-hash"));
        assert_eq!(share.expires_at, expires_at);
        assert!(share.upload_only);
        assert_eq!(share.access_count, 7);
        assert_eq!(share.recipient_user_id, recipient_user_id);
        assert_eq!(share.recipient_group_id, recipient_group_id);
        assert_eq!(share.created_by, created_by);
        assert_eq!(share.created_at, created_at);
        assert_eq!(share.revoked_at, revoked_at);
        assert_eq!(share.tenant_id, tenant_id);
    }

    fn test_share_row(permissions: &str) -> ShareRow {
        ShareRow {
            id: Uuid::new_v4(),
            file_id: Some(Uuid::new_v4()),
            folder_id: None,
            share_token: Some("token".to_string()),
            permissions: permissions.to_string(),
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: None,
            recipient_group_id: None,
            created_by: Uuid::new_v4(),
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

    #[test]
    fn vault_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_user_id = Uuid::new_v4();
        let row = VaultRow {
            id,
            tenant_id,
            owner_user_id,
            name: "Notes".to_string(),
            adapter: "obsidian_vault".to_string(),
            root_path: Some("/vaults/notes".to_string()),
            write_policy: "web_editing_enabled".to_string(),
            server_rev: 12,
            created_at,
            updated_at,
        };

        let vault = row.into_domain().expect("valid vault row");

        assert_eq!(vault.id, id);
        assert_eq!(vault.tenant_id, tenant_id);
        assert_eq!(vault.owner_user_id, owner_user_id);
        assert_eq!(vault.name, "Notes");
        assert_eq!(vault.adapter, VaultAdapter::ObsidianVault);
        assert_eq!(vault.root_path.as_deref(), Some("/vaults/notes"));
        assert_eq!(vault.write_policy, VaultWritePolicy::WebEditingEnabled);
        assert_eq!(vault.server_rev, 12);
        assert_eq!(vault.created_at, created_at);
        assert_eq!(vault.updated_at, updated_at);
    }

    fn test_vault_row(adapter: &str, write_policy: &str) -> VaultRow {
        let created_at = Utc::now();
        VaultRow {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            owner_user_id: Uuid::new_v4(),
            name: "Notes".to_string(),
            adapter: adapter.to_string(),
            root_path: None,
            write_policy: write_policy.to_string(),
            server_rev: 1,
            created_at,
            updated_at: created_at,
        }
    }

    #[test]
    fn vault_row_rejects_invalid_adapter_and_write_policy() {
        let error = test_vault_row("unknown", "read_only")
            .into_domain()
            .expect_err("invalid vault adapter should fail");
        assert!(matches!(error, sqlx::Error::Decode(_)));

        for invalid_policy in ["unknown", "READ_ONLY", "ReadOnly", ""] {
            let error = test_vault_row("obsidian_vault", invalid_policy)
                .into_domain()
                .expect_err("invalid vault write policy should fail");
            assert!(
                matches!(error, sqlx::Error::Decode(_)),
                "{invalid_policy:?}: {error}"
            );
        }
    }

    #[test]
    fn vault_file_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let deleted_at = Some(created_at + chrono::Duration::seconds(2));
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let vault_id = Uuid::new_v4();
        let row = VaultFileRow {
            id,
            tenant_id,
            vault_id,
            relative_path: "notes/today.md".to_string(),
            content_type: Some("text/markdown".to_string()),
            sha256: Some("abc123".to_string()),
            size: Some(512),
            server_rev: 5,
            mtime_client: Some(1234),
            mtime_server: created_at,
            deleted: true,
            deleted_at,
            last_writer_device_id: Some("device-1".to_string()),
            created_at,
            updated_at,
        };

        let file = row.into_domain();

        assert_eq!(file.id, id);
        assert_eq!(file.tenant_id, tenant_id);
        assert_eq!(file.vault_id, vault_id);
        assert_eq!(file.relative_path, "notes/today.md");
        assert_eq!(file.content_type.as_deref(), Some("text/markdown"));
        assert_eq!(file.sha256.as_deref(), Some("abc123"));
        assert_eq!(file.size, Some(512));
        assert_eq!(file.server_rev, 5);
        assert_eq!(file.mtime_client, Some(1234));
        assert_eq!(file.mtime_server, created_at);
        assert!(file.deleted);
        assert_eq!(file.deleted_at, deleted_at);
        assert_eq!(file.last_writer_device_id.as_deref(), Some("device-1"));
        assert_eq!(file.created_at, created_at);
        assert_eq!(file.updated_at, updated_at);
    }

    #[test]
    fn vault_device_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let last_seen_at = created_at + chrono::Duration::seconds(1);
        let revoked_at = Some(created_at + chrono::Duration::seconds(2));
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();
        let vault_id = Some(Uuid::new_v4());
        let row = VaultDeviceRow {
            id,
            tenant_id,
            user_id,
            vault_id,
            device_name: "Laptop".to_string(),
            client_type: "desktop".to_string(),
            client_version: Some("1.2.3".to_string()),
            last_sync_rev: Some(9),
            revoked_at,
            created_at,
            last_seen_at,
        };

        let device = row.into_domain();

        assert_eq!(device.id, id);
        assert_eq!(device.tenant_id, tenant_id);
        assert_eq!(device.user_id, user_id);
        assert_eq!(device.vault_id, vault_id);
        assert_eq!(device.device_name, "Laptop");
        assert_eq!(device.client_type, "desktop");
        assert_eq!(device.client_version.as_deref(), Some("1.2.3"));
        assert_eq!(device.last_sync_rev, Some(9));
        assert_eq!(device.revoked_at, revoked_at);
        assert_eq!(device.created_at, created_at);
        assert_eq!(device.last_seen_at, last_seen_at);
    }

    #[test]
    fn mail_account_row_maps_all_fields_to_domain() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_id = Uuid::new_v4();
        let row = MailAccountRow {
            id,
            tenant_id,
            owner_id,
            name: "Work".to_string(),
            host: "imap.example.test".to_string(),
            port: 993,
            username: "alice".to_string(),
            password_enc: "encrypted-password".to_string(),
            tls_mode: "tls".to_string(),
            is_enabled: true,
            last_error: Some("temporary failure".to_string()),
            last_connected_at: Some(now + chrono::Duration::seconds(1)),
            deleted_at: Some(now + chrono::Duration::seconds(2)),
            created_at: now,
            updated_at: now + chrono::Duration::seconds(3),
        };

        let account = row.into_domain();

        assert_eq!(account.id, id);
        assert_eq!(account.tenant_id, tenant_id);
        assert_eq!(account.owner_id, owner_id);
        assert_eq!(account.name, "Work");
        assert_eq!(account.host, "imap.example.test");
        assert_eq!(account.port, 993);
        assert_eq!(account.username, "alice");
        assert_eq!(account.password_enc, "encrypted-password");
        assert_eq!(account.tls_mode, "tls");
        assert!(account.is_enabled);
        assert_eq!(account.last_error.as_deref(), Some("temporary failure"));
        assert_eq!(
            account.last_connected_at,
            Some(now + chrono::Duration::seconds(1))
        );
        assert_eq!(account.deleted_at, Some(now + chrono::Duration::seconds(2)));
        assert_eq!(account.created_at, now);
        assert_eq!(account.updated_at, now + chrono::Duration::seconds(3));
    }

    #[test]
    fn mail_import_job_row_maps_all_fields_to_domain() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let archive_since = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let archive_before = NaiveDate::from_ymd_opt(2026, 2, 3).unwrap();
        let row = MailImportJobRow {
            id,
            tenant_id,
            owner_id,
            account_id,
            source_mode: "imap_archive".to_string(),
            folder_name: "INBOX".to_string(),
            selected_uids: Some(vec![11, 22, 33]),
            source_uidvalidity: Some(44),
            archive_since: Some(archive_since),
            archive_before: Some(archive_before),
            last_uid_validity: Some(55),
            last_imported_uid: Some(66),
            retention_days: Some(30),
            retry_count: 2,
            max_retries: 5,
            status: "running".to_string(),
            total_messages: 7,
            processed_messages: 3,
            failed_messages: 1,
            last_error: Some("socket timeout".to_string()),
            started_at: Some(now + chrono::Duration::seconds(1)),
            completed_at: Some(now + chrono::Duration::seconds(2)),
            deleted_at: Some(now + chrono::Duration::seconds(3)),
            created_at: now,
            updated_at: now + chrono::Duration::seconds(4),
        };

        let job = row.into_domain();

        assert_eq!(job.id, id);
        assert_eq!(job.tenant_id, tenant_id);
        assert_eq!(job.owner_id, owner_id);
        assert_eq!(job.account_id, account_id);
        assert_eq!(job.source_mode, "imap_archive");
        assert_eq!(job.folder_name, "INBOX");
        assert_eq!(job.selected_uids, Some(vec![11, 22, 33]));
        assert_eq!(job.source_uidvalidity, Some(44));
        assert_eq!(job.archive_since, Some(archive_since));
        assert_eq!(job.archive_before, Some(archive_before));
        assert_eq!(job.last_uid_validity, Some(55));
        assert_eq!(job.last_imported_uid, Some(66));
        assert_eq!(job.retention_days, Some(30));
        assert_eq!(job.retry_count, 2);
        assert_eq!(job.max_retries, 5);
        assert_eq!(job.status, "running");
        assert_eq!(job.total_messages, 7);
        assert_eq!(job.processed_messages, 3);
        assert_eq!(job.failed_messages, 1);
        assert_eq!(job.last_error.as_deref(), Some("socket timeout"));
        assert_eq!(job.started_at, Some(now + chrono::Duration::seconds(1)));
        assert_eq!(job.completed_at, Some(now + chrono::Duration::seconds(2)));
        assert_eq!(job.deleted_at, Some(now + chrono::Duration::seconds(3)));
        assert_eq!(job.created_at, now);
        assert_eq!(job.updated_at, now + chrono::Duration::seconds(4));
    }

    #[test]
    fn mail_smtp_settings_row_maps_all_fields_to_domain() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_id = Uuid::new_v4();
        let mail_account_id = Uuid::new_v4();
        let row = MailSmtpSettingsRow {
            id,
            tenant_id,
            owner_id,
            mail_account_id,
            host: "smtp.example.test".to_string(),
            port: 587,
            username: "sender".to_string(),
            password_enc: "encrypted-smtp".to_string(),
            tls_mode: "starttls".to_string(),
            from_address: "alice@example.test".to_string(),
            from_name: Some("Alice".to_string()),
            reply_to: Some("reply@example.test".to_string()),
            sent_folder: Some("Sent".to_string()),
            is_enabled: false,
            created_at: now,
            updated_at: now + chrono::Duration::seconds(1),
        };

        let settings = row.into_domain();

        assert_eq!(settings.id, id);
        assert_eq!(settings.tenant_id, tenant_id);
        assert_eq!(settings.owner_id, owner_id);
        assert_eq!(settings.mail_account_id, mail_account_id);
        assert_eq!(settings.host, "smtp.example.test");
        assert_eq!(settings.port, 587);
        assert_eq!(settings.username, "sender");
        assert_eq!(settings.password_enc, "encrypted-smtp");
        assert_eq!(settings.tls_mode, "starttls");
        assert_eq!(settings.from_address, "alice@example.test");
        assert_eq!(settings.from_name.as_deref(), Some("Alice"));
        assert_eq!(settings.reply_to.as_deref(), Some("reply@example.test"));
        assert_eq!(settings.sent_folder.as_deref(), Some("Sent"));
        assert!(!settings.is_enabled);
        assert_eq!(settings.created_at, now);
        assert_eq!(settings.updated_at, now + chrono::Duration::seconds(1));
    }

    #[test]
    fn mail_link_row_maps_all_fields_to_domain() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let message_id = Uuid::new_v4();
        let target_id = Uuid::new_v4();
        let created_by = Uuid::new_v4();
        let row = MailLinkRow {
            id,
            tenant_id,
            message_id,
            target_type: "note".to_string(),
            target_id,
            created_by,
            created_at: now,
            deleted_at: Some(now + chrono::Duration::seconds(1)),
        };

        let link = row.into_domain();

        assert_eq!(link.id, id);
        assert_eq!(link.tenant_id, tenant_id);
        assert_eq!(link.message_id, message_id);
        assert_eq!(link.target_type, "note");
        assert_eq!(link.target_id, target_id);
        assert_eq!(link.created_by, created_by);
        assert_eq!(link.created_at, now);
        assert_eq!(link.deleted_at, Some(now + chrono::Duration::seconds(1)));
    }

    #[test]
    fn mail_message_row_maps_all_fields_and_reference_alias_to_domain() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let imported_by = Uuid::new_v4();
        let folder_id = Uuid::new_v4();
        let archive_job_id = Uuid::new_v4();
        let references = Some(vec![
            "<first@example.test>".to_string(),
            "<second@example.test>".to_string(),
        ]);
        let row = MailMessageRow {
            id,
            tenant_id,
            owner_id,
            account_id: Some(account_id),
            source_mode: "imap_selected".to_string(),
            source_folder: Some("INBOX".to_string()),
            source_uid: Some(101),
            source_uidvalidity: Some(202),
            message_id: Some("<message@example.test>".to_string()),
            in_reply_to: Some("<parent@example.test>".to_string()),
            references: references.clone(),
            subject: Some("Quarterly report".to_string()),
            from_address: Some("bob@example.test".to_string()),
            from_name: Some("Bob".to_string()),
            to_addresses: serde_json::json!(["alice@example.test"]),
            cc_addresses: serde_json::json!(["carol@example.test"]),
            bcc_addresses: serde_json::json!(["dave@example.test"]),
            sent_at: Some(now + chrono::Duration::seconds(1)),
            imported_at: now + chrono::Duration::seconds(2),
            imported_by,
            visibility: "private".to_string(),
            folder_id: Some(folder_id),
            object_key: Some("mail/object".to_string()),
            blob_key: Some("mail/blob".to_string()),
            blob_sha256: Some("sha256-value".to_string()),
            size_bytes: Some(4096),
            has_attachments: true,
            archive_job_id: Some(archive_job_id),
            deleted_at: Some(now + chrono::Duration::seconds(3)),
            created_at: now,
            updated_at: now + chrono::Duration::seconds(4),
        };

        let message = row.into_domain();

        assert_eq!(message.id, id);
        assert_eq!(message.tenant_id, tenant_id);
        assert_eq!(message.owner_id, owner_id);
        assert_eq!(message.account_id, Some(account_id));
        assert_eq!(message.source_mode, "imap_selected");
        assert_eq!(message.source_folder.as_deref(), Some("INBOX"));
        assert_eq!(message.source_uid, Some(101));
        assert_eq!(message.source_uidvalidity, Some(202));
        assert_eq!(
            message.message_id.as_deref(),
            Some("<message@example.test>")
        );
        assert_eq!(
            message.in_reply_to.as_deref(),
            Some("<parent@example.test>")
        );
        assert_eq!(message.references, references);
        assert_eq!(message.subject.as_deref(), Some("Quarterly report"));
        assert_eq!(message.from_address.as_deref(), Some("bob@example.test"));
        assert_eq!(message.from_name.as_deref(), Some("Bob"));
        assert_eq!(
            message.to_addresses,
            serde_json::json!(["alice@example.test"])
        );
        assert_eq!(
            message.cc_addresses,
            serde_json::json!(["carol@example.test"])
        );
        assert_eq!(
            message.bcc_addresses,
            serde_json::json!(["dave@example.test"])
        );
        assert_eq!(message.sent_at, Some(now + chrono::Duration::seconds(1)));
        assert_eq!(message.imported_at, now + chrono::Duration::seconds(2));
        assert_eq!(message.imported_by, imported_by);
        assert_eq!(message.visibility, "private");
        assert_eq!(message.folder_id, Some(folder_id));
        assert_eq!(message.object_key.as_deref(), Some("mail/object"));
        assert_eq!(message.blob_key.as_deref(), Some("mail/blob"));
        assert_eq!(message.blob_sha256.as_deref(), Some("sha256-value"));
        assert_eq!(message.size_bytes, Some(4096));
        assert!(message.has_attachments);
        assert_eq!(message.archive_job_id, Some(archive_job_id));
        assert_eq!(message.deleted_at, Some(now + chrono::Duration::seconds(3)));
        assert_eq!(message.created_at, now);
        assert_eq!(message.updated_at, now + chrono::Duration::seconds(4));
    }

    #[test]
    fn mail_message_part_row_maps_all_fields_to_domain() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let message_id = Uuid::new_v4();
        let row = MailMessagePartRow {
            id,
            tenant_id,
            message_id,
            part_index: 2,
            content_type: "text/html".to_string(),
            charset: Some("utf-8".to_string()),
            blob_key: Some("mail/part".to_string()),
            blob_sha256: Some("part-sha256".to_string()),
            size_bytes: Some(512),
            is_body: true,
            created_at: now,
        };

        let part = row.into_domain();

        assert_eq!(part.id, id);
        assert_eq!(part.tenant_id, tenant_id);
        assert_eq!(part.message_id, message_id);
        assert_eq!(part.part_index, 2);
        assert_eq!(part.content_type, "text/html");
        assert_eq!(part.charset.as_deref(), Some("utf-8"));
        assert_eq!(part.blob_key.as_deref(), Some("mail/part"));
        assert_eq!(part.blob_sha256.as_deref(), Some("part-sha256"));
        assert_eq!(part.size_bytes, Some(512));
        assert!(part.is_body);
        assert_eq!(part.created_at, now);
    }

    #[test]
    fn mail_attachment_row_maps_all_fields_to_domain() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let message_id = Uuid::new_v4();
        let file_id = Some(Uuid::new_v4());
        let row = MailAttachmentRow {
            id,
            tenant_id,
            message_id,
            file_id,
            filename: "report.pdf".to_string(),
            mime_type: Some("application/pdf".to_string()),
            size_bytes: Some(2048),
            part_index: Some(3),
            content_disposition: Some("attachment".to_string()),
            content_id: Some("cid-1".to_string()),
            blob_key: Some("mail/attachment".to_string()),
            created_at: now,
        };

        let attachment = row.into_domain();

        assert_eq!(attachment.id, id);
        assert_eq!(attachment.tenant_id, tenant_id);
        assert_eq!(attachment.message_id, message_id);
        assert_eq!(attachment.file_id, file_id);
        assert_eq!(attachment.filename, "report.pdf");
        assert_eq!(attachment.mime_type.as_deref(), Some("application/pdf"));
        assert_eq!(attachment.size_bytes, Some(2048));
        assert_eq!(attachment.part_index, Some(3));
        assert_eq!(
            attachment.content_disposition.as_deref(),
            Some("attachment")
        );
        assert_eq!(attachment.content_id.as_deref(), Some("cid-1"));
        assert_eq!(attachment.blob_key.as_deref(), Some("mail/attachment"));
        assert_eq!(attachment.created_at, now);
    }

    #[test]
    fn calendar_source_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_id = UserId::from(Uuid::new_v4());
        let access_token_expires_at = Some(created_at + chrono::Duration::seconds(2));
        let last_synced_at = Some(created_at + chrono::Duration::seconds(3));
        let deleted_at = Some(created_at + chrono::Duration::seconds(4));
        let row = CalendarSourceRow {
            id,
            tenant_id,
            owner_id,
            kind: "google".to_string(),
            display_name: "Work".to_string(),
            external_account: Some("user@example.test".to_string()),
            external_calendar_id: Some("primary".to_string()),
            refresh_token_enc: Some("refresh".to_string()),
            access_token_enc: Some("access".to_string()),
            access_token_expires_at,
            scopes: Some("calendar.readonly".to_string()),
            is_enabled: true,
            last_synced_at,
            last_error: Some("none".to_string()),
            status: "healthy".to_string(),
            deleted_at,
            created_at,
            updated_at,
        };

        let source = row.into_domain();

        assert_eq!(source.id, id);
        assert_eq!(source.tenant_id, tenant_id);
        assert_eq!(source.owner_id, owner_id);
        assert_eq!(source.kind, "google");
        assert_eq!(source.display_name, "Work");
        assert_eq!(
            source.external_account.as_deref(),
            Some("user@example.test")
        );
        assert_eq!(source.external_calendar_id.as_deref(), Some("primary"));
        assert_eq!(source.refresh_token_enc.as_deref(), Some("refresh"));
        assert_eq!(source.access_token_enc.as_deref(), Some("access"));
        assert_eq!(source.access_token_expires_at, access_token_expires_at);
        assert_eq!(source.scopes.as_deref(), Some("calendar.readonly"));
        assert!(source.is_enabled);
        assert_eq!(source.last_synced_at, last_synced_at);
        assert_eq!(source.last_error.as_deref(), Some("none"));
        assert_eq!(source.status, "healthy");
        assert_eq!(source.deleted_at, deleted_at);
        assert_eq!(source.created_at, created_at);
        assert_eq!(source.updated_at, updated_at);
    }

    #[test]
    fn calendar_event_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let starts_at = created_at + chrono::Duration::seconds(2);
        let ends_at = created_at + chrono::Duration::seconds(3);
        let original_date = NaiveDate::from_ymd_opt(2026, 12, 23);
        let deleted_at = Some(created_at + chrono::Duration::seconds(4));
        let raw = Some(serde_json::json!({"source": "test"}));
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_id = UserId::from(Uuid::new_v4());
        let source_id = Uuid::new_v4();
        let row = CalendarEventRow {
            id,
            tenant_id,
            owner_id,
            source_id,
            external_uid: Some("uid-1".to_string()),
            external_etag: Some("etag-1".to_string()),
            recurrence_id: Some("20261223T000000Z".to_string()),
            title: "Standup".to_string(),
            description: Some("Daily sync".to_string()),
            location: Some("Room 1".to_string()),
            starts_at,
            ends_at,
            all_day: true,
            original_date,
            timezone: "UTC".to_string(),
            rrule: Some("FREQ=DAILY".to_string()),
            status: "confirmed".to_string(),
            read_only: false,
            raw: raw.clone(),
            deleted_at,
            created_at,
            updated_at,
        };

        let event = row.into_domain();

        assert_eq!(event.id, id);
        assert_eq!(event.tenant_id, tenant_id);
        assert_eq!(event.owner_id, owner_id);
        assert_eq!(event.source_id, source_id);
        assert_eq!(event.external_uid.as_deref(), Some("uid-1"));
        assert_eq!(event.external_etag.as_deref(), Some("etag-1"));
        assert_eq!(event.recurrence_id.as_deref(), Some("20261223T000000Z"));
        assert_eq!(event.title, "Standup");
        assert_eq!(event.description.as_deref(), Some("Daily sync"));
        assert_eq!(event.location.as_deref(), Some("Room 1"));
        assert_eq!(event.starts_at, starts_at);
        assert_eq!(event.ends_at, ends_at);
        assert!(event.all_day);
        assert_eq!(event.original_date, original_date);
        assert_eq!(event.timezone, "UTC");
        assert_eq!(event.rrule.as_deref(), Some("FREQ=DAILY"));
        assert_eq!(event.status, "confirmed");
        assert!(!event.read_only);
        assert_eq!(event.raw, raw);
        assert_eq!(event.deleted_at, deleted_at);
        assert_eq!(event.created_at, created_at);
        assert_eq!(event.updated_at, updated_at);
    }

    #[test]
    fn calendar_sync_state_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let next_sync_at = created_at + chrono::Duration::seconds(2);
        let locked_at = Some(created_at + chrono::Duration::seconds(3));
        let cursor_expires_at = Some(created_at + chrono::Duration::seconds(4));
        let last_synced_at = Some(created_at + chrono::Duration::seconds(5));
        let source_id = Uuid::new_v4();
        let row = CalendarSyncStateRow {
            source_id,
            next_sync_at,
            locked_at,
            locked_by: Some("worker-1".to_string()),
            cursor_kind: Some("delta".to_string()),
            cursor_value: Some("cursor-1".to_string()),
            cursor_expires_at,
            last_synced_at,
            last_error: Some("none".to_string()),
            created_at,
            updated_at,
        };

        let state = row.into_domain();

        assert_eq!(state.source_id, source_id);
        assert_eq!(state.next_sync_at, next_sync_at);
        assert_eq!(state.locked_at, locked_at);
        assert_eq!(state.locked_by.as_deref(), Some("worker-1"));
        assert_eq!(state.cursor_kind.as_deref(), Some("delta"));
        assert_eq!(state.cursor_value.as_deref(), Some("cursor-1"));
        assert_eq!(state.cursor_expires_at, cursor_expires_at);
        assert_eq!(state.last_synced_at, last_synced_at);
        assert_eq!(state.last_error.as_deref(), Some("none"));
        assert_eq!(state.created_at, created_at);
        assert_eq!(state.updated_at, updated_at);
    }

    #[test]
    fn calendar_oauth_state_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let expires_at = created_at + chrono::Duration::seconds(1);
        let tenant_id = Uuid::new_v4();
        let owner_id = UserId::from(Uuid::new_v4());
        let row = CalendarOauthStateRow {
            state: "oauth-state".to_string(),
            tenant_id,
            owner_id,
            kind: "google".to_string(),
            expires_at,
            created_at,
        };

        let oauth_state = row.into_domain();

        assert_eq!(oauth_state.state, "oauth-state");
        assert_eq!(oauth_state.tenant_id, tenant_id);
        assert_eq!(oauth_state.owner_id, owner_id);
        assert_eq!(oauth_state.kind, "google");
        assert_eq!(oauth_state.expires_at, expires_at);
        assert_eq!(oauth_state.created_at, created_at);
    }

    #[test]
    fn calendar_import_job_row_maps_all_fields_to_domain() {
        let created_at = Utc::now();
        let updated_at = created_at + chrono::Duration::seconds(1);
        let started_at = Some(created_at + chrono::Duration::seconds(2));
        let completed_at = Some(created_at + chrono::Duration::seconds(3));
        let deleted_at = Some(created_at + chrono::Duration::seconds(4));
        let id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let owner_id = UserId::from(Uuid::new_v4());
        let source_id = Uuid::new_v4();
        let claim_token = Some(Uuid::new_v4());
        let row = CalendarImportJobRow {
            id,
            tenant_id,
            owner_id,
            source_id,
            claim_token,
            status: "running".to_string(),
            filename: "calendar.ics".to_string(),
            size_bytes: 4096,
            total_events: 10,
            processed_events: 6,
            failed_events: 1,
            last_error: Some("one bad event".to_string()),
            started_at,
            completed_at,
            deleted_at,
            created_at,
            updated_at,
        };

        let job = row.into_domain();

        assert_eq!(job.id, id);
        assert_eq!(job.tenant_id, tenant_id);
        assert_eq!(job.owner_id, owner_id);
        assert_eq!(job.source_id, source_id);
        assert_eq!(job.claim_token, claim_token);
        assert_eq!(job.status, "running");
        assert_eq!(job.filename, "calendar.ics");
        assert_eq!(job.size_bytes, 4096);
        assert_eq!(job.total_events, 10);
        assert_eq!(job.processed_events, 6);
        assert_eq!(job.failed_events, 1);
        assert_eq!(job.last_error.as_deref(), Some("one bad event"));
        assert_eq!(job.started_at, started_at);
        assert_eq!(job.completed_at, completed_at);
        assert_eq!(job.deleted_at, deleted_at);
        assert_eq!(job.created_at, created_at);
        assert_eq!(job.updated_at, updated_at);
    }

    #[tokio::test]
    #[ignore] // Requires a database with no other enabled administrator.
    async fn admin_recovery_increments_credential_version() {
        let pool = setup_test_db().await;
        let store = MetadataStore::new(pool.clone());
        let suffix = Uuid::new_v4();
        let user = User::new(
            format!("recovery-{suffix}"),
            "Recovery Admin".to_string(),
            "old-hash".to_string(),
            format!("recovery-{suffix}@example.test"),
            true,
            1024,
            Uuid::new_v4(),
        );
        store.create_user(&user).await.unwrap();
        let session_id = Uuid::new_v4();
        let device_token_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO user_sessions (id, user_id, session_token_hash, expires_at, tenant_id) VALUES ($1, $2, $3, NOW() + INTERVAL '1 hour', $4)",
        )
        .bind(session_id)
        .bind(user.id)
        .bind("recovery-session-hash")
        .bind(user.tenant_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO device_tokens (id, user_id, token_hash, device_name) VALUES ($1, $2, $3, 'recovery test')",
        )
        .bind(device_token_id)
        .bind(user.id)
        .bind("recovery-device-hash")
        .execute(&pool)
        .await
        .unwrap();

        store
            .recover_sole_enabled_admin_password_hash("new-hash")
            .await
            .unwrap();
        let credential_version: i64 =
            sqlx::query_scalar("SELECT credential_version FROM users WHERE id = $1")
                .bind(user.id)
                .fetch_one(&pool)
                .await
                .unwrap();

        assert_eq!(credential_version, 1);
        let session_exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user_sessions WHERE id = $1)")
                .bind(session_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let device_revoked: bool =
            sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM device_tokens WHERE id = $1")
                .bind(device_token_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(!session_exists);
        assert!(device_revoked);
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    const TEST_DATABASE_URL: &str = "postgres://rustshare:changeme@localhost:5432/rustshare";

    async fn setup_test_db() -> PgPool {
        let database_url =
            std::env::var("DATABASE_URL").unwrap_or_else(|_| TEST_DATABASE_URL.to_string());
        PgPool::connect(&database_url).await.unwrap()
    }

    async fn setup_metadata_store() -> (MetadataStore, PgPool) {
        let pool = setup_test_db().await;
        let store = MetadataStore::new(pool.clone());
        (store, pool)
    }

    #[tokio::test]
    #[ignore] // Requires database
    async fn test_create_and_find_user() {
        let pool = setup_test_db().await;
        let store = MetadataStore::new(pool.clone());
        let tenant_id = Uuid::new_v4();

        let user = User::new(
            "testuser".to_string(),
            "Test User".to_string(),
            "hash123".to_string(),
            "test@example.com".to_string(),
            false,
            10_737_418_240, // 10GB
            tenant_id,
        );

        store.create_user(&user).await.unwrap();

        let found = store.find_user_by_email("test@example.com").await.unwrap();
        assert!(found.is_some());
        let found_user = found.unwrap();
        assert_eq!(found_user.email, "test@example.com");
        assert_eq!(found_user.username, "testuser");

        // Cleanup
        sqlx::query("DELETE FROM users WHERE email = $1")
            .bind("test@example.com")
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_file_crud() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();

        // First create a user to own the file
        let owner = User::new(
            "fileowner".to_string(),
            "File Owner".to_string(),
            "hash456".to_string(),
            "fileowner@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&owner).await.unwrap();

        // Create a file
        let file = File::new(
            "test-document.pdf".to_string(),
            "/Documents/test-document.pdf".to_string(),
            "abc123def456hash".to_string(),
            2048,
            "application/pdf".to_string(),
            None, // No parent folder
            owner.id,
            tenant_id,
        );

        // Test: create_file
        store.create_file(&file).await.unwrap();

        // Test: find_file_by_id
        let found = store.find_file_by_id(file.id, owner.id).await.unwrap();
        assert!(found.is_some());
        let found_file = found.unwrap();
        assert_eq!(found_file.id, file.id);
        assert_eq!(found_file.name, "test-document.pdf");
        assert_eq!(found_file.path, "/Documents/test-document.pdf");
        assert_eq!(found_file.content_hash, "abc123def456hash");
        assert_eq!(found_file.size, 2048);
        assert_eq!(found_file.mime_type, "application/pdf");
        assert_eq!(found_file.owner_id, owner.id);
        assert_eq!(found_file.current_version, 1);

        // Test: update_file (modify name and size)
        let mut updated_file = found_file.clone();
        updated_file.name = "renamed-document.pdf".to_string();
        updated_file.size = 4096;
        store.update_file(&updated_file).await.unwrap();

        let found_updated = store
            .find_file_by_id(file.id, owner.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found_updated.name, "renamed-document.pdf");
        assert_eq!(found_updated.size, 4096);

        // Test: list_files (with no parent_id filter)
        let files = store.list_files(None, owner.id, tenant_id).await.unwrap();
        assert!(!files.is_empty());
        assert!(files.iter().any(|f| f.id == file.id));

        // Test: delete_file
        store.delete_file(file.id, owner.id).await.unwrap();
        let not_found = store.find_file_by_id(file.id, owner.id).await.unwrap();
        assert!(not_found.is_none());

        // Cleanup user
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(owner.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_file_versions() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();

        // First create a user to own the file
        let user = User::new(
            "versionuser".to_string(),
            "Version User".to_string(),
            "hash789".to_string(),
            "versionuser@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&user).await.unwrap();

        // Create a file
        let file = File::new(
            "versioned-doc.txt".to_string(),
            "/Documents/versioned-doc.txt".to_string(),
            "hash1".to_string(),
            100,
            "text/plain".to_string(),
            None,
            user.id,
            tenant_id,
        );
        store.create_file(&file).await.unwrap();

        // Create file version 1
        let version1 = FileVersion::new(
            file.id,
            1,
            "hash1".to_string(),
            100,
            user.id,
            Some("Initial version".to_string()),
            tenant_id,
        );
        store.create_file_version(&version1).await.unwrap();

        // Create file version 2
        let version2 = FileVersion::new(
            file.id,
            2,
            "hash2".to_string(),
            200,
            user.id,
            Some("Second version".to_string()),
            tenant_id,
        );
        store.create_file_version(&version2).await.unwrap();

        // Create file version 3
        let version3 = FileVersion::new(
            file.id,
            3,
            "hash3".to_string(),
            300,
            user.id,
            None,
            tenant_id,
        );
        store.create_file_version(&version3).await.unwrap();

        // Test: list_file_versions (should be in DESC order: 3, 2, 1)
        let versions = store.list_file_versions(file.id, user.id).await.unwrap();
        assert_eq!(versions.len(), 3);
        assert_eq!(versions[0].version_number, 3);
        assert_eq!(versions[1].version_number, 2);
        assert_eq!(versions[2].version_number, 1);
        assert_eq!(versions[0].content_hash, "hash3");
        assert_eq!(versions[1].content_hash, "hash2");
        assert_eq!(versions[2].content_hash, "hash1");

        // Test: find_file_version (find version 2)
        let found_version = store.find_file_version(file.id, 2, user.id).await.unwrap();
        assert!(found_version.is_some());
        let found = found_version.unwrap();
        assert_eq!(found.version_number, 2);
        assert_eq!(found.content_hash, "hash2");
        assert_eq!(found.size, 200);
        assert_eq!(found.created_by, user.id);
        assert_eq!(found.change_description, Some("Second version".to_string()));

        // Test: find_file_version (non-existent version)
        let not_found = store.find_file_version(file.id, 99, user.id).await.unwrap();
        assert!(not_found.is_none());

        // Cleanup (file_versions will cascade delete with file)
        sqlx::query("DELETE FROM files WHERE id = $1")
            .bind(file.id)
            .execute(&pool)
            .await
            .unwrap();

        // Cleanup user
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_folder_crud() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();

        // First create a user to own the folders
        let owner = User::new(
            "folderowner".to_string(),
            "Folder Owner".to_string(),
            "hashabc".to_string(),
            "folderowner@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&owner).await.unwrap();

        // Test: create_folder (root folder)
        let root_folder = Folder::new_root(owner.id, tenant_id);
        store.create_folder(&root_folder).await.unwrap();

        // Test: find_folder_by_id
        let found = store
            .find_folder_by_id(root_folder.id, owner.id)
            .await
            .unwrap();
        assert!(found.is_some());
        let found_folder = found.unwrap();
        assert_eq!(found_folder.id, root_folder.id);
        assert_eq!(found_folder.name, "Root");
        assert_eq!(found_folder.path, "/Root");
        assert_eq!(found_folder.parent_folder_id, None);
        assert_eq!(found_folder.owner_id, owner.id);

        // Test: create_folder (child folder - Documents)
        let docs_folder = Folder::new_child(
            "Documents".to_string(),
            "/Documents".to_string(),
            root_folder.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&docs_folder).await.unwrap();

        // Test: create_folder (child folder - Photos)
        let photos_folder = Folder::new_child(
            "Photos".to_string(),
            "/Photos".to_string(),
            root_folder.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&photos_folder).await.unwrap();

        // Test: create_folder (nested folder - Documents/Work)
        let work_folder = Folder::new_child(
            "Work".to_string(),
            "/Documents/Work".to_string(),
            docs_folder.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&work_folder).await.unwrap();

        // Test: create_folder (deeply nested folder - Documents/Work/Projects)
        let projects_folder = Folder::new_child(
            "Projects".to_string(),
            "/Documents/Work/Projects".to_string(),
            work_folder.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&projects_folder).await.unwrap();

        // Test: list_folders (root level - should return Documents and Photos)
        let root_children = store
            .list_folders(Some(root_folder.id), owner.id, tenant_id)
            .await
            .unwrap();
        assert_eq!(root_children.len(), 2);
        assert!(root_children.iter().any(|f| f.name == "Documents"));
        assert!(root_children.iter().any(|f| f.name == "Photos"));

        // Test: list_folders (Documents children - should return Work)
        let docs_children = store
            .list_folders(Some(docs_folder.id), owner.id, tenant_id)
            .await
            .unwrap();
        assert_eq!(docs_children.len(), 1);
        assert_eq!(docs_children[0].name, "Work");

        // Test: list_folders (no parent - should return root folder)
        let root_folders = store.list_folders(None, owner.id, tenant_id).await.unwrap();
        assert_eq!(root_folders.len(), 1);
        assert_eq!(root_folders[0].name, "Root");

        // Test: find_descendant_folders (should find all descendants of Documents)
        let descendants = store
            .find_descendant_folders(docs_folder.id, owner.id)
            .await
            .unwrap();
        // Should include: Documents, Work, Projects (3 folders)
        assert_eq!(descendants.len(), 3);
        assert!(descendants.iter().any(|f| f.name == "Documents"));
        assert!(descendants.iter().any(|f| f.name == "Work"));
        assert!(descendants.iter().any(|f| f.name == "Projects"));

        // Test: find_descendant_folders (leaf folder should only return itself)
        let leaf_descendants = store
            .find_descendant_folders(projects_folder.id, owner.id)
            .await
            .unwrap();
        assert_eq!(leaf_descendants.len(), 1);
        assert_eq!(leaf_descendants[0].name, "Projects");

        // Test: update_folder (rename Photos to Pictures)
        let mut updated_photos = photos_folder.clone();
        updated_photos.name = "Pictures".to_string();
        updated_photos.path = "/Pictures".to_string();
        updated_photos.updated_at = chrono::Utc::now();
        store.update_folder(&updated_photos).await.unwrap();

        let found_updated = store
            .find_folder_by_id(photos_folder.id, owner.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found_updated.name, "Pictures");
        assert_eq!(found_updated.path, "/Pictures");

        // Test: delete_folder (delete leaf folder first)
        store
            .delete_folder(projects_folder.id, owner.id)
            .await
            .unwrap();
        let not_found = store
            .find_folder_by_id(projects_folder.id, owner.id)
            .await
            .unwrap();
        assert!(not_found.is_none());

        // Verify descendants updated after deletion
        let updated_descendants = store
            .find_descendant_folders(docs_folder.id, owner.id)
            .await
            .unwrap();
        assert_eq!(updated_descendants.len(), 2); // Only Documents and Work remain
        assert!(!updated_descendants.iter().any(|f| f.name == "Projects"));

        // Cleanup: Delete folders (cascade will handle children)
        // Delete in order: leaf -> parent
        sqlx::query("DELETE FROM folders WHERE id = $1")
            .bind(work_folder.id)
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query("DELETE FROM folders WHERE id = $1")
            .bind(docs_folder.id)
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query("DELETE FROM folders WHERE id = $1")
            .bind(photos_folder.id)
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query("DELETE FROM folders WHERE id = $1")
            .bind(root_folder.id)
            .execute(&pool)
            .await
            .unwrap();

        // Cleanup user
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(owner.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_share_crud() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();

        // First create a user to own the file
        let owner = User::new(
            "shareowner".to_string(),
            "Share Owner".to_string(),
            "hashxyz".to_string(),
            "shareowner@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&owner).await.unwrap();

        // Create a file to share
        let file = File::new(
            "shareable-document.pdf".to_string(),
            "/Documents/shareable-document.pdf".to_string(),
            "abcdef123456hash".to_string(),
            3072,
            "application/pdf".to_string(),
            None,
            owner.id,
            tenant_id,
        );
        store.create_file(&file).await.unwrap();

        // Test: create_share
        let share_token = Uuid::new_v4().to_string();
        let share = Share::new(
            file.id,
            share_token.clone(),
            owner.id,
            SharePermissions::View,
            Some("hashed_password".to_string()),
            None,
            tenant_id,
        );
        store.create_share(&share).await.unwrap();

        // Test: get_share_by_token
        let found_by_token = store
            .get_share_by_token(&share_token, tenant_id)
            .await
            .unwrap();
        assert!(found_by_token.is_some());
        let found_share = found_by_token.unwrap();
        assert_eq!(found_share.id, share.id);
        assert_eq!(found_share.share_token, Some(share_token.clone()));
        assert_eq!(found_share.file_id, Some(file.id));
        assert_eq!(found_share.permissions, SharePermissions::View);
        assert_eq!(
            found_share.password_hash,
            Some("hashed_password".to_string())
        );
        assert_eq!(found_share.access_count, 0);

        // Test: get_share
        let found_by_id = store.get_share(share.id, owner.id).await.unwrap();
        assert!(found_by_id.is_some());
        let found_share_by_id = found_by_id.unwrap();
        assert_eq!(found_share_by_id.id, share.id);
        assert_eq!(found_share_by_id.share_token, Some(share_token.clone()));

        // Create a second share for the same file
        let share_token_2 = Uuid::new_v4().to_string();
        let share2 = Share::new(
            file.id,
            share_token_2.clone(),
            owner.id,
            SharePermissions::Edit,
            None,
            None,
            tenant_id,
        );
        store.create_share(&share2).await.unwrap();

        // Test: get_file_shares
        let file_shares = store.get_file_shares(file.id).await.unwrap();
        assert_eq!(file_shares.len(), 2);
        assert!(file_shares
            .iter()
            .any(|s| s.share_token == Some(share_token.clone())));
        assert!(file_shares
            .iter()
            .any(|s| s.share_token == Some(share_token_2.clone())));

        // Test: increment_share_access
        store.increment_share_access(share.id).await.unwrap();
        let updated = store.get_share(share.id, owner.id).await.unwrap().unwrap();
        assert_eq!(updated.access_count, 1);

        // Test: log_share_access
        store
            .log_share_access(ShareAccessLogEntry {
                share_id: share.id,
                ip_address: Some("192.168.1.1".to_string()),
                user_agent: Some("Mozilla/5.0".to_string()),
                action: "access".to_string(),
                success: true,
                actor_type: Some("public_share_session".to_string()),
                actor_label: Some("Uploader".to_string()),
                share_session_id: Some(Uuid::new_v4()),
                share_session_subject: Some("share:test".to_string()),
            })
            .await
            .unwrap();

        // Test: update_share
        let mut updated_share = found_share.clone();
        updated_share.password_hash = Some("new_hashed_password".to_string());
        store.update_share(&updated_share).await.unwrap();

        let after_update = store.get_share(share.id, owner.id).await.unwrap().unwrap();
        assert_eq!(
            after_update.password_hash,
            Some("new_hashed_password".to_string())
        );

        // Test: revoke_share
        store.revoke_share(share.id, owner.id).await.unwrap();

        // After revoke, share should not appear in get_file_shares (only active shares)
        let active_shares = store.get_file_shares(file.id).await.unwrap();
        assert_eq!(active_shares.len(), 1);
        assert!(active_shares
            .iter()
            .all(|s| s.share_token == Some(share_token_2.clone())));

        // But should still be retrievable by ID
        let revoked_share = store.get_share(share.id, owner.id).await.unwrap();
        assert!(revoked_share.is_some());

        // Cleanup
        sqlx::query("DELETE FROM shares WHERE file_id = $1")
            .bind(file.id)
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query("DELETE FROM files WHERE id = $1")
            .bind(file.id)
            .execute(&pool)
            .await
            .unwrap();

        // Cleanup user
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(owner.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires database
    async fn test_get_public_shares_excludes_group_shares() {
        let (store, pool) = setup_metadata_store().await;

        // Create test user and group
        let user_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();

        // Create user
        let owner = User::new(
            format!("testowner_{}", user_id),
            "Test Owner".to_string(),
            "hash123".to_string(),
            format!("testowner_{}@example.com", user_id),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&owner).await.unwrap();

        // Create file
        let file = File::new(
            "test-document.pdf".to_string(),
            "/Documents/test-document.pdf".to_string(),
            "content_hash".to_string(),
            1024,
            "application/pdf".to_string(),
            None,
            owner.id,
            tenant_id,
        );
        store.create_file(&file).await.unwrap();

        // Create public share
        let public_share = Share {
            id: Uuid::new_v4(),
            file_id: Some(file.id),
            folder_id: None,
            share_token: Some(Uuid::new_v4().to_string()),
            permissions: SharePermissions::View,
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: None,
            recipient_group_id: None,
            created_by: owner.id,
            created_at: Utc::now(),
            revoked_at: None,
            tenant_id,
        };
        store.create_share(&public_share).await.unwrap();

        // Create backing group row for the FK used by recipient_group_id.
        let group_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO user_groups (id, name, description, created_by)
            VALUES ($1, $2, $3, $4)
            "#,
        )
        .bind(group_id)
        .bind(format!("test-group-{}", group_id))
        .bind(Some("Test group".to_string()))
        .bind(owner.id)
        .execute(&pool)
        .await
        .unwrap();

        // Create group share (same file)
        let group_share = Share {
            id: Uuid::new_v4(),
            file_id: Some(file.id),
            folder_id: None,
            share_token: None,
            permissions: SharePermissions::Edit,
            password_hash: None,
            expires_at: None,
            upload_only: false,
            access_count: 0,
            recipient_user_id: None,
            recipient_group_id: Some(group_id),
            created_by: owner.id,
            created_at: Utc::now(),
            revoked_at: None,
            tenant_id,
        };
        store.create_share(&group_share).await.unwrap();

        // Query public shares
        let public_shares = store.get_user_public_shares(owner.id).await.unwrap();

        // Should only return 1 (the public share), not 2
        assert_eq!(public_shares.len(), 1);
        assert_eq!(public_shares[0].share.id, public_share.id);

        // Cleanup
        sqlx::query("DELETE FROM shares WHERE file_id = $1")
            .bind(file.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM files WHERE id = $1")
            .bind(file.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM user_groups WHERE id = $1")
            .bind(group_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(owner.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_cross_user_file_isolation() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();
        let suffix = Uuid::new_v4().to_string();

        let user_a = User::new(
            format!("user_a_{}", suffix),
            "User A".to_string(),
            "hash_a".to_string(),
            format!("user_a_{}@example.com", suffix),
            false,
            10_737_418_240,
            tenant_id,
        );
        let user_b = User::new(
            format!("user_b_{}", suffix),
            "User B".to_string(),
            "hash_b".to_string(),
            format!("user_b_{}@example.com", suffix),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&user_a).await.unwrap();
        store.create_user(&user_b).await.unwrap();

        let file = File::new(
            "secret.pdf".to_string(),
            "/secret.pdf".to_string(),
            "hash".to_string(),
            1024,
            "application/pdf".to_string(),
            None,
            user_a.id,
            tenant_id,
        );
        store.create_file(&file).await.unwrap();

        // User B should NOT be able to find User A's file
        let found = store.find_file_by_id(file.id, user_b.id).await.unwrap();
        assert!(found.is_none(), "User B should not find User A's file");

        // User B should NOT be able to delete User A's file
        let result = store.delete_file(file.id, user_b.id).await;
        assert!(
            result.is_ok(),
            "delete_file should not error for non-existent (to B) file"
        );
        // File should still exist for User A
        let still_exists = store.find_file_by_id(file.id, user_a.id).await.unwrap();
        assert!(still_exists.is_some(), "User A's file should still exist");

        // Cleanup
        store.delete_file(file.id, user_a.id).await.unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1 OR id = $2")
            .bind(user_a.id)
            .bind(user_b.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_cross_user_folder_isolation() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();
        let suffix = Uuid::new_v4().to_string();

        let user_a = User::new(
            format!("user_a_{}", suffix),
            "User A".to_string(),
            "hash_a".to_string(),
            format!("user_a_{}@example.com", suffix),
            false,
            10_737_418_240,
            tenant_id,
        );
        let user_b = User::new(
            format!("user_b_{}", suffix),
            "User B".to_string(),
            "hash_b".to_string(),
            format!("user_b_{}@example.com", suffix),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&user_a).await.unwrap();
        store.create_user(&user_b).await.unwrap();

        let folder = Folder::new_root(user_a.id, tenant_id);
        store.create_folder(&folder).await.unwrap();

        // User B should NOT be able to find User A's folder
        let found = store.find_folder_by_id(folder.id, user_b.id).await.unwrap();
        assert!(found.is_none(), "User B should not find User A's folder");

        // User B should NOT be able to delete User A's folder
        let result = store.delete_folder(folder.id, user_b.id).await;
        assert!(
            result.is_ok(),
            "delete_folder should not error for non-existent (to B) folder"
        );
        // Folder should still exist for User A
        let still_exists = store.find_folder_by_id(folder.id, user_a.id).await.unwrap();
        assert!(still_exists.is_some(), "User A's folder should still exist");

        // Cleanup
        store.delete_folder(folder.id, user_a.id).await.unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1 OR id = $2")
            .bind(user_a.id)
            .bind(user_b.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_cross_user_share_isolation() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();
        let suffix = Uuid::new_v4().to_string();

        let user_a = User::new(
            format!("user_a_{}", suffix),
            "User A".to_string(),
            "hash_a".to_string(),
            format!("user_a_{}@example.com", suffix),
            false,
            10_737_418_240,
            tenant_id,
        );
        let user_b = User::new(
            format!("user_b_{}", suffix),
            "User B".to_string(),
            "hash_b".to_string(),
            format!("user_b_{}@example.com", suffix),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&user_a).await.unwrap();
        store.create_user(&user_b).await.unwrap();

        let file = File::new(
            "shared.pdf".to_string(),
            "/shared.pdf".to_string(),
            "hash".to_string(),
            1024,
            "application/pdf".to_string(),
            None,
            user_a.id,
            tenant_id,
        );
        store.create_file(&file).await.unwrap();

        // Create a public link share (no recipient) so User B has no access
        let share = Share::new(
            file.id,
            "token".to_string(),
            user_a.id,
            rustshare_core::domain::SharePermissions::View,
            None,
            None,
            tenant_id,
        );
        store.create_share(&share).await.unwrap();

        // User B should NOT be able to get User A's share by ID
        let found = store.get_share(share.id, user_b.id).await.unwrap();
        assert!(
            found.is_none(),
            "User B should not get User A's share by ID"
        );

        // User B should NOT be able to revoke User A's share
        let result = store.revoke_share(share.id, user_b.id).await;
        assert!(
            result.is_ok(),
            "revoke_share should not error for non-existent (to B) share"
        );
        // Share should still exist
        let still_exists = store.get_share(share.id, user_a.id).await.unwrap();
        assert!(still_exists.is_some(), "User A's share should still exist");

        // Cleanup
        sqlx::query("DELETE FROM shares WHERE id = $1")
            .bind(share.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM files WHERE id = $1")
            .bind(file.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1 OR id = $2")
            .bind(user_a.id)
            .bind(user_b.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_find_files_in_folders() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();

        let owner = User::new(
            "filefinder".to_string(),
            "File Finder".to_string(),
            "hash".to_string(),
            "filefinder@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&owner).await.unwrap();

        // Create folder hierarchy: Root > Documents > Work
        let root = Folder::new_root(owner.id, tenant_id);
        store.create_folder(&root).await.unwrap();

        let docs = Folder::new_child(
            "Documents".to_string(),
            "/Documents".to_string(),
            root.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&docs).await.unwrap();

        let work = Folder::new_child(
            "Work".to_string(),
            "/Documents/Work".to_string(),
            docs.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&work).await.unwrap();

        // Create files in different folders
        let file_in_docs = File::new(
            "report.pdf".to_string(),
            "/Documents/report.pdf".to_string(),
            "hash1".to_string(),
            1024,
            "application/pdf".to_string(),
            Some(docs.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&file_in_docs).await.unwrap();

        let file_in_work = File::new(
            "notes.txt".to_string(),
            "/Documents/Work/notes.txt".to_string(),
            "hash2".to_string(),
            512,
            "text/plain".to_string(),
            Some(work.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&file_in_work).await.unwrap();

        let file_in_root = File::new(
            "rootfile.txt".to_string(),
            "/rootfile.txt".to_string(),
            "hash3".to_string(),
            256,
            "text/plain".to_string(),
            Some(root.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&file_in_root).await.unwrap();

        // Query files in Documents and Work
        let folder_ids = vec![docs.id, work.id];
        let files = store
            .find_files_in_folders(&folder_ids, owner.id, tenant_id)
            .await
            .unwrap();

        assert_eq!(files.len(), 2, "Should find 2 files in Documents + Work");
        assert!(files.iter().any(|f| f.name == "report.pdf"));
        assert!(files.iter().any(|f| f.name == "notes.txt"));

        // Query files in root only
        let root_files = store
            .find_files_in_folders(&[root.id], owner.id, tenant_id)
            .await
            .unwrap();
        assert_eq!(root_files.len(), 1);
        assert_eq!(root_files[0].name, "rootfile.txt");

        // Query empty folder list
        let empty = store
            .find_files_in_folders(&[], owner.id, tenant_id)
            .await
            .unwrap();
        assert!(empty.is_empty());

        // Cleanup
        sqlx::query("DELETE FROM files WHERE owner_id = $1")
            .bind(owner.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM folders WHERE owner_id = $1")
            .bind(owner.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(owner.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_record_login_failure_concurrent() {
        let (store, pool) = setup_metadata_store().await;
        let ip = "192.168.1.1";

        // Ensure login protection is enabled and max attempts is high enough
        // so the concurrent tasks don't trigger a block before reaching 10.
        store
            .update_security_config(Some(true), Some(100), None)
            .await
            .unwrap();

        // Clean up any existing attempts for this IP
        sqlx::query("DELETE FROM login_attempts WHERE ip_address = $1")
            .bind(ip)
            .execute(&pool)
            .await
            .unwrap();

        // Spawn 10 concurrent tasks, each recording a login failure
        let mut handles = Vec::new();
        for _ in 0..10 {
            let store = store.clone();
            let ip = ip.to_string();
            handles.push(tokio::spawn(async move {
                store.record_login_failure(&ip).await.unwrap();
            }));
        }

        for handle in handles {
            handle.await.unwrap();
        }

        // Verify the final failed_count is exactly 10
        let row = sqlx::query("SELECT failed_count FROM login_attempts WHERE ip_address = $1")
            .bind(ip)
            .fetch_one(&pool)
            .await
            .unwrap();

        let failed_count: i32 = row.try_get("failed_count").unwrap();
        assert_eq!(
            failed_count, 10,
            "Concurrent login failures should sum to exactly 10"
        );

        // Clean up
        sqlx::query("DELETE FROM login_attempts WHERE ip_address = $1")
            .bind(ip)
            .execute(&pool)
            .await
            .unwrap();

        // Restore default security config
        store
            .update_security_config(Some(true), Some(5), Some(15))
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_empty_trash_returns_deleted_file_ids_including_cascade_children() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();

        let owner = User::new(
            "trashtestowner".to_string(),
            "Trash Test Owner".to_string(),
            "hashabc".to_string(),
            "trashtestowner@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&owner).await.unwrap();

        let root = Folder::new_root(owner.id, tenant_id);
        store.create_folder(&root).await.unwrap();

        let trashed_parent = Folder::new_child(
            "TrashedParent".to_string(),
            "/TrashedParent".to_string(),
            root.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&trashed_parent).await.unwrap();

        let trashed_child = Folder::new_child(
            "TrashedChild".to_string(),
            "/TrashedParent/TrashedChild".to_string(),
            trashed_parent.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&trashed_child).await.unwrap();

        // Directly trashed file at the root level.
        let direct_trashed_file = File::new(
            "direct-trashed.txt".to_string(),
            "/direct-trashed.txt".to_string(),
            "hash-direct".to_string(),
            128,
            "text/plain".to_string(),
            Some(root.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&direct_trashed_file).await.unwrap();

        // File inside a trashed folder (cascade).
        let cascade_file = File::new(
            "cascade-file.txt".to_string(),
            "/TrashedParent/TrashedChild/cascade-file.txt".to_string(),
            "hash-cascade".to_string(),
            256,
            "text/plain".to_string(),
            Some(trashed_child.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&cascade_file).await.unwrap();

        // File inside a trashed folder but not directly trashed itself.
        let cascade_parent_file = File::new(
            "cascade-parent-file.txt".to_string(),
            "/TrashedParent/cascade-parent-file.txt".to_string(),
            "hash-cascade-parent".to_string(),
            512,
            "text/plain".to_string(),
            Some(trashed_parent.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&cascade_parent_file).await.unwrap();

        // Non-trashed file that should remain untouched.
        let kept_file = File::new(
            "kept-file.txt".to_string(),
            "/kept-file.txt".to_string(),
            "hash-kept".to_string(),
            1024,
            "text/plain".to_string(),
            Some(root.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&kept_file).await.unwrap();

        // Another user in the same tenant whose folder is nested under the
        // owner's trashed folder. Their files must not be reported as deleted.
        let other_user = User::new(
            "trashtestother".to_string(),
            "Trash Test Other".to_string(),
            "hashother".to_string(),
            "trashtestother@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&other_user).await.unwrap();

        let other_root = Folder::new_root(other_user.id, tenant_id);
        store.create_folder(&other_root).await.unwrap();

        let other_child = Folder::new_child(
            "OtherChild".to_string(),
            "/TrashedParent/OtherChild".to_string(),
            trashed_parent.id,
            other_user.id,
            tenant_id,
        );
        store.create_folder(&other_child).await.unwrap();

        let other_file = File::new(
            "other-file.txt".to_string(),
            "/TrashedParent/OtherChild/other-file.txt".to_string(),
            "hash-other".to_string(),
            64,
            "text/plain".to_string(),
            Some(other_child.id),
            other_user.id,
            tenant_id,
        );
        store.create_file(&other_file).await.unwrap();

        // Mark the direct file and folder hierarchy as trashed.
        let now = Utc::now();
        sqlx::query("UPDATE files SET deleted_at = $1 WHERE id = $2")
            .bind(now)
            .bind(direct_trashed_file.id)
            .execute(&pool)
            .await
            .unwrap();
        for id in [trashed_parent.id, trashed_child.id] {
            sqlx::query("UPDATE folders SET deleted_at = $1 WHERE id = $2")
                .bind(now)
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }

        let deleted_ids = store.empty_trash(owner.id, tenant_id).await.unwrap();

        assert!(
            deleted_ids.contains(&direct_trashed_file.id),
            "directly trashed file should be reported"
        );
        assert!(
            deleted_ids.contains(&cascade_file.id),
            "file in nested trashed folder should be reported"
        );
        assert!(
            deleted_ids.contains(&cascade_parent_file.id),
            "file in trashed parent folder should be reported"
        );
        assert!(
            !deleted_ids.contains(&kept_file.id),
            "non-trashed file should not be reported"
        );
        assert!(
            !deleted_ids.contains(&other_file.id),
            "other user's file should not be reported"
        );

        // Cleanup any rows that survived (empty_trash deletes trashed items).
        for user_id in [owner.id, other_user.id] {
            sqlx::query("DELETE FROM files WHERE owner_id = $1")
                .bind(user_id)
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM folders WHERE owner_id = $1")
                .bind(user_id)
                .execute(&pool)
                .await
                .unwrap();
        }
        for user_id in [owner.id, other_user.id] {
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(&pool)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    #[ignore] // Requires DATABASE_URL
    async fn test_clean_old_trash_returns_aged_deleted_file_ids_including_cascade_children() {
        let (store, pool) = setup_metadata_store().await;
        let tenant_id = Uuid::new_v4();

        let owner = User::new(
            "oldtrashtestowner".to_string(),
            "Old Trash Test Owner".to_string(),
            "hashdef".to_string(),
            "oldtrashtestowner@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&owner).await.unwrap();

        let root = Folder::new_root(owner.id, tenant_id);
        store.create_folder(&root).await.unwrap();

        let old_trashed_parent = Folder::new_child(
            "OldTrashedParent".to_string(),
            "/OldTrashedParent".to_string(),
            root.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&old_trashed_parent).await.unwrap();

        let old_trashed_child = Folder::new_child(
            "OldTrashedChild".to_string(),
            "/OldTrashedParent/OldTrashedChild".to_string(),
            old_trashed_parent.id,
            owner.id,
            tenant_id,
        );
        store.create_folder(&old_trashed_child).await.unwrap();

        let old_direct_file = File::new(
            "old-direct.txt".to_string(),
            "/old-direct.txt".to_string(),
            "hash-old-direct".to_string(),
            128,
            "text/plain".to_string(),
            Some(root.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&old_direct_file).await.unwrap();

        let old_cascade_file = File::new(
            "old-cascade.txt".to_string(),
            "/OldTrashedParent/OldTrashedChild/old-cascade.txt".to_string(),
            "hash-old-cascade".to_string(),
            256,
            "text/plain".to_string(),
            Some(old_trashed_child.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&old_cascade_file).await.unwrap();

        // Recent trashed file should not be cleaned.
        let recent_trashed_file = File::new(
            "recent-trashed.txt".to_string(),
            "/recent-trashed.txt".to_string(),
            "hash-recent".to_string(),
            512,
            "text/plain".to_string(),
            Some(root.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&recent_trashed_file).await.unwrap();

        // Non-trashed file should remain untouched.
        let kept_file = File::new(
            "kept-old.txt".to_string(),
            "/kept-old.txt".to_string(),
            "hash-kept-old".to_string(),
            1024,
            "text/plain".to_string(),
            Some(root.id),
            owner.id,
            tenant_id,
        );
        store.create_file(&kept_file).await.unwrap();

        // Another user in the same tenant whose folder is nested under the
        // owner's trashed folder. Their files must not be reported as deleted.
        let other_user = User::new(
            "oldtrashtestother".to_string(),
            "Old Trash Test Other".to_string(),
            "hashother".to_string(),
            "oldtrashtestother@example.com".to_string(),
            false,
            10_737_418_240,
            tenant_id,
        );
        store.create_user(&other_user).await.unwrap();

        let other_root = Folder::new_root(other_user.id, tenant_id);
        store.create_folder(&other_root).await.unwrap();

        let other_child = Folder::new_child(
            "OtherChild".to_string(),
            "/OldTrashedParent/OtherChild".to_string(),
            old_trashed_parent.id,
            other_user.id,
            tenant_id,
        );
        store.create_folder(&other_child).await.unwrap();

        let other_file = File::new(
            "other-old-file.txt".to_string(),
            "/OldTrashedParent/OtherChild/other-old-file.txt".to_string(),
            "hash-other-old".to_string(),
            64,
            "text/plain".to_string(),
            Some(other_child.id),
            other_user.id,
            tenant_id,
        );
        store.create_file(&other_file).await.unwrap();

        let old_deleted_at = Utc::now() - chrono::Duration::days(10);
        let recent_deleted_at = Utc::now() - chrono::Duration::days(1);

        for id in [old_direct_file.id, old_cascade_file.id] {
            sqlx::query("UPDATE files SET deleted_at = $1 WHERE id = $2")
                .bind(old_deleted_at)
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }

        sqlx::query("UPDATE files SET deleted_at = $1 WHERE id = $2")
            .bind(recent_deleted_at)
            .bind(recent_trashed_file.id)
            .execute(&pool)
            .await
            .unwrap();

        for id in [old_trashed_parent.id, old_trashed_child.id] {
            sqlx::query("UPDATE folders SET deleted_at = $1 WHERE id = $2")
                .bind(old_deleted_at)
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }

        let deleted_ids = store.clean_old_trash(owner.id, tenant_id, 7).await.unwrap();

        assert!(
            deleted_ids.contains(&old_direct_file.id),
            "aged directly trashed file should be reported"
        );
        assert!(
            deleted_ids.contains(&old_cascade_file.id),
            "file in aged trashed folder should be reported"
        );
        assert!(
            !deleted_ids.contains(&recent_trashed_file.id),
            "recently trashed file should not be reported"
        );
        assert!(
            !deleted_ids.contains(&kept_file.id),
            "non-trashed file should not be reported"
        );
        assert!(
            !deleted_ids.contains(&other_file.id),
            "other user's file should not be reported"
        );

        // Cleanup any rows that survived.
        for user_id in [owner.id, other_user.id] {
            sqlx::query("DELETE FROM files WHERE owner_id = $1")
                .bind(user_id)
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM folders WHERE owner_id = $1")
                .bind(user_id)
                .execute(&pool)
                .await
                .unwrap();
        }
        for user_id in [owner.id, other_user.id] {
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
}
