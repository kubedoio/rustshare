use axum::{extract::ConnectInfo, http::HeaderMap};
use ipnet::IpNet;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};

/// Emit at most one process-wide upgrade warning when forwarded headers arrive
/// from an untrusted peer. Without it, an upgraded proxy deployment that forgot
/// to configure trusted CIDRs silently keys all clients to the proxy address.
static WARNED_UNTRUSTED_FORWARDED_HEADERS: AtomicBool = AtomicBool::new(false);

/// Networks whose forwarded headers are trusted.
///
/// The immediate TCP peer must belong to one of these networks before any
/// `X-Forwarded-For` / `X-Real-IP` / `Forwarded` value is considered. The set
/// is parsed once at startup from `RUSTSHARE_TRUSTED_PROXY_CIDRS`, so request
/// handling never re-parses the configuration.
#[derive(Debug, Clone, Default)]
pub struct TrustedProxies {
    networks: Vec<IpNet>,
}

impl TrustedProxies {
    /// Empty set: no proxy is trusted, so forwarded headers are ignored.
    pub fn empty() -> Self {
        Self {
            networks: Vec::new(),
        }
    }

    /// Build a trusted-proxy set from already parsed networks.
    pub fn new(networks: Vec<IpNet>) -> Self {
        Self { networks }
    }

    /// Parse `RUSTSHARE_TRUSTED_PROXY_CIDRS`.
    ///
    /// An unset or blank value means "trust no proxy". Invalid entries fail
    /// startup instead of being silently ignored, so a typo cannot leave the
    /// deployment in an unexpectedly secure-but-broken (or unexpectedly
    /// trusting) state.
    pub fn from_env() -> Result<Self, String> {
        let raw = std::env::var("RUSTSHARE_TRUSTED_PROXY_CIDRS").unwrap_or_default();
        Self::parse(&raw)
    }

    /// Parse a comma-separated list of CIDRs. Bare IP addresses are accepted
    /// as single-host networks (`/32` or `/128`) for operator convenience.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let mut networks = Vec::new();
        for entry in raw.split(',') {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            let network = if entry.contains('/') {
                entry.parse::<IpNet>().map_err(|error| {
                    format!("invalid RUSTSHARE_TRUSTED_PROXY_CIDRS entry {entry:?}: {error}")
                })?
            } else {
                let ip = entry.parse::<IpAddr>().map_err(|error| {
                    format!("invalid RUSTSHARE_TRUSTED_PROXY_CIDRS entry {entry:?}: {error}")
                })?;
                host_network(ip)
            };
            networks.push(network);
        }
        Ok(Self { networks })
    }

    /// Whether an address belongs to a configured trusted proxy network.
    pub fn is_trusted(&self, ip: IpAddr) -> bool {
        let ip = normalize_ip(ip);
        self.networks.iter().any(|network| network.contains(&ip))
    }

    /// Number of configured networks (for startup logging/tests).
    pub fn len(&self) -> usize {
        self.networks.len()
    }

    /// Whether no proxy networks are configured.
    pub fn is_empty(&self) -> bool {
        self.networks.is_empty()
    }
}

fn host_network(ip: IpAddr) -> IpNet {
    match normalize_ip(ip) {
        IpAddr::V4(ipv4) => {
            IpNet::new(IpAddr::V4(ipv4), 32).expect("a /32 network is always valid")
        }
        IpAddr::V6(ipv6) => {
            IpNet::new(IpAddr::V6(ipv6), 128).expect("a /128 network is always valid")
        }
    }
}

/// Normalize IPv4-mapped IPv6 addresses so a dual-stack listener still matches
/// IPv4 proxy CIDRs and so rate-limit buckets do not split one client in two.
fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(ipv6) => ipv6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(ipv6)),
        IpAddr::V4(_) => ip,
    }
}

