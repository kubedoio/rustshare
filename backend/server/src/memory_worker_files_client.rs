//! Workload-authenticated client for the scoped Files snapshot contract.

use std::{ffi::OsStr, time::Duration};

use rustshare_memory::files_source::{
    FilesProjectionSnapshot, FilesReconcilePage, FilesReconcileTenantPage,
};
use serde::Serialize;
use uuid::Uuid;

use crate::config::transport::{certificate_path, read_pem, EndpointKind, TransportPolicy};
use crate::memory_worker_auth::MemoryWorkerRequestAuth;

const API_CA: &str = "RUSTSHARE_API_CA_BUNDLE";
const API_CERT: &str = "RUSTSHARE_API_CLIENT_CERT";
const API_KEY: &str = "RUSTSHARE_API_CLIENT_KEY";

const ROUTE_PATH: &str = "/internal/v1/memory/files/snapshot";
const TENANT_PAGE_PATH: &str = "/internal/v1/memory/files/reconcile/tenants";
const RECONCILE_PAGE_PATH: &str = "/internal/v1/memory/files/reconcile/page";
const SIGNATURE_HEADER: &str = "X-Elembra-Memory-Signature";
const MAX_RESPONSE_BYTES: usize = 1_000_000;

#[derive(Debug, thiserror::Error)]
#[error("Memory Files API returned HTTP {status}")]
pub struct MemoryFilesApiStatusError {
    pub status: u16,
}

#[derive(Serialize)]
struct SnapshotRequest<'a> {
    source: &'a str,
    event_id: Uuid,
}

#[derive(Serialize)]
struct TenantPageRequest {
    after: Option<Uuid>,
    limit: u32,
}

#[derive(Serialize)]
struct ReconcilePageRequest {
    tenant_id: Uuid,
    after_file_id: Option<Uuid>,
    limit: u32,
}

#[derive(Clone)]
pub struct MemoryWorkerFilesClient {
    client: reqwest::Client,
    base_url: String,
    auth: MemoryWorkerRequestAuth,
}

impl MemoryWorkerFilesClient {
    pub fn from_env(
        policy: &mut TransportPolicy,
        memory_worker_secret: &str,
    ) -> anyhow::Result<Self> {
        let base_url = std::env::var("RUSTSHARE_API_BASE_URL")
            .map_err(|_| anyhow::anyhow!("RUSTSHARE_API_BASE_URL is required"))?;
        let url = policy.http_endpoint(EndpointKind::WorkerApi, &base_url, false)?;
        anyhow::ensure!(
            url.path() == "/",
            "RUSTSHARE_API_BASE_URL must be an HTTP(S) origin without a path"
        );
        let client = files_http_client(
            url.scheme() == "https",
            certificate_path(API_CA).as_deref(),
            certificate_path(API_CERT).as_deref(),
            certificate_path(API_KEY).as_deref(),
        )?;
        Ok(Self {
            client,
            base_url: url.as_str().trim_end_matches('/').to_owned(),
            auth: MemoryWorkerRequestAuth::new(memory_worker_secret)?,
        })
    }

    pub async fn snapshot(
        &self,
        source: &str,
        event_id: Uuid,
    ) -> anyhow::Result<FilesProjectionSnapshot> {
        let body = serde_json::to_vec(&SnapshotRequest { source, event_id })?;
        let body = self.post(ROUTE_PATH, body).await?;
        Ok(serde_json::from_slice(&body)?)
    }

    pub async fn tenant_page(
        &self,
        after: Option<Uuid>,
        limit: u32,
    ) -> anyhow::Result<FilesReconcileTenantPage> {
        let body = serde_json::to_vec(&TenantPageRequest { after, limit })?;
        let body = self.post(TENANT_PAGE_PATH, body).await?;
        Ok(serde_json::from_slice(&body)?)
    }

    pub async fn reconcile_page(
        &self,
        tenant_id: Uuid,
        after_file_id: Option<Uuid>,
        limit: u32,
    ) -> anyhow::Result<FilesReconcilePage> {
        let body = serde_json::to_vec(&ReconcilePageRequest {
            tenant_id,
            after_file_id,
            limit,
        })?;
        let body = self.post(RECONCILE_PAGE_PATH, body).await?;
        Ok(serde_json::from_slice(&body)?)
    }

    async fn post(&self, path: &str, body: Vec<u8>) -> anyhow::Result<bytes::Bytes> {
        let signature = self.auth.sign_request("POST", path, &body)?;
        let response = self
            .client
            .post(format!("{}{path}", self.base_url))
            .header(SIGNATURE_HEADER, signature)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(MemoryFilesApiStatusError {
                status: status.as_u16(),
            }
            .into());
        }
        let body = response.bytes().await?;
        anyhow::ensure!(
            body.len() <= MAX_RESPONSE_BYTES,
            "Files snapshot exceeded response limit"
        );
        Ok(body)
    }
}

fn files_http_client(
    https: bool,
    ca: Option<&OsStr>,
    cert: Option<&OsStr>,
    key: Option<&OsStr>,
) -> anyhow::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .use_rustls_tls()
        .https_only(https)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60));

    if let Some(path) = ca {
        let pem = read_pem(API_CA, path)?;
        let roots = reqwest::Certificate::from_pem_bundle(&pem)
            .map_err(|_| anyhow::anyhow!("{API_CA} must contain a valid PEM CA bundle"))?;
        anyhow::ensure!(
            !roots.is_empty(),
            "{API_CA} must contain a valid PEM CA bundle"
        );
        for root in roots {
            builder = builder.add_root_certificate(root);
        }
    }

    match (cert, key) {
        (Some(cert), Some(key)) => {
            anyhow::ensure!(
                https,
                "{API_CERT} and {API_KEY} require an HTTPS RUSTSHARE_API_BASE_URL"
            );
            let mut identity = read_pem(API_CERT, cert)?;
            identity.push(b'\n');
            identity.extend(read_pem(API_KEY, key)?);
            builder = builder.identity(reqwest::Identity::from_pem(&identity).map_err(|_| {
                anyhow::anyhow!("{API_CERT} and {API_KEY} must contain a valid PEM client identity")
            })?);
        }
        (None, None) => {}
        _ => anyhow::bail!("{API_CERT} and {API_KEY} must be set together"),
    }

    builder.build().map_err(|_| {
        anyhow::anyhow!(
            "could not build the Files API TLS client; check {API_CA}, {API_CERT}, and {API_KEY}"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn files_api_rejects_invalid_tls_inputs_at_client_creation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("files-ca.pem");
        assert!(files_http_client(true, Some(path.as_os_str()), None, None).is_err());
        std::fs::write(&path, "").unwrap();
        assert!(files_http_client(true, Some(path.as_os_str()), None, None).is_err());
        assert!(files_http_client(true, None, Some(path.as_os_str()), None).is_err());
        assert!(files_http_client(true, None, None, Some(path.as_os_str())).is_err());
        assert!(
            files_http_client(true, None, Some(path.as_os_str()), Some(path.as_os_str())).is_err()
        );
        assert!(
            files_http_client(false, None, Some(path.as_os_str()), Some(path.as_os_str())).is_err()
        );
    }

    #[tokio::test]
    async fn files_api_client_does_not_follow_redirects() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            assert!(stream.read(&mut [0u8; 1024]).await.unwrap() > 0);
            stream.write_all(
                b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ).await.unwrap();
        });

        let response = files_http_client(false, None, None, None)
            .unwrap()
            .get(format!("http://{address}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::TEMPORARY_REDIRECT);
        server.await.unwrap();
    }
}
