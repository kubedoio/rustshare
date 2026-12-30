use axum::extract::FromRef;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{broadcast, Mutex};
use uuid::Uuid;

use crate::buzz_gateway::BuzzGatewayClient;
use crate::buzz_observation::BuzzObservationService;
use crate::handlers::collab::CollabRooms;
use crate::middleware;
use crate::oidc_runtime::OidcRuntimeCache;
use crate::services;

use rustshare_storage::{
    ChatIdentityStore, ChatObservationStore, EventStore, MemoryCatalogStore, MetadataStore,
    ObjectStore, OutboxStore,
};

#[allow(deprecated)]
pub type AppUserShareService = rustshare_core::services::UserShareService<
    rustshare_infrastructure::repositories::ShareRepository,
    rustshare_infrastructure::repositories::UserRepository,
    rustshare_infrastructure::repositories::FileRepository,
    rustshare_infrastructure::repositories::FolderRepository,
    rustshare_infrastructure::repositories::PermissionResolverRepository,
    rustshare_infrastructure::repositories::NotificationRepository,
    EventStore,
>;

/// Type alias for AI service
pub type AppAiService = rustshare_core::services::AiService<
    rustshare_core::services::SimpleEmbeddingGenerator,
    rustshare_infrastructure::repositories::PermissionResolverRepository,
>;

/// Type alias for chat integration service
pub type AppChatIntegrationService = rustshare_core::services::ChatIntegrationService<
    rustshare_storage::MetadataStore,
    rustshare_storage::EventStore,
    rustshare_infrastructure::HttpWebhookDispatcher,
>;

pub type AppUploadService = rustshare_core::services::UploadService<
    rustshare_storage::repos::RustFsUploadSessionRepository,
    rustshare_storage::ObjectStore,
    rustshare_storage::MetadataStore,
    EventStore,
>;

// ---------------------------------------------------------------------------
// Focused sub-states — handlers can extract these via `FromRef` instead of
// depending on the entire `AppState` god-object.
// ---------------------------------------------------------------------------

/// Database and storage infrastructure state.
#[derive(Clone)]
pub struct DatabaseState {
    pub db_pool: PgPool,
    pub user_repository: Arc<rustshare_infrastructure::repositories::UserRepository>,
    pub connector_service: Arc<services::connector_service::ConnectorService>,
    pub workflow_repository: rustshare_infrastructure::repositories::WorkflowRepository,
    pub device_repository: rustshare_infrastructure::repositories::DeviceRepository,
    pub metadata_store: Arc<MetadataStore>,
    pub event_store: Arc<EventStore>,
    pub object_store: Arc<ObjectStore>,
    pub chat_identity_store: Arc<ChatIdentityStore>,
}

/// Domain service layer state.
#[derive(Clone)]
pub struct ServiceState {
    pub file_service: Arc<
        rustshare_core::services::FileService<
            EventStore,
            MetadataStore,
            ObjectStore,
            rustshare_infrastructure::repositories::PermissionResolverRepository,
        >,
    >,
    pub folder_service: Arc<
        rustshare_core::services::FolderService<
            EventStore,
            MetadataStore,
            rustshare_infrastructure::repositories::PermissionResolverRepository,
        >,
    >,
    pub share_service: Arc<
        rustshare_core::services::ShareService<
            EventStore,
            MetadataStore,
            rustshare_auth::JwtManager,
            rustshare_storage::repos::ShareNotificationRepoImpl,
        >,
    >,
    pub thumbnail_service: Arc<rustshare_core::services::ThumbnailService<ObjectStore>>,
    pub permission_resolver: Arc<
        rustshare_core::services::PermissionResolver<
            rustshare_infrastructure::repositories::PermissionResolverRepository,
        >,
    >,
    pub notification_service: Arc<
        rustshare_core::services::NotificationService<
            rustshare_infrastructure::repositories::NotificationRepository,
        >,
    >,
    pub user_share_service: Arc<AppUserShareService>,
    pub ai_service: Option<Arc<AppAiService>>,
    pub upload_service: Option<Arc<AppUploadService>>,
    pub note_service: Arc<services::note_service::NoteService>,
    pub decision_service: Arc<services::decision_service::DecisionService>,
    pub meeting_service: Arc<services::meeting_service::MeetingService>,
    pub standup_service: Arc<services::standup_service::StandupService>,
    pub application_service: Arc<services::application_service::ApplicationService>,
    pub template_service: Arc<services::template_service::TemplateService>,
    pub kanban_service: Arc<services::kanban_service::KanbanService>,
    pub brainstorming_service: Arc<services::brainstorming_service::BrainstormingService>,
    pub user_repository: Arc<rustshare_infrastructure::repositories::UserRepository>,
    pub vault_sync_service:
        Arc<rustshare_core::services::VaultSyncService<MetadataStore, ObjectStore>>,
    pub mail_service: Arc<services::mail_service::MailService>,
    pub calendar_service: Arc<services::calendar_service::CalendarService>,
}

