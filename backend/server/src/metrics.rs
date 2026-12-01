use axum::{
    extract::State,
    http::{header, header::HeaderMap, StatusCode},
    response::IntoResponse,
};
use constant_time_eq::constant_time_eq;
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use std::sync::OnceLock;

use crate::state::AppState;

static PROMETHEUS_HANDLE: OnceLock<PrometheusHandle> = OnceLock::new();

pub fn init_metrics() -> PrometheusHandle {
    PROMETHEUS_HANDLE
        .get_or_init(|| {
            PrometheusBuilder::new()
                .install_recorder()
                .expect("Failed to install Prometheus recorder")
        })
        .clone()
}

pub async fn metrics_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    // If a metrics API token is configured, require it in the Authorization
    // header. This lets Prometheus scrapers authenticate while preventing
    // accidental public exposure of internal metrics.
    let expected_token = std::env::var("METRICS_API_TOKEN").ok();
    if !metrics_request_authorized(expected_token.as_deref(), &headers) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    Ok((
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        state.prometheus_handle.render(),
    ))
}

fn metrics_request_authorized(expected_token: Option<&str>, headers: &HeaderMap) -> bool {
    let Some(expected_token) = expected_token.filter(|token| !token.is_empty()) else {
        return true;
    };

    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");

    const BEARER_PREFIX: &str = "Bearer ";
    let provided_token = provided.strip_prefix(BEARER_PREFIX).unwrap_or(provided);

    constant_time_eq(provided_token.as_bytes(), expected_token.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::metrics_request_authorized;
    use axum::http::{header, HeaderMap, HeaderValue};

    #[test]
    fn metrics_endpoint_authentication_is_conditional_and_rejects_bad_tokens() {
        let empty_headers = HeaderMap::new();
        assert!(metrics_request_authorized(None, &empty_headers));
        assert!(metrics_request_authorized(Some(""), &empty_headers));
        assert!(!metrics_request_authorized(
            Some("scrape-secret"),
            &empty_headers
        ));

        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer wrong-secret"),
        );
        assert!(!metrics_request_authorized(Some("scrape-secret"), &headers));

        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer scrape-secret"),
        );
        assert!(metrics_request_authorized(Some("scrape-secret"), &headers));
    }
}
