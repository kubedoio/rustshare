use std::net::IpAddr;
use std::str::FromStr;

use anyhow::{anyhow, bail, ensure, Result};
use sqlx::postgres::{PgConnectOptions, PgSslMode};
use tokio_rustls::rustls::{pki_types::pem::PemObject, pki_types::CertificateDer, RootCertStore};
use url::Url;

const DATABASE_CA: &str = "RUSTSHARE_DATABASE_SSL_ROOT_CERT";
const INTERNAL_OPT_OUT: &str = "RUSTSHARE_ALLOW_INSECURE_INTERNAL_TRANSPORT";
const COMPOSE_HOSTS: &str = "postgres,rustfs,backend";

/// Release builds enforce startup security checks, including under local Compose.
pub fn strict_startup_checks() -> bool {
    !cfg!(debug_assertions)
}

#[derive(Clone, Copy, Debug)]
pub enum EndpointKind {
    ObjectStoreInternal,
    ObjectStorePublic,
    WorkerApi,
}

impl EndpointKind {
    fn variable(self) -> &'static str {
        match self {
            Self::ObjectStoreInternal => "RUSTFS_ENDPOINT",
            Self::ObjectStorePublic => "RUSTFS_PUBLIC_ENDPOINT",
            Self::WorkerApi => "RUSTSHARE_API_BASE_URL",
        }
    }
}

/// Quickstart runs the release binary with an explicit non-production profile.
/// Its service connections still use the same checks as production.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TransportMode {
    Debug,
    LocalQuickstart,
    Production,
}

/// Policy for operator-configured service-to-service connections.
pub struct TransportPolicy {
    mode: TransportMode,
    allow_insecure_internal: bool,
    internal_hosts: Vec<String>,
    insecure_endpoints: Vec<String>,
}

impl TransportPolicy {
    pub fn from_env() -> Self {
        Self::new(
            strict_startup_checks(),
            enabled("RUSTSHARE_LOCAL_DEVELOPMENT"),
            enabled(INTERNAL_OPT_OUT),
            std::env::var_os("RUSTSHARE_INTERNAL_PLAINTEXT_HOSTS")
                .as_deref()
                .map(std::ffi::OsStr::to_string_lossy)
                .as_deref(),
        )
    }

    pub(super) fn new(
        release_build: bool,
        local_development: bool,
        allow_insecure_internal: bool,
        internal_hosts: Option<&str>,
    ) -> Self {
        Self {
            mode: match (release_build, local_development) {
                (false, _) => TransportMode::Debug,
                (true, true) => TransportMode::LocalQuickstart,
                (true, false) => TransportMode::Production,
            },
            allow_insecure_internal,
            internal_hosts: internal_hosts
                .unwrap_or(COMPOSE_HOSTS)
                .split(',')
                .filter_map(|host| normalize_host(host.trim()))
                .collect(),
            insecure_endpoints: Vec::new(),
        }
    }

    pub(super) fn requires_secret_validation(&self) -> bool {
        self.mode != TransportMode::Debug
    }

    fn is_internal(&self, host: &str) -> bool {
        is_loopback(host) || self.internal_hosts.iter().any(|name| name == host)
    }

    pub fn http_endpoint(
        &mut self,
        kind: EndpointKind,
        value: &str,
        app_public_origin_is_loopback: bool,
    ) -> Result<Url> {
        let variable = kind.variable();
        let invalid = || {
            anyhow!(
            "{variable} must be an absolute HTTP(S) URL with a host and without credentials, query, or fragment"
        )
        };
        let url = Url::parse(value).map_err(|_| invalid())?;
        let host = url
            .host_str()
            .and_then(normalize_host)
            .ok_or_else(invalid)?;
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.port() != Some(0),
            invalid()
        );