/// Typed dependencies for the Application boundary. New Application handlers
/// should depend on this state instead of the complete service graph.
#[derive(Clone)]
pub struct ApplicationState {
    pub db_pool: PgPool,
    pub default_tenant_id: Uuid,
    pub application_service: Arc<services::application_service::ApplicationService>,
    pub template_service: Arc<services::template_service::TemplateService>,
    pub kanban_service: Arc<services::kanban_service::KanbanService>,
}

/// Application configuration and runtime state.
#[derive(Clone)]
pub struct AppConfigState {
    pub jwt_manager: Arc<rustshare_auth::JwtManager>,
    pub broadcaster: Arc<rustshare_core::events::EventBroadcaster>,
    pub rate_limit_config: Arc<middleware::RateLimitConfig>,
    pub secret_key: rustshare_crypto::SecretEncryptionKey,
    pub oidc_runtime_cache: OidcRuntimeCache,
    pub poll_rate_limiter: Arc<Mutex<HashMap<String, Instant>>>,
    pub default_tenant_id: Uuid,
    pub public_base_url: String,
    pub metrics_api_token: Option<String>,
    pub scim_bearer_token: Option<String>,
    pub chat_bridge_secret_key: Option<String>,
    pub oidc_mobile_client_secret: Option<String>,
    pub memory_worker_auth: Option<crate::memory_worker_auth::MemoryWorkerRequestAuth>,
}

/// Application state shared across handlers.
///
/// Handlers that only need a subset of state should extract `DatabaseState`,
/// `ServiceState`, or `AppConfigState` via `State<T>` + `FromRef` instead of
/// taking the entire `AppState`.
#[derive(Clone)]
pub struct AppState {
    pub db_pool: PgPool,
    pub metadata_store: Arc<MetadataStore>,
    pub event_store: Arc<EventStore>,
    pub object_store: Arc<ObjectStore>,
    pub jwt_manager: Arc<rustshare_auth::JwtManager>,
    pub broadcaster: Arc<rustshare_core::events::EventBroadcaster>,
    pub file_service: Arc<
        rustshare_core::services::FileService<
            EventStore,
            MetadataStore,
            ObjectStore,
            rustshare_infrastructure::repositories::PermissionResolverRepository,
        >,
    >,
    pub folder_service: Arc<
        rustshare_core::services::FolderService<
            EventStore,
            MetadataStore,
            rustshare_infrastructure::repositories::PermissionResolverRepository,
        >,
    >,
    pub share_service: Arc<
        rustshare_core::services::ShareService<
            EventStore,
            MetadataStore,
            rustshare_auth::JwtManager,
            rustshare_storage::repos::ShareNotificationRepoImpl,
        >,
    >,
    pub thumbnail_service: Arc<rustshare_core::services::ThumbnailService<ObjectStore>>,
    pub permission_resolver: Arc<
        rustshare_core::services::PermissionResolver<
            rustshare_infrastructure::repositories::PermissionResolverRepository,
        >,
    >,
    /// Platform-Core source authorizer (PrincipalContext/ResourceRef contract)
    /// seeded with the Elembra Files owner adapter. See `authz` module.
    pub source_authorizer: Arc<rustshare_resource_auth::SourceAuthorizer>,

