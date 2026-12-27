use std::net::Ipv6Addr;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ServerUrlError {
    #[error("invalid server URL: {0}")]
    Parse(#[from] url::ParseError),
    #[error("server URL must use https:// or http://: {0}")]
    UnsupportedScheme(String),
    #[error("server URL must not contain a username or password")]
    UserInfo,
    #[error("insecure HTTP server URL is not allowed; switch to https:// or pass --allow-insecure-http for development")]
    InsecureHttp,
}

pub fn validate_server_url(input: &str, allow_insecure_http: bool) -> Result<Url, ServerUrlError> {
    let url = Url::parse(input)?;
    let authority = input
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .unwrap_or_default();
    if authority.contains('@') {
        return Err(ServerUrlError::UserInfo);
    }

    match url.scheme() {
        "https" => Ok(url),
        "http" if is_loopback(&url) || allow_insecure_http => Ok(url),
        "http" => Err(ServerUrlError::InsecureHttp),
        scheme => Err(ServerUrlError::UnsupportedScheme(scheme.to_string())),
    }
}

pub fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address == Ipv6Addr::LOCALHOST,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_server_urls() {
        for accepted in [
            "https://example.com",
            "http://localhost:8080",
            "http://127.0.0.1",
            "http://127.1.2.3",
            "http://[::1]:8080",
        ] {
            assert!(validate_server_url(accepted, false).is_ok(), "{accepted}");
        }

        for rejected in [
            "http://example.com",
            "http://localhost.example.com",
            "ftp://example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://user:pw@host",
            "garbage",
        ] {
            assert!(validate_server_url(rejected, false).is_err(), "{rejected}");
        }
        assert!(validate_server_url("http://example.com", true).is_ok());
    }

    #[test]
    fn rejects_userinfo_and_localhost_lookalikes() {
        for rejected in ["https://user@host", "https://@host", "https://user:pw@host"] {
            assert!(validate_server_url(rejected, true).is_err(), "{rejected}");
        }
        for rejected in ["http://localhost.example.com", "http://[::ffff:127.0.0.1]"] {
            assert!(validate_server_url(rejected, false).is_err(), "{rejected}");
        }
    }
}
