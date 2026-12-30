//! RustShare Server
//!
//! # Reverse Proxy Support
//!
//! The server supports deployment behind reverse proxies (nginx, Cloudflare, AWS ALB, etc.).
//! Rate limiting and login security events extract the real client IP from standard proxy
//! headers, but **only when the immediate peer is a configured trusted proxy**:
//!
//! - `RUSTSHARE_TRUSTED_PROXY_CIDRS` — comma-separated CIDRs of trusted proxies
//!   (empty by default, which trusts no proxy).
//! - **X-Forwarded-For**: walked right-to-left, skipping trusted proxy hops. The
//!   first non-trusted hop is the client; it may be a private/loopback LAN address.
//! - **X-Real-IP**: fallback only when `X-Forwarded-For` is absent.
//! - **Forwarded**: RFC 7239 fallback when the headers above are absent.
//! - **Direct connection**: used when the peer is untrusted or no forwarded hop is usable.
//!
//! ## Security
//!
//! - Forwarded headers are never trusted without a known, trusted peer, so a
//!   client cannot spoof its address by sending them directly.
//! - Malformed header values terminate the walk and fall back to the immediate
//!   peer instead of trusting entries further left.
//! - IP extraction source is logged for debugging.
//!
//! ## Proxy Configuration Examples
//!
//! ### nginx
//! ```nginx
//! location / {
//!     proxy_pass http://localhost:8080;
//!     proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
//!     proxy_set_header X-Real-IP $remote_addr;
//!     proxy_set_header Host $host;
//! }
//! ```
//! Set `RUSTSHARE_TRUSTED_PROXY_CIDRS` to the network nginx connects from
//! (for the bundled Compose stack, the proxy network CIDR). The immediate peer
//! must be in that set before any forwarded header is honored.
//!
//! ### Cloudflare
//! - X-Forwarded-For is automatically set by Cloudflare
//! - Add Cloudflare's egress ranges to `RUSTSHARE_TRUSTED_PROXY_CIDRS`
//!
//! ### AWS Application Load Balancer
//! - X-Forwarded-For is automatically set
//! - Add the load balancer subnet CIDRs to `RUSTSHARE_TRUSTED_PROXY_CIDRS`
//! - Ensure target group health checks are configured
//!

use rustshare_server::{bootstrap, metrics, middleware, openapi, routes};

pub use rustshare_server::{
    default_storage_quota_bytes, AppAiService, AppState, AppUploadService, AppUserShareService,
};

use anyhow::{Context, Result};
use axum::{
    extract::DefaultBodyLimit,
    http::StatusCode,
    response::IntoResponse,
    routing::{any, get},
    Json, Router,
};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceBuilder;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing::info;
use utoipa::OpenApi;

mod admin_recovery;

