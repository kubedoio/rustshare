use axum::{extract::MatchedPath, extract::Request, middleware::Next, response::Response};
use metrics::{counter, histogram};
use std::time::Instant;

pub async fn metrics_middleware(request: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = method_label(request.method());
    let path = path_label(
        request
            .extensions()
            .get::<MatchedPath>()
            .map(MatchedPath::as_str),
        request.uri().path(),
    );

    let response = next.run(request).await;

    let status = response.status().as_u16().to_string();
    let duration = start.elapsed().as_secs_f64();

    counter!(
        "http_requests_total",
        "method" => method,
        "path" => path.clone(),
        "status" => status
    )
    .increment(1);
    histogram!(
        "http_request_duration_seconds",
        "method" => method,
        "path" => path
    )
    .record(duration);

    response
}

fn method_label(method: &axum::http::Method) -> &'static str {
    match method.as_str() {
        "CONNECT" => "CONNECT",
        "DELETE" => "DELETE",
        "GET" => "GET",
        "HEAD" => "HEAD",
        "OPTIONS" => "OPTIONS",
        "PATCH" => "PATCH",
        "POST" => "POST",
        "PUT" => "PUT",
        "TRACE" => "TRACE",
        _ => "OTHER",
    }
}

fn path_label(matched_path: Option<&str>, request_path: &str) -> String {
    if let Some(matched_path) = matched_path {
        return matched_path.to_owned();
    }

    if request_path == "/api" || request_path.starts_with("/api/") {
        "<unknown_api>".to_owned()
    } else {
        "<spa_fallback>".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{method_label, metrics_middleware, path_label};
    use crate::metrics::init_metrics;
    use axum::{
        body::Body,
        http::{Method, Request, StatusCode},
        middleware::from_fn,
        routing::any,
        Router,
    };
    use std::collections::BTreeSet;
    use tower::{ServiceBuilder, ServiceExt};

    async fn ok() -> StatusCode {
        StatusCode::OK
    }

    fn http_series_count(rendered: &str) -> usize {
        rendered
            .lines()
            .filter(|line| {
                !line.starts_with('#')
                    && (line.starts_with("http_requests_total{")
                        || line.starts_with("http_request_duration_seconds_"))
            })
            .count()
    }

    #[tokio::test]
    async fn middleware_exposition_uses_bounded_private_safe_labels() {
        let metrics = init_metrics();
        let fallback = ServiceBuilder::new()
            .layer(from_fn(metrics_middleware))
            .service(any(ok));
        let app = Router::new()
            .route("/api/v1/files/{file_id}", any(ok))
            .route("/api/{*path}", any(ok))
            .layer(from_fn(metrics_middleware))
            .fallback_service(fallback);

        let paths = [
            "/api/v1/files/550e8400-e29b-41d4-a716-446655440000?search=query-secret-01",
            "/api/v1/files/jane.doe@example.invalid/report-budget-q4.xlsx",
            "/api/v1/files/bearer-token-secret-03",
            "/api/v1/files/%2Fprivate%2Fdocument-name-secret-04",
            "/api/unknown/jane.doe@example.invalid/access-token-secret-05",
            "/workspace/private-user-06/document-name-secret-06",
            "/file/550e8400-e29b-41d4-a716-446655440000",
        ];
        for path in paths {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .body(Body::empty())
                        .expect("valid synthetic request"),
                )
                .await
                .expect("router service succeeds");
            assert_eq!(response.status(), StatusCode::OK);
        }

        let extension_method = Method::from_bytes(b"X-PRIVATE-METHOD-07")
            .expect("synthetic extension method is valid");
        app.clone()
            .oneshot(
                Request::builder()
                    .method(extension_method)
                    .uri("/workspace/method-secret-07")
                    .body(Body::empty())
                    .expect("valid synthetic request"),
            )
            .await
            .expect("router service succeeds");

        let before_unique_paths = http_series_count(&metrics.render());
        for index in 0..1_000 {
            let path = format!("/workspace/unmatched-secret-{index}");
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .body(Body::empty())
                        .expect("valid synthetic request"),
                )
                .await
                .expect("router service succeeds");
        }

        let rendered = metrics.render();
        assert_eq!(http_series_count(&rendered), before_unique_paths);
        assert!(rendered.contains("path=\"/api/v1/files/{file_id}\""));
        assert!(rendered.contains("path=\"/api/{*path}\""));
        assert!(rendered.contains("path=\"<spa_fallback>\""));
        assert!(rendered.contains("method=\"GET\""));
        assert!(rendered.contains("method=\"OTHER\""));
        for marker in [
            "query-secret-01",
            "jane.doe@example.invalid",
            "report-budget-q4.xlsx",
            "bearer-token-secret-03",
            "private/document-name-secret-04",
            "access-token-secret-05",
            "private-user-06",
            "document-name-secret-06",
            "method-secret-07",
            "unmatched-secret-999",
        ] {
            assert!(!rendered.contains(marker), "metric output leaked {marker}");
        }

        let paths: BTreeSet<_> = rendered
            .lines()
            .filter(|line| {
                !line.starts_with('#')
                    && (line.starts_with("http_requests_total{")
                        || line.starts_with("http_request_duration_seconds_"))
            })
            .filter_map(|line| {
                let start = line.find("path=\"")? + "path=\"".len();
                let end = line[start..].find('"')? + start;
                Some(&line[start..end])
            })
            .collect();
        assert!(paths.contains("/api/v1/files/{file_id}"));
        assert!(paths.contains("/api/{*path}"));
        assert!(paths.contains("<spa_fallback>"));
        assert!(
            paths.len() <= 3,
            "unexpected path-label cardinality: {paths:?}"
        );
    }

    #[test]
    fn unmatched_paths_and_methods_are_bounded() {
        assert_eq!(path_label(None, "/api"), "<unknown_api>");
        assert_eq!(path_label(None, "/api/anything/private"), "<unknown_api>");
        assert_eq!(
            path_label(None, "/files/name@example.invalid"),
            "<spa_fallback>"
        );
        assert_eq!(
            path_label(Some("/api/v1/files/{id}"), "/private/secret"),
            "/api/v1/files/{id}"
        );
        assert_eq!(method_label(&Method::GET), "GET");
        assert_eq!(method_label(&Method::POST), "POST");
        assert_eq!(
            method_label(&Method::from_bytes(b"X-UNBOUNDED").unwrap()),
            "OTHER"
        );
    }
}
