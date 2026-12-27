use crate::server_url::validate_server_url;
use anyhow::{Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use sync_protocol::{
    CompleteUploadResponse, CreateFolderRequest, CreateUploadSessionRequest,
    CreateUploadSessionResponse, RemoteFile, RemoteFolder, RemoteFolderTree, UploadChunkResponse,
};
use url::Url;
use uuid::Uuid;

#[derive(Clone)]
pub struct ApiClient {
    base_url: Url,
    client: reqwest::Client,
    token: Option<String>,
}

impl ApiClient {
    /// Create a client after validating the server URL.
    ///
    /// When `allow_insecure_http` permits a non-loopback HTTP URL, callers are
    /// responsible for warning the user; this constructor does not emit one.
    pub fn new(base_url: &str, allow_insecure_http: bool) -> Result<Self> {
        let base_url = validate_server_url(base_url, allow_insecure_http)?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            base_url,
            client,
            token: None,
        })
    }

    pub fn set_token(&mut self, token: String) {
        self.token = Some(token);
    }

    fn headers(&self) -> Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        if let Some(token) = &self.token {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {}", token))
                    .context("Invalid token format")?,
            );
        }
        Ok(headers)
    }

    pub async fn download_file(&self, file_id: uuid::Uuid) -> Result<reqwest::Response> {
        let url = self
            .base_url
            .join(&format!("/api/v1/files/{}/content", file_id))?;
        let response = self
            .client
            .get(url)
            .headers(self.headers()?)
            .send()
            .await?
            .error_for_status()?;

        Ok(response)
    }

    pub async fn delete_file(&self, file_id: Uuid) -> Result<()> {
        let url = self.base_url.join(&format!("/api/v1/files/{}", file_id))?;
        self.client
            .delete(url)
            .headers(self.headers()?)
            .send()
            .await
            .context("Failed to delete file")?
            .error_for_status()
            .context("Server returned error when deleting file")?;

        Ok(())
    }

    // ============================================================================
    // Upload Session APIs
    // ============================================================================

    pub async fn create_upload_session(
        &self,
        request: CreateUploadSessionRequest,
    ) -> Result<CreateUploadSessionResponse> {
        let url = self.base_url.join("/api/v1/uploads/sessions")?;
        let response = self
            .client
            .post(url)
            .headers(self.headers()?)
            .json(&request)
            .send()
            .await
            .context("Failed to create upload session")?
            .error_for_status()
            .context("Server returned error when creating upload session")?;

        response
            .json()
            .await
            .context("Failed to parse create session response")
    }

    pub async fn upload_chunk(
        &self,
        session_id: Uuid,
        chunk_index: u32,
        chunk_data: Vec<u8>,
    ) -> Result<UploadChunkResponse> {
        let url = self.base_url.join(&format!(
            "/api/v1/uploads/sessions/{}/chunks/{}",
            session_id, chunk_index
        ))?;

        let request = self
            .client
            .put(url)
            .headers(self.headers()?)
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(chunk_data);

        let response = request
            .send()
            .await
            .with_context(|| format!("Failed to upload chunk {}", chunk_index))?
            .error_for_status()
            .with_context(|| format!("Server returned error for chunk {}", chunk_index))?;

        response
            .json()
            .await
            .with_context(|| format!("Failed to parse chunk {} response", chunk_index))
    }

    pub async fn complete_upload_session(
        &self,
        session_id: Uuid,
    ) -> Result<CompleteUploadResponse> {
        let url = self
            .base_url
            .join(&format!("/api/v1/uploads/sessions/{}/complete", session_id))?;

        let response = self
            .client
            .post(url)
            .headers(self.headers()?)
            .send()
            .await
            .context("Failed to complete upload session")?
            .error_for_status()
            .context("Server returned error when completing upload")?;

        response
            .json()
            .await
            .context("Failed to parse complete upload response")
    }

    /// List files from the server
    ///
    /// Uses /api/v1/files endpoint to get all files (works around broken delta endpoint)
    pub async fn list_files(&self) -> Result<Vec<RemoteFile>> {
        let url = self.base_url.join("/api/v1/files")?;
        let response = self
            .client
            .get(url)
            .headers(self.headers()?)
            .send()
            .await
            .context("Failed to list files")?
            .error_for_status()
            .context("Server returned error when listing files")?;

        let text = response
            .text()
            .await
            .context("Failed to read files list response")?;

        let files: Vec<RemoteFile> = serde_json::from_str(&text).with_context(|| {
            format!(
                "Failed to parse files list response: {}",
                &text[..text.len().min(500)]
            )
        })?;

        Ok(files)
    }

    pub async fn get_folder_tree(&self) -> Result<RemoteFolderTree> {
        let url = self.base_url.join("/api/v1/folders/tree")?;
        let response = self
            .client
            .get(url)
            .headers(self.headers()?)
            .send()
            .await
            .context("Failed to fetch folder tree")?
            .error_for_status()
            .context("Server returned error when fetching folder tree")?;

        response
            .json()
            .await
            .context("Failed to parse folder tree response")
    }

    pub async fn create_folder(
        &self,
        name: &str,
        parent_folder_id: Option<Uuid>,
    ) -> Result<RemoteFolder> {
        let url = self.base_url.join("/api/v1/folders")?;
        let response = self
            .client
            .post(url)
            .headers(self.headers()?)
            .json(&CreateFolderRequest {
                name: name.to_string(),
                parent_folder_id,
            })
            .send()
            .await
            .context("Failed to create folder")?
            .error_for_status()
            .context("Server returned error when creating folder")?;

        response
            .json()
            .await
            .context("Failed to parse create folder response")
    }

    pub async fn delete_folder(&self, folder_id: Uuid) -> Result<()> {
        let url = self
            .base_url
            .join(&format!("/api/v1/folders/{}", folder_id))?;
        self.client
            .delete(url)
            .headers(self.headers()?)
            .send()
            .await
            .context("Failed to delete folder")?
            .error_for_status()
            .context("Server returned error when deleting folder")?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        extract::{Path, State},
        http::{header::AUTHORIZATION, HeaderMap, StatusCode},
        routing::get,
        Router,
    };
    use std::{net::SocketAddr, sync::Arc};
    use tokio::net::TcpListener;

    #[derive(Clone, Default)]
    struct DownloadRouteState {
        hits: Arc<tokio::sync::Mutex<Vec<Uuid>>>,
    }

    async fn start_download_test_server(state: DownloadRouteState) -> SocketAddr {
        async fn download_file_content(
            State(state): State<DownloadRouteState>,
            Path(file_id): Path<Uuid>,
            headers: HeaderMap,
        ) -> (StatusCode, Body) {
            assert_eq!(
                headers
                    .get(AUTHORIZATION)
                    .and_then(|value| value.to_str().ok()),
                Some("Bearer test-token")
            );
            state.hits.lock().await.push(file_id);
            (StatusCode::OK, Body::from("note body"))
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new()
            .route("/api/v1/files/{id}/content", get(download_file_content))
            .with_state(state);

        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        addr
    }

    #[tokio::test]
    async fn download_file_uses_file_content_endpoint() {
        let state = DownloadRouteState::default();
        let addr = start_download_test_server(state.clone()).await;
        let mut client = ApiClient::new(&format!("http://{}", addr), false).unwrap();
        client.set_token("test-token".to_string());

        let file_id = Uuid::new_v4();
        let response = client.download_file(file_id).await.unwrap();
        let body = response.bytes().await.unwrap();

        assert_eq!(body.as_ref(), b"note body");
        assert_eq!(state.hits.lock().await.as_slice(), &[file_id]);
    }

    #[test]
    fn api_client_rejects_non_loopback_http_without_opt_in() {
        assert!(ApiClient::new("http://example.com", false).is_err());
        assert!(ApiClient::new("http://example.com", true).is_ok());
    }

    // Policy::none blocks every redirect, including HTTPS-to-remote-HTTP downgrades.
    #[tokio::test]
    async fn api_client_does_not_follow_any_redirect() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_addr = target.local_addr().unwrap();
        let source = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let source_addr = source.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = source.accept().await.unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).await;
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{target_addr}/downgrade\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        });

        let client = ApiClient::new(&format!("http://{source_addr}"), true).unwrap();
        let response = client.download_file(Uuid::new_v4()).await.unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::FOUND);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), target.accept())
                .await
                .is_err()
        );
    }
}
