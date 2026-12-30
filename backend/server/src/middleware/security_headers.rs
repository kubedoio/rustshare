use anyhow::{ensure, Result};
use axum::{
    extract::{Request, State},
    http::HeaderValue,
    middleware::Next,
    response::Response,
};

#[derive(Clone)]
pub struct BrowserPolicy {
    normal: HeaderValue,
    preview: HeaderValue,
    https: bool,
    report_only: bool,
    pub staged_shell: Option<std::sync::Arc<str>>,
}

impl BrowserPolicy {
    pub fn new(mode: &str, report: Option<&str>, public_url: &str, html: &str) -> Result<Self> {
        let report_only = mode
            .parse::<bool>()
            .map_err(|_| anyhow::anyhow!("RUSTSHARE_CSP_REPORT_ONLY must be true or false"))?;
        let mut policy = String::from(concat!(
            "default-src 'self'; worker-src 'self' blob:; connect-src 'self' wss:; ",
            "font-src 'self'; img-src 'self' data: blob:; object-src 'none'; script-src 'self'"
        ));
        let mut staged_shell = None;
        // Only the trusted build output supplies bootstrap hashes. Never copy arbitrary directives.
        const PREFIX: &str = r#"<meta http-equiv="content-security-policy" content=""#;
        if !html.is_empty() {
            use base64::{engine::general_purpose::STANDARD, Engine};
            use sha2::{Digest, Sha256};
            let (before, rest) = html
                .split_once(PREFIX)
                .ok_or_else(|| anyhow::anyhow!("missing frontend CSP meta"))?;
            let (meta, after) = rest
                .split_once("\">")
                .ok_or_else(|| anyhow::anyhow!("invalid frontend CSP meta"))?;
            let scripts = meta
                .split(';')
                .find_map(|s| s.trim().strip_prefix("script-src "))
                .unwrap_or_default();
            let mut found = false;
            for tail in html.split("<script>").skip(1) {
                let (body, _) = tail
                    .split_once("</script>")
                    .ok_or_else(|| anyhow::anyhow!("incomplete frontend bootstrap"))?;
                let hash = format!(
                    "'sha256-{}'",
                    STANDARD.encode(Sha256::digest(body.as_bytes()))
                );
                ensure!(
                    scripts.split_ascii_whitespace().any(|token| token == hash),
                    "frontend bootstrap hash mismatch"
                );
                policy.push(' ');
                policy.push_str(&hash);
                found = true;
            }
            ensure!(found, "missing frontend bootstrap");
            if report_only {
                staged_shell = Some(format!("{before}{after}").into());
            }
        }
        // Mermaid generates diagram-specific CSS. Track removal of these style exceptions in #826.
        policy.push_str("; style-src 'self'; style-src-elem 'self' 'unsafe-inline'; style-src-attr 'unsafe-inline'; base-uri 'self'; form-action 'self'");
        if report_only {
            policy.push_str("; require-trusted-types-for 'script'");
        }
        if let Some(uri) = report.filter(|s| !s.is_empty()) {
            ensure!(
                !uri.contains([';', ',', '\\'])
                    && !uri.chars().any(char::is_whitespace)
                    && ((uri.starts_with('/') && !uri.starts_with("//"))
                        || url::Url::parse(uri).is_ok_and(|u| u.scheme() == "https"
                            && u.username().is_empty()
                            && u.password().is_none())),
                "invalid RUSTSHARE_CSP_REPORT_URI"
            );
            policy.push_str("; report-uri ");
            policy.push_str(uri);
        }
        Ok(Self {
            normal: HeaderValue::from_str(&format!("{policy}; frame-ancestors 'none'"))?,
            preview: HeaderValue::from_static("default-src 'none'; script-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'"),
            https: url::Url::parse(public_url).is_ok_and(|u| u.scheme() == "https"),
            report_only,
            staged_shell,
        })
    }
}

/// Apply the configured browser policy to API, error and frontend responses.
pub async fn security_headers_middleware(
    State(policy): State<BrowserPolicy>,
    request: Request,
    next: Next,
) -> Response {
    if matches!(request.uri().path(), "/health" | "/health/ready") {
        return next.run(request).await;
    }
    let allows_same_origin_frame = is_file_preview_path(request.uri().path());
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    // Preserve stricter route-specific policies, including sanitized mail.
    headers.append(
        if policy.report_only && !allows_same_origin_frame {
            "content-security-policy-report-only"
        } else {
            "content-security-policy"
        },
        if allows_same_origin_frame {
            policy.preview
        } else {
            policy.normal
        },
    );
    if policy.https {
        headers.insert(
            "strict-transport-security",
            HeaderValue::from_static("max-age=63072000; includeSubDomains"),
        );
    }
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        "x-frame-options",
        HeaderValue::from_static(if allows_same_origin_frame {
            "SAMEORIGIN"
        } else {
            "DENY"
        }),
    );
    headers.insert(
        "referrer-policy",
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );

    response
}

