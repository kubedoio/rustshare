//! RustShare Server Library
//!
//! This crate provides both the server binary and reusable server components.

pub mod authz;
pub mod bootstrap;
pub mod buzz_bridge;
pub mod buzz_gateway;
pub mod buzz_observation;
pub mod calendar_import_worker;
pub mod calendar_sync_worker;
pub mod config;
pub mod secret_config;
#[cfg(test)]
mod device_auth_test_support;
#[cfg(test)]
mod dotenv_isolation;
pub mod handlers;
pub mod mail_import_worker;
pub mod memory_execution_lease;
pub mod memory_files_external_reconcile;
pub mod memory_files_projection;
pub mod memory_files_reconcile_worker;
pub mod memory_files_worker_consumer;
pub mod memory_orphan_cleanup_worker;
pub mod memory_projection;
pub mod memory_worker_auth;
pub mod memory_worker_files_api;
pub mod memory_worker_files_client;
pub mod memory_worker_reconcile_api;
pub mod metrics;
pub mod middleware;
pub mod object_gc;
pub mod object_gc_reconcile;
pub mod object_gc_scan;
pub mod oidc;
pub mod oidc_runtime;
pub mod openapi;
pub mod outbox_dispatcher;
pub mod replication;
pub mod replication_handlers;
pub mod retention;
pub mod routes;
pub mod services;
pub mod state;
#[doc(hidden)]
pub mod test_guard;
pub mod trash_cleanup;
#[cfg(feature = "upstream-buzz-runtime")]
#[expect(
    dead_code,
    reason = "transport is deliberately unwired until Gate I and independent review pass"
)]
pub(crate) mod upstream_buzz_transport;
#[cfg(feature = "upstream-buzz-runtime")]
#[expect(
    dead_code,
    reason = "provisioning is test-called only; no runtime caller until a separately authorized phase"
)]
pub(crate) mod upstream_identity_provisioning;
pub mod user_disable;
pub mod web_session;

pub use bootstrap::default_storage_quota_bytes;
pub use state::{
    AppAiService, AppChatIntegrationService, AppState, AppUploadService, AppUserShareService,
};

use axum::Json;
use serde::Serialize;

/// Health check endpoint
pub(crate) async fn health_check() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
    })
}

#[derive(Serialize)]
pub(crate) struct HealthResponse {
    status: String,
}
