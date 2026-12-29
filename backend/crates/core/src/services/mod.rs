pub mod ai;
mod ai_service;
mod chat_integration;
mod email_service;
pub mod eml_parser;
mod errors;
mod file_service;
mod folder_service;
mod keyword_index;
mod notification_errors;
mod notification_service;
mod permission_resolver;
mod scim_service;
mod scim_v2_service;
mod search_service;
mod share_errors;
mod share_service;
mod thumbnail_service;
mod upload_service;
pub mod upload_session;
#[allow(deprecated)]
mod user_share_service;
mod vault_service;
mod vault_sync_service;

pub use ai::{
    can_access, is_hidden_file_for_path, is_hidden_file_name, validate_and_project, ContentIndexer,
    EmbeddingGenerator, EmbeddingPolicy, InMemoryVectorStore, IndexAclProjection, IndexVisibility,
    IndexedDocument, NoteAclPayload, RetrievalPrincipal, SimpleEmbeddingGenerator, VectorStore,
};
pub use ai_service::{AiError, AiService, FileSummary, SemanticSearchResult, SourceCitation};
pub use chat_integration::{
    resolve_chat_webhook_socket_addrs, validate_chat_webhook_url, ChatEvent, ChatEventPayload,
    ChatEventType, ChatIntegrationError, ChatIntegrationService,
    EventStoreOps as ChatEventStoreOps, IncomingChatEvent,
    MetadataStoreOps as ChatMetadataStoreOps, UnfurlMetadata, UnfurlRequest, UnfurlResponse,
    WebhookDispatcher, MAX_CHAT_EVENT_REQUEST_BYTES,
};
pub use email_service::{EmailError, OutboundEmail, OutboundMailMessage, SmtpAttachment};
pub use eml_parser::{EmlParseError, ParsedAddress, ParsedAttachment, ParsedMail};
pub use errors::{FileError, FolderError, VaultSyncError};
pub use file_service::{
    file_lifecycle_event_after, validate_connector_relative_path, ConnectorFileImport,
    ConnectorFileProvenance, EventStoreOps as FileEventStoreOps, FileDeleteSnapshot, FileService,
    FileUploadActor, IntegrationEventActor, IntegrationEventFacts, IntegrationEventPublisher,
    IntegrationPublishError, MetadataStoreOps as FileMetadataStoreOps, ObjectStoreOps,
};
pub use folder_service::{
    EventStoreOps as FolderEventStoreOps, FolderMetadataError, FolderService,
    MetadataStoreOps as FolderMetadataStoreOps,
};
pub use keyword_index::KeywordIndexer;
pub use notification_errors::NotificationError;
pub use notification_service::{
    CreateNotification, NotificationRepositoryOps, NotificationService,
};
pub use permission_resolver::{
    PermissionResolver, PermissionResolverOps, PermissionResult, PermissionSource, Resource,
    ResourcePermissionChecker,
};
pub use scim_service::{
    GroupRecord, ScimAction, ScimEmail, ScimError, ScimGroup, ScimGroupResult, ScimMember,
    ScimName, ScimRepository, ScimRepositoryError, ScimService, ScimUser, ScimUserResult,
};
pub use scim_v2_service::{
    parse_filter, FilterOperator, ScimFilter, ScimPatchOperation, ScimPatchRequest, ScimSchemas,
    ScimV2Address, ScimV2AuthScheme, ScimV2BulkConfig, ScimV2Email, ScimV2Error,
    ScimV2ErrorResponse, ScimV2FilterConfig, ScimV2Group, ScimV2GroupRecord, ScimV2GroupRef,
    ScimV2ListResponse, ScimV2Member, ScimV2Meta, ScimV2Name, ScimV2PhoneNumber, ScimV2Repository,
    ScimV2RepositoryError, ScimV2ResourceType, ScimV2Schema, ScimV2SchemaAttribute,
    ScimV2SchemaExtension, ScimV2Service, ScimV2ServiceProviderConfig, ScimV2SupportConfig,
    ScimV2User, ScimV2UserRecord,
};
pub use search_service::{SearchIndexRepository, SearchResult, SearchResultItem, SearchService};
pub use share_errors::ShareError;
pub use share_service::{
    EventStoreOps as ShareEventStoreOps, JwtOps, MetadataStoreOps as ShareMetadataStoreOps,
    ShareNotificationRepo, ShareService, SHARE_SESSION_TTL,
};
pub use thumbnail_service::{
    RenderedThumbnail, ThumbnailError, ThumbnailRenderer, ThumbnailRepository, ThumbnailService,
};
pub use upload_service::{
    UploadError, UploadMetadataStore, UploadObjectStore, UploadService, UploadSessionRepository,
};
pub use upload_session::{
    ChunkInfo, ChunkUploadResponse, CompleteUploadResponse, CreateSessionRequest,
    CreateSessionResponse, SessionStatusResponse, UploadSession, UploadSessionStatus,
};
#[allow(deprecated)]
pub use user_share_service::{
    FileOps, FolderOps, ShareOps, UserOps, UserShareService, UserShareServiceDeps,
};
pub use vault_service::VaultStore;
pub use vault_sync_service::VaultSyncService;