fn is_file_preview_path(path: &str) -> bool {
    path.strip_prefix("/api/v1/files/")
        .and_then(|s| s.strip_suffix("/preview"))
        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::StatusCode, routing::get, Router};
    use tower::ServiceExt;

    fn test_app() -> Router {
        Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/api/vault-sync/v1/vaults", get(|| async { "ok" }))
            .route("/api/v1/files/123/preview", get(|| async { "ok" }))
            .route(
                "/error",
                get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
            )
            .layer(axum::middleware::from_fn_with_state(
                BrowserPolicy::new("false", None, "http://localhost", "").unwrap(),
                security_headers_middleware,
            ))
    }

    #[tokio::test]
    async fn test_health_does_not_get_security_headers() {
        let app = test_app();
        let request = Request::builder()
            .uri("/health")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert!(!headers.contains_key("x-content-type-options"));
        assert!(!headers.contains_key("x-frame-options"));
        assert!(!headers.contains_key("referrer-policy"));
    }

    #[tokio::test]
    async fn test_api_gets_security_headers() {
        let app = test_app();
        let request = Request::builder()
            .uri("/api/vault-sync/v1/vaults")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
        assert_eq!(
            headers.get("referrer-policy").unwrap(),
            "strict-origin-when-cross-origin"
        );
    }

    #[tokio::test]
    async fn test_file_preview_allows_same_origin_frame() {
        let app = test_app();
        let request = Request::builder()
            .uri("/api/v1/files/123/preview")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(headers.get("x-frame-options").unwrap(), "SAMEORIGIN");
        assert_eq!(
            headers.get("referrer-policy").unwrap(),
            "strict-origin-when-cross-origin"
        );
    }

    #[tokio::test]
    async fn policy_covers_errors_and_only_embeds_file_previews() {
        for path in [
            "/missing",
            "/error",
            "/healthx",
            "/api/v1/files/id/extra/preview",
            "/api/v1/files/123/preview",
        ] {
            let response = test_app()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let headers = response.headers();
            let csp = headers["content-security-policy"].to_str().unwrap();
            if path == "/api/v1/files/123/preview" {
                assert!(csp.contains("script-src 'none'"));
                assert!(!csp.contains("script-src 'self'"));
            }
            assert!(csp.contains(if path == "/api/v1/files/123/preview" {
                "frame-ancestors 'self'"
            } else {
                "frame-ancestors 'none'"
            }));
            assert!(!headers.contains_key("strict-transport-security"));
            assert!(!headers.contains_key("x-xss-protection"));
        }
    }

    #[tokio::test]
    async fn report_only_stages_the_generated_shell() {
        let html = r#"<meta http-equiv="content-security-policy" content="script-src 'self' 'sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0='"><script>abc</script>"#;
        assert!(BrowserPolicy::new("false", None, "", "<main></main>").is_err());
        assert!(
            BrowserPolicy::new("false", None, "", &html.replace(">abc<", ">changed<")).is_err()
        );
        assert!(BrowserPolicy::new("yes", None, "", html).is_err());
        assert!(BrowserPolicy::new("true", Some("/report; script-src *"), "", html).is_err());
        let policy =
            BrowserPolicy::new("true", Some("/report"), "https://example.test", html).unwrap();
        assert_eq!(policy.staged_shell.as_deref(), Some("<script>abc</script>"));
        let app = Router::new().route("/", get(|| async { "ok" })).layer(
            axum::middleware::from_fn_with_state(policy, security_headers_middleware),
        );
        let res = app
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(!res.headers().contains_key("content-security-policy"));
        let csp = res.headers()["content-security-policy-report-only"]
            .to_str()
            .unwrap();
        assert!(csp.contains("'sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0='"));
        assert!(csp.contains("report-uri /report"));
        assert!(csp.contains("connect-src 'self' wss:;"));
        assert!(csp.contains("style-src-elem 'self' 'unsafe-inline'"));
        assert!(csp
            .contains("script-src 'self' 'sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=';"));
        assert!(!csp.contains("unsafe-eval"));
        assert_eq!(
            res.headers()["strict-transport-security"],
            "max-age=63072000; includeSubDomains"
        );
    }
}