        if url.scheme() == "https" {
            return Ok(url);
        }
        if matches!(kind, EndpointKind::ObjectStorePublic) {
            ensure!(
                match self.mode {
                    TransportMode::Production => false,
                    TransportMode::LocalQuickstart =>
                        app_public_origin_is_loopback && is_loopback(&host),
                    TransportMode::Debug => true,
                },
                "{variable} must use https:// for client presigned URLs"
            );
        } else {
            self.check_internal_hop(variable, &host, self.is_internal(&host), "https://")?;
        }
        Ok(url)
    }

    pub fn database_options(&mut self, variable: &str, value: &str) -> Result<PgConnectOptions> {
        let invalid =
            || anyhow!("{variable} must be a PostgreSQL connection URL with valid options");
        let url = Url::parse(value).map_err(|_| invalid())?;
        ensure!(matches!(url.scheme(), "postgres" | "postgresql"), invalid());

        let explicit_sslmode = url
            .query_pairs()
            .any(|(key, _)| matches!(key.as_ref(), "sslmode" | "ssl-mode"));
        // SQLx warns with raw values for unknown query parameters.
        let mut options = tracing::dispatcher::with_default(&tracing::Dispatch::none(), || {
            PgConnectOptions::from_str(value)
        })
        .map_err(|_| invalid())?;
        let unix_socket = options.get_socket().is_some() || options.get_host().starts_with('/');
        if !unix_socket {
            let host = normalize_host(options.get_host()).ok_or_else(invalid)?;
            let verified = matches!(
                options.get_ssl_mode(),
                PgSslMode::VerifyFull | PgSslMode::VerifyCa
            );
            if !(explicit_sslmode && verified) {
                self.check_internal_hop(
                    variable,
                    &host,
                    self.is_internal(&host),
                    "sslmode=verify-full (preferred) or sslmode=verify-ca",
                )?;
            }
            if options.get_host().starts_with('[') {
                options = options.host(&host);
            }
        }

        if let Some(path) = certificate_path(DATABASE_CA) {
            let pem = read_pem(DATABASE_CA, &path)?;
            let invalid_cert = || anyhow!("{DATABASE_CA} must contain a valid PEM CA bundle");
            let mut roots = RootCertStore::empty();
            for cert in CertificateDer::pem_slice_iter(&pem) {
                roots
                    .add(cert.map_err(|_| invalid_cert())?)
                    .map_err(|_| invalid_cert())?;
            }
            ensure!(!roots.is_empty(), invalid_cert());
            options = options.ssl_root_cert_from_pem(pem);
        }
        Ok(options)
    }

    fn check_internal_hop(
        &mut self,
        variable: &str,
        host: &str,
        internal: bool,
        required: &str,
    ) -> Result<()> {
        // Only service-to-service callers reach this exception. Public presigns are checked separately.
        if self.mode != TransportMode::Debug && !internal && !self.allow_insecure_internal {
            bail!("{variable} must use {required} for an external host");
        }
        if self.allow_insecure_internal {
            self.insecure_endpoints.push(format!("{variable} ({host})"));
        }
        Ok(())
    }

    /// Emit one diagnostic after all configured endpoints have been checked.
    pub fn warn_if_opted_out(&self) {
        if self.allow_insecure_internal {
            tracing::warn!(
                endpoints = %self.insecure_endpoints.join(", "),
                "RUSTSHARE_ALLOW_INSECURE_INTERNAL_TRANSPORT enabled; endpoints allowing unverified transport"
            );
        }
    }
}

pub(crate) fn certificate_path(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|path| !path.is_empty())
}

pub(crate) fn read_pem(name: &str, path: &std::ffi::OsStr) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|_| anyhow!("{name} must point to a readable PEM file"))
}

fn enabled(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| value.eq_ignore_ascii_case("true"))
}