#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--healthcheck") {
        return healthcheck().await;
    }
    let command = std::env::args().nth(1);
    if matches!(
        command.as_deref(),
        Some("--migrate" | "admin-recover-sole-enabled")
    ) {
        bootstrap::init_tracing(&std::env::var("RUSTSHARE_LOG_FORMAT").unwrap_or_default());
    }
    if command.as_deref() == Some("admin-recover-sole-enabled") {
        return admin_recovery::run().await;
    }

    // rustls 0.23 requires an explicit CryptoProvider when more than one
    // provider feature is present in the dependency graph. Mail (IMAP/SMTP)
    // and OIDC both use rustls for TLS; selecting aws-lc-rs at startup
    // prevents a panic on the first remote TLS handshake.
    tokio_rustls::rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .ok();

    if command.as_deref() == Some("--migrate") {
        let database_url = std::env::var("DATABASE_URL").context("DATABASE_URL is required")?;
        bootstrap::run_database_migrations(&database_url).await?;
        return Ok(());
    }

    // Load the same deployment settings before selecting the shell and its policy.
    dotenvy::dotenv().ok();
    let shell = match std::fs::read_to_string(frontend_dist_dir().join("200.html")) {
        Ok(html) => {
            anyhow::ensure!(!html.trim().is_empty(), "empty frontend 200.html");
            html
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::env::var_os("FRONTEND_DIST_DIR").is_none()
                && !frontend_dist_dir().exists() =>
        {
            String::new()
        }
        Err(e) => return Err(e.into()),
    };
    let optional_setting = |name: &str| match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => anyhow::bail!("{name} must be UTF-8"),
    };
    let policy = middleware::BrowserPolicy::new(
        optional_setting("RUSTSHARE_CSP_REPORT_ONLY")?
            .as_deref()
            .unwrap_or("false"),
        optional_setting("RUSTSHARE_CSP_REPORT_URI")?.as_deref(),
        optional_setting("RUSTSHARE_PUBLIC_URL")?
            .as_deref()
            .unwrap_or_default(),
        &shell,
    )?;
    let staged = policy.staged_shell.clone();
    let state = bootstrap::init_app().await?;
    let frontend = ServiceBuilder::new()
        .layer(axum::middleware::from_fn(middleware::metrics_middleware))
        .layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let staged = staged.clone();
                async move {
                    let head = request.method() == axum::http::Method::HEAD;
                    let response = next.run(request).await;
                    // A meta CSP always enforces, even when the response header only reports.
                    if let Some(html) = staged {
                        if response.status().is_success()
                            && response
                                .headers()
                                .get("content-type")
                                .is_some_and(|v| v.as_bytes().starts_with(b"text/html"))
                        {
                            return axum::response::Html(if head {
                                String::new()
                            } else {
                                html.to_string()
                            })
                            .into_response();
                        }
                    }
                    response
                }
            },
        ))
        .service(frontend_service());

    // Build router.
    //
    // Contract freeze note:
    // - `/api/v1/...` is the stable client surface
    // - `/api/ws` is the stable realtime endpoint
    // - realtime compatibility aliases were removed in Phase 7 wave 1
    // - legacy `/api/auth/...` aliases were removed in Phase 7 wave 2
    // - unversioned resource aliases were removed in Phase 7 wave 3
    // - remaining unversioned `/api/...` routes are limited to narrower compatibility or internal/operator surfaces
    let app = Router::new()
        // Prometheus metrics endpoint. If METRICS_API_TOKEN is set, the scraper
        // must provide it as an Authorization header; otherwise it remains open.
        .route("/metrics", get(metrics::metrics_handler))
        // OpenAPI docs (no auth required for discovery)
        .merge(
            utoipa_swagger_ui::SwaggerUi::new("/api/docs")
                .url("/api/docs/openapi.json", openapi::ApiDoc::openapi()),
        )
        .merge(routes::health_routes())
        .merge(routes::auth_routes())
        .merge(routes::device_auth_routes())
        .merge(routes::device_management_routes())
        .merge(routes::connector_routes())
        .merge(routes::feature_routes())
        .merge(routes::file_routes())
        .merge(routes::upload_routes())
        .merge(routes::note_routes())
        .merge(routes::note_public_routes())
        .merge(routes::replication_routes())
        .merge(routes::object_gc_routes())
        .merge(routes::chat_integration_routes())
        .merge(routes::buzz_observation_routes())
        .merge(routes::memory_worker_routes())
        .merge(routes::admin_routes())
        .merge(routes::scim_routes())
        .merge(routes::folder_routes())
        .merge(routes::share_routes())
        .merge(routes::user_routes())
        .merge(routes::group_routes())
        .merge(routes::notification_routes())
        .merge(routes::public_share_routes())
        .merge(routes::invite_routes())
        .merge(routes::ai_routes())
        .merge(routes::search_routes())
        .merge(routes::sync_routes())
        .merge(routes::trash_routes())
        .merge(routes::application_routes())
        .merge(routes::mail_routes())
        .merge(routes::calendar_routes())
        .merge(routes::kanban_routes())
        .merge(routes::brainstorming_routes())
        .merge(routes::decision_routes())
        .merge(routes::meeting_routes())
        .merge(routes::standup_routes())
        .merge(routes::vault_sync_routes())
        .route("/api", any(api_not_found))
        .route("/api/{*path}", any(api_not_found))
        .with_state(state.clone())
        // Increase body size limit for file uploads (2GB)
        // This must be applied BEFORE other middleware layers
        .layer(DefaultBodyLimit::max(2048 * 1024 * 1024))
        .layer(axum::middleware::from_fn(middleware::csrf_middleware))
        // Refresh the CSRF cookie for sessions that pre-date the double-submit cookie.
        // This layer sits outside csrf_middleware so it can attach Set-Cookie to the
        // response (e.g., the bootstrap GET /me) even when the inner middleware would
        // otherwise reject a mutating request for missing the CSRF header.
        .layer(axum::middleware::from_fn(
            middleware::csrf_cookie_refresh_middleware,
        ))
        // Apply rate limiting middleware after state is set
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::rate_limit_middleware,
        ))
        // Tracing
        .layer(TraceLayer::new_for_http().make_span_with(middleware::http_trace_span))
        .layer(axum::middleware::from_fn(middleware::metrics_middleware))
        // Request-scoped tracing with correlation IDs (outermost layer)
        .layer(axum::middleware::from_fn(middleware::trace_middleware))
        // All non-API requests are served by the compiled SPA bundle.
        .fallback_service(frontend)
        .layer(axum::middleware::from_fn_with_state(
            policy,
            middleware::security_headers_middleware,
        ));

    // Start server
    let host = std::env::var("SERVER_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("SERVER_PORT").unwrap_or_else(|_| "8080".to_string());
    let addr = format!("{}:{}", host, port);

    info!("Server listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal(state.shutdown_tx.clone()))
    .await?;

    if let Some(worker) = &state.memory_files_reconcile_worker {
        let _ = (&mut *worker.lock().await).await;
    }
    if let Some(worker) = &state.memory_orphan_cleanup_worker {
        let _ = (&mut *worker.lock().await).await;
    }

    Ok(())
}

/// Check the already-running server without initializing application state.
///
/// This is intentionally a tiny HTTP client instead of a shell utility so the
/// production image does not need a shell, wget, or curl solely for Docker's
/// liveness check.
async fn healthcheck() -> Result<()> {
    let port = std::env::var("SERVER_PORT").unwrap_or_else(|_| "8080".to_string());
    let path = match std::env::var("HEALTHCHECK_PATH").as_deref() {
        Ok("/health") | Err(std::env::VarError::NotPresent) => "/health",
        Ok("/health/ready") => "/health/ready",
        Ok(_) => anyhow::bail!("HEALTHCHECK_PATH must be /health or /health/ready"),
        Err(std::env::VarError::NotUnicode(_)) => {
            anyhow::bail!("HEALTHCHECK_PATH must be valid UTF-8")
        }
    };
    let address = format!("127.0.0.1:{port}");
    let timeout = Duration::from_secs(2);

    let mut stream = tokio::time::timeout(timeout, tokio::net::TcpStream::connect(&address))
        .await
        .map_err(|_| anyhow::anyhow!("healthcheck connection timed out"))??;

    tokio::time::timeout(
        timeout,
        stream.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        ),
    )
    .await
    .map_err(|_| anyhow::anyhow!("healthcheck request timed out"))??;

    let mut response = Vec::with_capacity(128);
    tokio::time::timeout(timeout, stream.read_to_end(&mut response))
        .await
        .map_err(|_| anyhow::anyhow!("healthcheck response timed out"))??;

    if response.starts_with(b"HTTP/1.1 200 ") || response.starts_with(b"HTTP/1.0 200 ") {
        Ok(())
    } else {
        anyhow::bail!("healthcheck returned an unexpected HTTP status")
    }
}

async fn shutdown_signal(shutdown_tx: tokio::sync::broadcast::Sender<()>) {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    info!("Shutdown signal received, starting graceful shutdown");
    let _ = shutdown_tx.send(());
}

fn frontend_service() -> ServeDir<ServeFile> {
    let dist_dir = frontend_dist_dir();
    let fallback_file = dist_dir.join("200.html");

    ServeDir::new(dist_dir).fallback(ServeFile::new(fallback_file))
}

fn frontend_dist_dir() -> PathBuf {
    std::env::var("FRONTEND_DIST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/app/frontend-build"))
}

async fn api_not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": "API route not found" })),
    )
}