/// Extract the real client IP address for rate limiting and security events.
///
/// # Trust model
///
/// Forwarded headers are honored **only** when the immediate TCP peer is known
/// (`ConnectInfo`) and that peer belongs to a configured trusted-proxy network.
/// An untrusted peer, or a request without peer information, never controls the
/// result through headers. There is deliberately no fallback that trusts
/// headers when the peer is unknown.
///
/// # Precedence (trusted peer only)
///
/// 1. `X-Forwarded-For`, walked right-to-left. Hops that are themselves trusted
///    proxies are skipped, and the first non-trusted hop is the client. That
///    hop may be private or loopback (a legitimate LAN client) and is accepted
///    in this path.
/// 2. `X-Real-IP`, only when `X-Forwarded-For` is absent.
/// 3. `Forwarded` (RFC 7239), only when both headers above are absent.
/// 4. The immediate peer address.
///
/// Empty list segments (for example a trailing comma) are skipped. The first
/// non-empty but unparseable hop encountered from the right is terminal:
/// resolution returns `None` so the caller falls back to the peer, rather than
/// continuing further left into client-controlled entries.
pub fn extract_client_ip(
    headers: &HeaderMap,
    connect_info: Option<&ConnectInfo<SocketAddr>>,
    trusted_proxies: &TrustedProxies,
) -> Option<IpAddr> {
    let Some(ConnectInfo(peer)) = connect_info else {
        // Without a known peer there is no way to distinguish a proxy from a
        // direct client, so headers are never trusted.
        tracing::warn!("Could not extract client IP without a direct connection address");
        return None;
    };

    let peer_ip = normalize_ip(peer.ip());
    if !trusted_proxies.is_trusted(peer_ip) {
        if has_forwarded_headers(headers) {
            warn_untrusted_forwarded_headers_once(peer_ip);
        }
        tracing::debug!(
            "Direct connection IP {} is not a trusted proxy; ignoring forwarded headers",
            peer_ip
        );
        return Some(peer_ip);
    }

    let forwarded = if headers.contains_key("x-forwarded-for") {
        forwarded_for_hop(headers, trusted_proxies)
    } else if headers.contains_key("x-real-ip") {
        x_real_ip_hop(headers, trusted_proxies)
    } else {
        forwarded_header_hop(headers, trusted_proxies)
    };

    match forwarded {
        Some(ip) => {
            tracing::debug!(
                "Extracted client IP {} from trusted proxy peer {}",
                ip,
                peer_ip
            );
            Some(ip)
        }
        None => {
            tracing::debug!(
                "No usable forwarded client IP from trusted proxy peer {}; using peer",
                peer_ip
            );
            Some(peer_ip)
        }
    }
}

/// Whether any forwarded client-IP header is present.
fn has_forwarded_headers(headers: &HeaderMap) -> bool {
    ["x-forwarded-for", "x-real-ip", "forwarded"]
        .iter()
        .any(|name| headers.contains_key(*name))
}

/// Warn once per process that forwarded headers are being ignored.
fn warn_untrusted_forwarded_headers_once(peer_ip: IpAddr) {
    if !WARNED_UNTRUSTED_FORWARDED_HEADERS.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            peer = %peer_ip,
            "Ignoring forwarded client-IP headers from an untrusted peer. If this server is behind a reverse proxy, set RUSTSHARE_TRUSTED_PROXY_CIDRS to the proxy network; otherwise every client shares one login rate-limit bucket and the failed-login lockout keys on the proxy address."
        );
    }
}

/// Join all header lines for `name` in order with `", "`.
///
/// HTTP allows a header to arrive as multiple lines. A proxy that appends its
/// own line must not be shadowed by a client-supplied earlier line, so callers
/// process the joined value right-to-left. Returns `None` only when the header
/// is absent; a present header with no UTF-8 values yields an empty string.
fn joined_header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    if !headers.contains_key(name) {
        return None;
    }
    let mut joined = String::new();
    for value in headers.get_all(name) {
        let Ok(value) = value.to_str() else {
            continue;
        };
        if !joined.is_empty() {
            joined.push_str(", ");
        }
        joined.push_str(value);
    }
    Some(joined)
}