fn normalize_host(host: &str) -> Option<String> {
    let literal = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = literal.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    (!host.is_empty()
        && !host.ends_with('.')
        && host.parse::<IpAddr>().is_err()
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_')))
    .then(|| host.to_ascii_lowercase())
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use std::{io::Read, sync::Mutex};

    use super::*;

    fn production_policy() -> TransportPolicy {
        TransportPolicy::new(true, false, false, None)
    }

    #[test]
    fn release_quickstart_keeps_machine_secret_validation() {
        assert!(TransportPolicy::new(true, true, false, None).requires_secret_validation());
        assert!(production_policy().requires_secret_validation());
        assert!(!TransportPolicy::new(false, true, false, None).requires_secret_validation());
    }

    #[test]
    fn production_http_transport_checks_endpoint_kind_and_host() {
        for (host, internal) in [
            ("localhost", true),
            ("LOCALHOST.", true),
            ("127.0.0.42", true),
            ("[::1]", true),
            ("postgres", true),
            ("rustfs", true),
            ("backend", true),
            ("10.0.0.1", false),
            ("[fd00::1]", false),
            ("rustfs.example.com", false),
        ] {
            for kind in [EndpointKind::ObjectStoreInternal, EndpointKind::WorkerApi] {
                assert_eq!(
                    production_policy()
                        .http_endpoint(kind, &format!("http://{host}"), false)
                        .is_ok(),
                    internal,
                    "{kind:?} at {host}"
                );
                assert!(production_policy()
                    .http_endpoint(kind, &format!("https://{host}"), false)
                    .is_ok());
            }
            assert!(production_policy()
                .http_endpoint(
                    EndpointKind::ObjectStorePublic,
                    &format!("http://{host}"),
                    true
                )
                .is_err());
            assert!(production_policy()
                .http_endpoint(
                    EndpointKind::ObjectStorePublic,
                    &format!("https://{host}"),
                    false
                )
                .is_ok());
        }
    }

    #[test]
    fn production_database_transport_checks_resolved_host_and_ssl_mode() {
        for (host, internal) in [
            ("localhost", true),
            ("127.0.0.42", true),
            ("[::1]", true),
            ("postgres", true),
            ("db.example.com", false),
            ("10.0.0.1", false),
            ("[fd00::1]", false),
        ] {
            for (query, verified) in [
                ("", false),
                ("?sslmode=disable", false),
                ("?sslmode=allow", false),
                ("?sslmode=prefer", false),
                ("?sslmode=require", false),
                ("?sslmode=verify-ca", true),
                ("?sslmode=verify-full", true),
            ] {
                assert_eq!(
                    production_policy()
                        .database_options("DATABASE_URL", &format!("postgres://{host}/db{query}"))
                        .is_ok(),
                    internal || verified,
                    "{host}{query}"
                );
            }
        }
        let error = production_policy()
            .database_options(
                "MEMORY_DATABASE_URL",
                "postgres://test:dummy-password@postgres/db?host=db.example.com&sslmode=require",
            )
            .unwrap_err();
        assert!(error.to_string().contains("MEMORY_DATABASE_URL"));
        assert!(!error.to_string().contains("dummy-password"));
        let error = production_policy()
            .database_options(
                "DATABASE_URL",
                "postgres://db.example.com/db?sslmode=dummy-password",
            )
            .unwrap_err();
        assert!(!error.to_string().contains("dummy-password"));
    }

    #[test]
    fn internal_transport_opt_out_reports_only_the_actual_host() {
        let mut policy = TransportPolicy::new(true, false, true, None);
        let mut strict = TransportPolicy::new(true, false, false, None);
        for kind in [EndpointKind::WorkerApi, EndpointKind::ObjectStoreInternal] {
            assert!(strict
                .http_endpoint(kind, "http://external.example.com", false)
                .is_err());
        }
        let external_db = "postgres://external.example.com/db?sslmode=disable";
        assert!(strict
            .database_options("DATABASE_URL", external_db)
            .is_err());
        let mut opted_out = TransportPolicy::new(true, false, true, None);
        assert!(opted_out
            .database_options("DATABASE_URL", external_db)
            .is_ok());
        assert!(opted_out
            .http_endpoint(
                EndpointKind::ObjectStorePublic,
                "http://external.example.com",
                false
            )
            .is_err());
        assert!(policy
            .http_endpoint(EndpointKind::WorkerApi, "http://private.example.com", false)
            .is_ok());
        assert!(policy
            .http_endpoint(
                EndpointKind::ObjectStoreInternal,
                "http://private.example.com:9000/private-path",
                false,
            )
            .is_ok());
        assert!(policy
            .http_endpoint(EndpointKind::ObjectStorePublic, "http://localhost", true)
            .is_err());
        let (mut reader, writer) = std::io::pipe().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(Mutex::new(writer))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            assert!(policy
                .database_options(
                    "DATABASE_URL",
                    "postgres://someone:dummy-password@db.example.com:5432/private-db?ignored=private-query",
                )
                .is_ok());
            policy.warn_if_opted_out();
        });
        let mut warning = String::new();
        reader.read_to_string(&mut warning).unwrap();
        assert_eq!(warning.lines().count(), 1);
        assert!(warning.contains("WARN"));
        assert!(warning.contains(
            "RUSTSHARE_API_BASE_URL (private.example.com), RUSTFS_ENDPOINT (private.example.com), DATABASE_URL (db.example.com)"
        ));
        for forbidden in [
            "someone",
            "dummy-password",
            "private-path",
            "private-query",
            ":9000",
            ":5432",
        ] {
            assert!(!warning.contains(forbidden));
        }
    }

    #[test]
    fn production_always_requires_https_for_public_s3() {
        for opt_out in [false, true] {
            let mut policy = TransportPolicy::new(true, false, opt_out, Some("localhost"));
            assert!(policy
                .http_endpoint(
                    EndpointKind::ObjectStorePublic,
                    "http://localhost:9000",
                    true
                )
                .is_err());
        }
    }

    #[test]
    fn local_development_requires_loopback_on_both_public_origins() {
        for (app_loopback, public_s3, accepted) in [
            (true, "http://localhost:9000", true),
            (true, "http://[::1]:9000", true),
            (false, "http://localhost:9000", false),
            (true, "http://files.example.com", false),
        ] {
            assert_eq!(
                TransportPolicy::new(true, true, false, None)
                    .http_endpoint(EndpointKind::ObjectStorePublic, public_s3, app_loopback)
                    .is_ok(),
                accepted
            );
        }
    }

    #[test]
    fn transport_errors_use_variable_names_without_url_data() {
        for (kind, name) in [
            (EndpointKind::ObjectStoreInternal, "RUSTFS_ENDPOINT"),
            (EndpointKind::ObjectStorePublic, "RUSTFS_PUBLIC_ENDPOINT"),
            (EndpointKind::WorkerApi, "RUSTSHARE_API_BASE_URL"),
        ] {
            let error = production_policy()
                .http_endpoint(
                    kind,
                    "http://test:dummy-password@external.example.com",
                    false,
                )
                .unwrap_err();
            assert!(error.to_string().contains(name));
            assert!(!error.to_string().contains("dummy-password"));
        }
    }
}