    pub notification_service: Arc<
        rustshare_core::services::NotificationService<
            rustshare_infrastructure::repositories::NotificationRepository,
        >,
    >,
    pub user_share_service: Arc<AppUserShareService>,
    pub ai_service: Option<Arc<AppAiService>>,
    pub upload_service: Option<Arc<AppUploadService>>,
    pub rate_limit_config: Arc<middleware::RateLimitConfig>,
    /// Immediate proxy peers whose forwarded headers are trusted. Parsed once
    /// at startup from `RUSTSHARE_TRUSTED_PROXY_CIDRS`.
    pub trusted_proxies: Arc<middleware::TrustedProxies>,
    pub secret_key: rustshare_crypto::SecretEncryptionKey,
    pub oidc_runtime_cache: OidcRuntimeCache,
    pub poll_rate_limiter: Arc<Mutex<HashMap<String, Instant>>>,
    pub default_tenant_id: Uuid,
    /// Startup-resolved state of `RUSTSHARE_DEFAULT_TENANT_ID` (AR-01;
    /// ADR-0040 D4). Principal-creating handlers resolve the organization of
    /// a new row from this value — never from the request — and fail closed
    /// when it cannot produce an organization.
    pub default_tenant_config: crate::config::DefaultTenantConfig,
    pub note_service: Arc<services::note_service::NoteService>,
    pub decision_service: Arc<services::decision_service::DecisionService>,
    pub meeting_service: Arc<services::meeting_service::MeetingService>,
    pub standup_service: Arc<services::standup_service::StandupService>,
    pub application_service: Arc<services::application_service::ApplicationService>,
    pub template_service: Arc<services::template_service::TemplateService>,
    pub kanban_service: Arc<services::kanban_service::KanbanService>,
    pub brainstorming_service: Arc<services::brainstorming_service::BrainstormingService>,
    pub user_repository: Arc<rustshare_infrastructure::repositories::UserRepository>,
    pub public_base_url: String,
    pub metrics_api_token: Option<String>,
    pub scim_bearer_token: Option<String>,
    pub chat_bridge_secret_key: Option<String>,
    pub oidc_mobile_client_secret: Option<String>,
    pub memory_worker_auth: Option<crate::memory_worker_auth::MemoryWorkerRequestAuth>,
    pub collab_rooms: Arc<CollabRooms>,
    pub vault_sync_service:
        Arc<rustshare_core::services::VaultSyncService<MetadataStore, ObjectStore>>,
    pub chat_integration_service: Arc<AppChatIntegrationService>,
    pub mail_service: Arc<services::mail_service::MailService>,
    pub calendar_service: Arc<services::calendar_service::CalendarService>,
    /// Durable integration-event outbox (ADR-0031): publishing is always
    /// active; the dispatcher loop is gated by `outbox_worker_enabled`.
    pub outbox_store: Arc<OutboxStore>,
    /// Bridge-owned observation index of signed Buzz chat events.
    pub chat_observation_store: Arc<ChatObservationStore>,
    /// Memory-owned catalog of projected Buzz messages.
    pub memory_catalog_store: Arc<MemoryCatalogStore>,
    /// Permission-aware unified search across Files/Notes and Buzz Chat.
    pub unified_search_service: Arc<crate::services::unified_search::UnifiedSearchService>,
    pub ask_workspace_service: Arc<crate::services::ask_workspace::AskWorkspaceService>,
    /// Authenticated ingestion of signed Buzz events (observation half of the
    /// Buzz → Elembra Memory projection).
    pub buzz_observation_service: Arc<BuzzObservationService>,
    /// Final Chat authorization owner (binding/admission/mapping pre-filters
    /// + Buzz authority), also used by the Chat app read surface.
    pub chat_owner: Arc<crate::authz::chat_owner::ChatResourceOwner>,
    /// NIP-98-authenticated client for the authoritative Buzz relay,
    /// configured only in `buzz` chat-authority mode. `None` in local mode.
    pub buzz_gateway: Option<Arc<BuzzGatewayClient>>,
    /// Zero-config Chat bootstrap service (ADR-0036): present only in `buzz`
    /// chat-authority mode, where provisioning can discover the deployment
    /// community over the bootstrap relay. `None` in local mode.
    pub chat_bootstrap: Option<Arc<crate::services::chat_bootstrap::ChatBootstrapService>>,
    /// Chat community provisioning mode (see `config.rs`); the enable-Chat
    /// hook and the admin provision endpoint gate on this.
    pub chat_provisioning: crate::config::ChatProvisioningMode,
    /// Liveness of the durable integration-event outbox dispatcher, shared
    /// with the readiness probe.
    pub outbox_status: Arc<crate::outbox_dispatcher::OutboxStatus>,
    /// Whether the outbox dispatcher loop was spawned (readiness reports the
    /// `outbox` component as `disabled` when false; publishing stays active
    /// regardless).
    pub outbox_worker_enabled: bool,
    /// Staleness window (seconds) for the `outbox` readiness component.
    pub outbox_readiness_staleness_secs: u64,
    pub shutdown_tx: broadcast::Sender<()>,
    pub memory_files_reconcile_worker: Option<Arc<Mutex<tokio::task::JoinHandle<()>>>>,
    pub memory_orphan_cleanup_worker: Option<Arc<Mutex<tokio::task::JoinHandle<()>>>>,
    pub memory_orphan_cleanup_dry_run: bool,
    pub prometheus_handle: metrics_exporter_prometheus::PrometheusHandle,
}