/// Walk `X-Forwarded-For` right-to-left, skipping trusted proxy hops.
///
/// The first non-empty unparseable hop is terminal and returns `None`; empty
/// list segments are skipped.
fn forwarded_for_hop(headers: &HeaderMap, trusted_proxies: &TrustedProxies) -> Option<IpAddr> {
    let value = joined_header_value(headers, "x-forwarded-for")?;
    for entry in value.split(',').rev() {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Ok(ip) = entry.parse::<IpAddr>() else {
            return None;
        };
        let ip = normalize_ip(ip);
        if !trusted_proxies.is_trusted(ip) {
            return Some(ip);
        }
    }
    None
}

/// Walk `X-Real-IP` right-to-left, skipping trusted proxy hops.
///
/// A proxy that appends its own header line must win over a client-supplied
/// earlier line, so joined entries are processed from the right. The first
/// non-empty unparseable entry is terminal and returns `None`; empty entries
/// are skipped.
fn x_real_ip_hop(headers: &HeaderMap, trusted_proxies: &TrustedProxies) -> Option<IpAddr> {
    let value = joined_header_value(headers, "x-real-ip")?;
    for entry in value.split(',').rev() {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Ok(ip) = entry.parse::<IpAddr>() else {
            return None;
        };
        let ip = normalize_ip(ip);
        if !trusted_proxies.is_trusted(ip) {
            return Some(ip);
        }
    }
    None
}

/// Walk the comma-separated RFC 7239 `Forwarded` elements right-to-left.
///
/// The first non-empty element without a parseable `for=` value is terminal and
/// returns `None`; empty list segments are skipped.
fn forwarded_header_hop(headers: &HeaderMap, trusted_proxies: &TrustedProxies) -> Option<IpAddr> {
    let value = joined_header_value(headers, "forwarded")?;
    for element in value.split(',').rev() {
        let element = element.trim();
        if element.is_empty() {
            continue;
        }
        let raw_value = element.split(';').find_map(|pair| {
            let (name, raw_value) = pair.split_once('=')?;
            name.trim().eq_ignore_ascii_case("for").then_some(raw_value)
        })?;
        let ip = parse_forwarded_for_value(raw_value)?;
        let ip = normalize_ip(ip);
        if !trusted_proxies.is_trusted(ip) {
            return Some(ip);
        }
    }
    None
}

