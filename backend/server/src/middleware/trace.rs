use axum::{extract::Request, http::HeaderValue, middleware::Next, response::Response};
use tracing::Instrument;
use uuid::Uuid;

/// Header used to correlate requests and responses across services.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Maximum length allowed for a client-provided request ID.
const MAX_REQUEST_ID_LEN: usize = 64;

pub fn http_trace_span(request: &Request) -> tracing::Span {
    tracing::debug_span!(
        "tower_http_request",
        method = %request.method(),
        path = %super::log_redaction::sanitize_log_path(request.uri().path()),
    )
}

/// Request-scoped tracing middleware that assigns a correlation ID to every request.
///
/// Behavior:
/// * If the client provides a valid `X-Request-ID` header, it is preserved.
/// * Otherwise a new UUIDv4 is generated.
/// * The request ID is added to the current tracing span as `request_id`.
/// * The request ID is echoed back to the client in the response headers.
pub async fn trace_middleware(mut request: Request, next: Next) -> Response {
    let request_id = extract_or_generate_request_id(&request);
    // Make the canonical ID available to handlers as well as the tracing span
    // and response. Audit mutations can then persist the same correlation ID
    // even when the client omitted or supplied an invalid value.
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        request.headers_mut().insert(REQUEST_ID_HEADER, value);
    }

    let safe_path = super::log_redaction::sanitize_log_path(request.uri().path());
    let span = tracing::info_span!(
        "http_request",
        method = %request.method(),
        path = %safe_path,
        request_id = %request_id,
    );

    let mut response = next.run(request).instrument(span).await;

    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }

    response
}

fn extract_or_generate_request_id(request: &Request) -> String {
    request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_request_id(value))
        .map(|value| value.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string())
}

fn is_valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REQUEST_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::StatusCode, routing::get, Router};
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    #[derive(Clone, Default)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for SharedBuf {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn http_trace_span_omits_sensitive_uri_components() {
        let output = SharedBuf::default();
        let writer = output.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_span_events(tracing_subscriber::fmt::format::FmtSpan::ENTER)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            for uri in [
                "/api/v1/public/share/super-secret-share-token/info?token=jwt-in-query-secret",
                "/api/ws?token=ws-jwt-secret",
                "/api/v1/auth/oidc/callback?code=oidc-code-secret&state=oidc-state-secret",
            ] {
                let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
                let span = http_trace_span(&request);
                let _guard = span.enter();
                tracing::debug!("request span entered");
            }
        });

        let captured = String::from_utf8(output.0.lock().unwrap().to_vec()).unwrap();
        for secret in [
            "super-secret-share-token",
            "jwt-in-query-secret",
            "ws-jwt-secret",
            "oidc-code-secret",
            "oidc-state-secret",
        ] {
            assert!(
                !captured.contains(secret),
                "span capture contained a sensitive test credential"
            );
        }
        assert!(
            captured.contains("tower_http_request"),
            "expected tower_http_request span in capture"
        );
        for expected in [
            "path=/api/v1/public/share/REDACTED/info",
            "path=/api/ws",
            "method=GET",
        ] {
            assert!(
                captured.contains(expected),
                "expected sanitized span field missing from capture"
            );
        }
    }

    fn test_app() -> Router {
        Router::new()
            .route("/", get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(trace_middleware))
    }

    #[tokio::test]
    async fn test_correlation_id_is_returned_in_response_header() {
        let app = test_app();
        let request = Request::builder().uri("/").body(Body::empty()).unwrap();
        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let request_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .expect("response should contain a correlation/request ID")
            .to_str()
            .unwrap();
        assert!(!request_id.is_empty());
        assert!(is_valid_request_id(request_id));
    }

    #[tokio::test]
    async fn test_generates_request_id_when_header_missing() {
        let app = Router::new()
            .route(
                "/",
                get(|request: Request| async move {
                    request
                        .headers()
                        .get(REQUEST_ID_HEADER)
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or_default()
                        .to_string()
                }),
            )
            .layer(axum::middleware::from_fn(trace_middleware));
        let request = Request::builder().uri("/").body(Body::empty()).unwrap();
        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let response_request_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .expect("response should contain a request ID")
            .to_str()
            .unwrap()
            .to_string();
        let handler_request_id = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let handler_request_id = std::str::from_utf8(&handler_request_id).unwrap();
        assert!(!response_request_id.is_empty());
        assert!(is_valid_request_id(&response_request_id));
        assert_eq!(handler_request_id, response_request_id);
    }

    #[tokio::test]
    async fn test_preserves_valid_client_request_id() {
        let app = test_app();
        let client_id = "abc-123_DEF";
        let request = Request::builder()
            .uri("/")
            .header(REQUEST_ID_HEADER, client_id)
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let returned_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(returned_id, client_id);
    }

    #[tokio::test]
    async fn test_replaces_request_id_with_invalid_characters() {
        let app = test_app();
        let request = Request::builder()
            .uri("/")
            .header(REQUEST_ID_HEADER, "foo/bar")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let returned_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap();
        assert_ne!(returned_id, "foo/bar");
        assert!(is_valid_request_id(returned_id));
    }

    #[tokio::test]
    async fn test_replaces_too_long_request_id() {
        let app = test_app();
        let long_id = "a".repeat(MAX_REQUEST_ID_LEN + 1);
        let request = Request::builder()
            .uri("/")
            .header(REQUEST_ID_HEADER, long_id.as_str())
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let returned_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap();
        assert_ne!(returned_id, long_id);
        assert!(is_valid_request_id(returned_id));
    }

    #[tokio::test]
    async fn test_replaces_non_ascii_request_id() {
        let app = test_app();
        let request = Request::builder()
            .uri("/")
            .header(REQUEST_ID_HEADER, HeaderValue::from_bytes(&[0xff]).unwrap())
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let returned_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(is_valid_request_id(returned_id));
    }

    #[tokio::test]
    async fn test_replaces_empty_request_id() {
        let app = test_app();
        let request = Request::builder()
            .uri("/")
            .header(REQUEST_ID_HEADER, "")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let returned_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(!returned_id.is_empty());
        assert!(is_valid_request_id(returned_id));
    }
}