impl AsRef<PgPool> for AppState {
    fn as_ref(&self) -> &PgPool {
        &self.db_pool
    }
}

impl FromRef<AppState> for DatabaseState {
    fn from_ref(state: &AppState) -> DatabaseState {
        DatabaseState {
            db_pool: state.db_pool.clone(),
            user_repository: state.user_repository.clone(),
            connector_service: Arc::new(services::connector_service::ConnectorService::new(
                Arc::new(rustshare_storage::ConnectorStore::new(
                    state.db_pool.clone(),
                )),
            )),
            workflow_repository: rustshare_infrastructure::repositories::WorkflowRepository::new(
                state.db_pool.clone(),
            ),
            device_repository: rustshare_infrastructure::repositories::DeviceRepository::new(
                state.db_pool.clone(),
            ),
            metadata_store: state.metadata_store.clone(),
            event_store: state.event_store.clone(),
            object_store: state.object_store.clone(),
            chat_identity_store: Arc::new(ChatIdentityStore::new(state.db_pool.clone())),
        }
    }
}

impl FromRef<AppState> for ServiceState {
    fn from_ref(state: &AppState) -> ServiceState {
        ServiceState {
            file_service: state.file_service.clone(),
            folder_service: state.folder_service.clone(),
            share_service: state.share_service.clone(),
            thumbnail_service: state.thumbnail_service.clone(),
            permission_resolver: state.permission_resolver.clone(),
            notification_service: state.notification_service.clone(),
            user_share_service: state.user_share_service.clone(),
            ai_service: state.ai_service.clone(),
            upload_service: state.upload_service.clone(),
            note_service: state.note_service.clone(),
            decision_service: state.decision_service.clone(),
            meeting_service: state.meeting_service.clone(),
            standup_service: state.standup_service.clone(),
            application_service: state.application_service.clone(),
            template_service: state.template_service.clone(),
            kanban_service: state.kanban_service.clone(),
            brainstorming_service: state.brainstorming_service.clone(),
            user_repository: state.user_repository.clone(),
            vault_sync_service: state.vault_sync_service.clone(),
            mail_service: state.mail_service.clone(),
            calendar_service: state.calendar_service.clone(),
        }
    }
}

impl FromRef<AppState> for ApplicationState {
    fn from_ref(state: &AppState) -> ApplicationState {
        ApplicationState {
            db_pool: state.db_pool.clone(),
            default_tenant_id: state.default_tenant_id,
            application_service: state.application_service.clone(),
            template_service: state.template_service.clone(),
            kanban_service: state.kanban_service.clone(),
        }
    }
}

impl FromRef<AppState> for AppConfigState {
    fn from_ref(state: &AppState) -> AppConfigState {
        AppConfigState {
            jwt_manager: state.jwt_manager.clone(),
            broadcaster: state.broadcaster.clone(),
            rate_limit_config: state.rate_limit_config.clone(),
            secret_key: state.secret_key.clone(),
            oidc_runtime_cache: state.oidc_runtime_cache.clone(),
            poll_rate_limiter: state.poll_rate_limiter.clone(),
            default_tenant_id: state.default_tenant_id,
            public_base_url: state.public_base_url.clone(),
            metrics_api_token: state.metrics_api_token.clone(),
            scim_bearer_token: state.scim_bearer_token.clone(),
            chat_bridge_secret_key: state.chat_bridge_secret_key.clone(),
            oidc_mobile_client_secret: state.oidc_mobile_client_secret.clone(),
            memory_worker_auth: state.memory_worker_auth.clone(),
        }
    }
}