/// Parse the `for=` value of a `Forwarded` element.
///
/// Accepts bare IPv4/IPv6, quoted values, IPv4 with a port, and the RFC 7239
/// bracketed IPv6 form (`[2001:db8::1]` / `[2001:db8::1]:8080`). Unknown or
/// malformed values return `None`.
fn parse_forwarded_for_value(raw: &str) -> Option<IpAddr> {
    let value = raw.trim().trim_matches('"').trim();
    if let Some(rest) = value.strip_prefix('[') {
        // [2001:db8::1] or [2001:db8::1]:8080
        return rest.split(']').next()?.parse::<IpAddr>().ok();
    }
    if let Ok(ip) = value.parse::<IpAddr>() {
        return Some(ip);
    }
    // IPv4 with a port: 192.0.2.60:8080. An unbracketed IPv6 value must not
    // be split at its last colon, so only accept a numeric final segment.
    let (host, port) = value.rsplit_once(':')?;
    if port.chars().all(|character| character.is_ascii_digit()) {
        host.parse::<IpAddr>().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn trusted(cidrs: &str) -> TrustedProxies {
        TrustedProxies::parse(cidrs).expect("test CIDRs must parse")
    }

    fn peer(addr: &str) -> ConnectInfo<SocketAddr> {
        ConnectInfo(addr.parse().expect("test peer address must parse"))
    }

    fn headers(name: &'static str, value: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(name, HeaderValue::from_static(value));
        headers
    }

    #[test]
    fn private_client_ip_is_accepted_from_trusted_peer() {
        let headers = headers("x-forwarded-for", "192.168.1.50");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.168.1.50".parse().unwrap()));
    }

    #[test]
    fn spoofed_leftmost_xff_entry_is_ignored() {
        // The rightmost entry is appended by the trusted proxy; a client that
        // prepends its own value must not win.
        let headers = headers("x-forwarded-for", "1.2.3.4, 192.168.1.50");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.168.1.50".parse().unwrap()));
    }

    #[test]
    fn rightmost_untrusted_hop_is_selected() {
        // Right-to-left: the immediate peer is trusted, its appended hop is a
        // trusted proxy, and the next hop is the real LAN client.
        let headers = headers("x-forwarded-for", "203.0.113.9, 10.0.0.5, 172.18.0.2");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("10.0.0.5".parse().unwrap()));
    }

    #[test]
    fn untrusted_peer_ignores_forwarded_headers() {
        let headers = headers("x-forwarded-for", "1.2.3.4");
        let connect_info = peer("203.0.113.5:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("203.0.113.5".parse().unwrap()));
    }

    #[test]
    fn no_connect_info_never_trusts_forwarded_headers() {
        let headers = headers("x-forwarded-for", "1.2.3.4");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, None, &proxies);
        assert_eq!(ip, None);
    }

    #[test]
    fn trusted_proxy_chain_is_skipped() {
        let headers = headers("x-forwarded-for", "203.0.113.7, 10.1.0.2, 172.16.0.5");
        let connect_info = peer("172.16.0.5:54321");
        let proxies = trusted("172.16.0.0/12, 10.1.0.0/16");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("203.0.113.7".parse().unwrap()));
    }

    #[test]
    fn all_trusted_hops_fall_back_to_peer() {
        let headers = headers("x-forwarded-for", "172.16.0.5, 172.16.0.6");
        let connect_info = peer("172.16.0.5:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("172.16.0.5".parse().unwrap()));
    }

    #[test]
    fn ipv4_and_ipv6_trusted_proxies_are_supported() {
        let headers = headers("x-forwarded-for", "2001:db8::5");
        let connect_info = peer("[fd00::2]:54321");
        let proxies = trusted("172.16.0.0/12, fc00::/7");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("2001:db8::5".parse().unwrap()));
    }

    #[test]
    fn ipv4_mapped_peer_matches_ipv4_trusted_network() {
        let headers = headers("x-forwarded-for", "192.168.1.50");
        let connect_info = peer("[::ffff:172.18.0.2]:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.168.1.50".parse().unwrap()));
    }

    #[test]
    fn malformed_rightmost_xff_entry_is_terminal_and_falls_back_to_peer() {
        // A rightmost value the proxy cannot parse must stop the walk: falling
        // through to further-left entries would let a client control the result.
        let headers = headers("x-forwarded-for", "10.0.0.9, garbage");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("172.18.0.2".parse().unwrap()));
    }

    #[test]
    fn malformed_entries_left_of_valid_rightmost_hop_are_ignored() {
        // Parsing starts at the right, so malformed client-supplied entries on
        // the left are never reached.
        let headers = headers("x-forwarded-for", "not-an-ip, 10.0.0.9");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("10.0.0.9".parse().unwrap()));
    }

    #[test]
    fn empty_xff_segments_are_skipped_not_terminal() {
        let headers = headers("x-forwarded-for", "10.0.0.9, , ");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("10.0.0.9".parse().unwrap()));
    }

    #[test]
    fn multiple_xff_header_lines_join_with_later_line_winning() {
        // A proxy appending a new header line must win over a client-supplied
        // earlier line.
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("1.2.3.4"));
        headers.append("x-forwarded-for", HeaderValue::from_static("192.168.1.50"));
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.168.1.50".parse().unwrap()));
    }

    #[test]
    fn multiple_forwarded_header_lines_join_with_later_line_winning() {
        let mut headers = HeaderMap::new();
        headers.insert("forwarded", HeaderValue::from_static("for=203.0.113.60"));
        headers.append("forwarded", HeaderValue::from_static("for=192.168.1.70"));
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.168.1.70".parse().unwrap()));
    }

    #[test]
    fn multiple_x_real_ip_header_lines_join_with_later_line_winning() {
        // A proxy appending a new X-Real-IP line must win over a
        // client-supplied earlier line.
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", HeaderValue::from_static("1.2.3.4"));
        headers.append("x-real-ip", HeaderValue::from_static("192.168.1.60"));
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.168.1.60".parse().unwrap()));
    }

    #[test]
    fn unparseable_forwarded_for_value_is_terminal() {
        let headers = headers("forwarded", "for=203.0.113.60, for=unknown");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("172.18.0.2".parse().unwrap()));
    }

    #[test]
    fn malformed_forwarded_element_left_of_valid_rightmost_hop_is_ignored() {
        // Parsing starts at the right, so a malformed client-supplied element
        // on the left must not terminate the walk.
        let headers = headers("forwarded", "for=unknown, for=203.0.113.60");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("203.0.113.60".parse().unwrap()));
    }

    #[test]
    fn unparseable_x_real_ip_falls_back_to_peer() {
        let headers = headers("x-real-ip", "not-an-ip");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("172.18.0.2".parse().unwrap()));
    }

    #[test]
    fn fully_malformed_xff_falls_back_to_peer() {
        let headers = headers("x-forwarded-for", "not-an-ip");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("172.18.0.2".parse().unwrap()));
    }

    #[test]
    fn x_real_ip_is_used_only_when_xff_is_absent() {
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", HeaderValue::from_static("192.168.1.60"));
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.168.1.60".parse().unwrap()));

        headers.insert("x-forwarded-for", HeaderValue::from_static("10.0.0.9"));
        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("10.0.0.9".parse().unwrap()));
    }

    #[test]
    fn forwarded_header_is_used_as_last_fallback() {
        let headers = headers("forwarded", "for=203.0.113.60;proto=https;by=203.0.113.43");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("203.0.113.60".parse().unwrap()));
    }

    #[test]
    fn forwarded_header_accepts_bracketed_ipv6_with_port() {
        let headers = headers("forwarded", "for=\"[2001:db8::1]:8080\"");
        let connect_info = peer("[fd00::2]:54321");
        let proxies = trusted("fc00::/7");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("2001:db8::1".parse().unwrap()));
    }

    #[test]
    fn forwarded_header_accepts_ipv4_with_port() {
        let headers = headers("forwarded", "for=192.0.2.60:8080");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("192.0.2.60".parse().unwrap()));
    }

    #[test]
    fn x_real_ip_from_untrusted_peer_is_ignored() {
        let headers = headers("x-real-ip", "192.168.1.60");
        let connect_info = peer("203.0.113.5:54321");
        let proxies = trusted("172.16.0.0/12");

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("203.0.113.5".parse().unwrap()));
    }

    #[test]
    fn empty_trusted_proxy_set_ignores_headers() {
        let headers = headers("x-forwarded-for", "192.168.1.50");
        let connect_info = peer("172.18.0.2:54321");
        let proxies = TrustedProxies::empty();

        let ip = extract_client_ip(&headers, Some(&connect_info), &proxies);
        assert_eq!(ip, Some("172.18.0.2".parse().unwrap()));
    }

    #[test]
    fn parse_accepts_comma_separated_bare_ips_and_cidrs() {
        let proxies = trusted(" 172.16.0.0/12 , 10.0.0.1,fc00::/7 ");
        assert_eq!(proxies.len(), 3);
        assert!(proxies.is_trusted("172.31.255.255".parse().unwrap()));
        assert!(proxies.is_trusted("10.0.0.1".parse().unwrap()));
        assert!(proxies.is_trusted("fd00::1".parse().unwrap()));
        assert!(!proxies.is_trusted("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn parse_rejects_invalid_entries() {
        let error = TrustedProxies::parse("172.16.0.0/33").expect_err("invalid CIDR must fail");
        assert!(error.contains("RUSTSHARE_TRUSTED_PROXY_CIDRS"));
    }

    #[test]
    fn parse_treats_blank_value_as_empty() {
        let proxies = TrustedProxies::parse("  ").expect("blank value is valid");
        assert!(proxies.is_empty());
        assert!(!proxies.is_trusted("127.0.0.1".parse().unwrap()));
    }
}
