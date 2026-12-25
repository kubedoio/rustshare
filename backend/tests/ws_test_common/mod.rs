#![allow(dead_code)]

use bytes::Bytes;
use futures_util::StreamExt;
use rustshare_core::domain::File;
use rustshare_server::state::AppState;
use serde_json::Value;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use uuid::Uuid;

pub type TestWebSocket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

pub struct TestServer {
    pub state: AppState,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub token: String,
    pub address: std::net::SocketAddr,
    server_handle: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.server_handle.abort();
    }
}

pub async fn setup_test_server() -> TestServer {
    rustshare_server::test_guard::disposable_database_url_from_env()
        .expect("disposable DATABASE_URL is required");
    assert_eq!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_DB")
            .ok()
            .as_deref(),
        Some("1")
    );
    assert_eq!(
        std::env::var("RUSTSHARE_TEST_DISPOSABLE_OBJECT_STORE")
            .ok()
            .as_deref(),
        Some("1")
    );

    let state = crate::support::calendar_harness::setup_test_env().await;
    let tenant_id = crate::support::calendar_harness::create_test_tenant(&state.db_pool).await;
    let user_id = crate::support::calendar_harness::create_test_user(&state, "ws", tenant_id)
        .await
        .id;
    let token = crate::support::calendar_harness::create_auth_token(&state, user_id, tenant_id);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind WebSocket test listener");
    let address = listener.local_addr().expect("WebSocket test address");
    let app = rustshare_server::routes::sync_routes().with_state(state.clone());
    let server_handle = tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("run WebSocket test server");
    });

    TestServer {
        state,
        tenant_id,
        user_id,
        token,
        address,
        server_handle,
    }
}

pub async fn connect_websocket(server: &TestServer) -> TestWebSocket {
    let mut request = format!("ws://{}/api/ws", server.address)
        .into_client_request()
        .expect("build WebSocket request");
    request.headers_mut().insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {}", server.token)
            .parse()
            .expect("WebSocket authorization header"),
    );
    let (socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("connect authenticated WebSocket");
    socket
}

pub async fn upload_test_file(server: &TestServer, name: &str) -> File {
    server
        .state
        .file_service
        .upload_file(
            server.user_id,
            name.to_string(),
            None,
            Bytes::from(format!("content for {name}")),
            "text/plain".to_string(),
            server.tenant_id,
        )
        .await
        .expect("upload WebSocket test file")
}

pub async fn receive_event(socket: &mut TestWebSocket) -> Value {
    let message = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
        .await
        .expect("timed out waiting for WebSocket event")
        .expect("WebSocket closed before event")
        .expect("WebSocket event error");
    let Message::Text(text) = message else {
        panic!("expected WebSocket text event, got {message:?}");
    };
    serde_json::from_str(&text).expect("parse WebSocket event JSON")
}
