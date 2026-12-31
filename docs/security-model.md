# RustShare Security Model

> **Status:** Pre-release; target-environment launch gates are not complete
> **Scope:** Backend, frontend, and deployment runtime  
> **Last updated:** 2026-12-30

---

## Security claims

The registry below tracks the security statements in this model, the deployment and configuration guides, and `SECURITY.md`. `verified` entries link to an automated test; other entries remain explicitly under hardening or assigned to deployment operators. Keep this table and [the registry](security/claims.toml) in sync.

<!-- security-claims:start -->
| ID | Claim | Status | Evidence |
| --- | --- | --- | --- |
| THREAT-UNAUTHORIZED-FILE-ACCESS | File access authorization controls | being-hardened | — |
| THREAT-CROSS-TENANT-DATA-ACCESS | Tenant isolation controls | being-hardened | — |
| THREAT-CREDENTIAL-STUFFING-BRUTE-FORCE | Credential attack controls | being-hardened | — |
| THREAT-SESSION-HIJACKING | Session security controls | being-hardened | — |
| THREAT-DATA-EXPOSURE-AT-REST | Sensitive data encryption controls | being-hardened | — |
| THREAT-SHARE-LINK-ABUSE | Public share controls | being-hardened | — |
| THREAT-CROSS-SITE-SCRIPTING-XSS | Cross-site scripting controls | being-hardened | — |
| THREAT-CROSS-SITE-REQUEST-FORGERY-CSRF | CSRF controls | being-hardened | — |
| THREAT-SQL-INJECTION | Database query safety controls | being-hardened | — |
| THREAT-WEBHOOK-SPOOFING-TAMPERING | Webhook signature controls | being-hardened | — |
| THREAT-INSECURE-SESSION-COOKIES | Session cookie defaults | being-hardened | — |
| THREAT-OBJECT-STORE-BLOB-CORRUPTION | Object integrity controls | being-hardened | — |
| LIMIT-COMPROMISED-HOST-OS | Host compromise limitation | being-hardened | — |
| LIMIT-NETWORK-INTERCEPTION-WITHOUT-TLS | TLS deployment responsibility | operator-responsibility | — |
| LIMIT-MALICIOUS-FILE-CONTENTS | Malware scanning scope | being-hardened | — |
| LIMIT-SOCIAL-ENGINEERING | Social engineering limitation | being-hardened | — |
| LIMIT-INSIDER-THREATS-FROM-ADMINS | Administrator access and audit limitation | being-hardened | — |
| AUTH-BROWSER-COOKIE | Browser session configuration | being-hardened | — |
| AUTH-SESSION-RECORDS | Persisted session fields | being-hardened | — |
| AUTH-SESSION-EXPIRY | Session expiry behavior | being-hardened | — |
| AUTH-SESSION-REFRESH | Refresh-token behavior | being-hardened | — |
| AUTH-SESSION-REVOCATION | Session revocation behavior | being-hardened | — |
| AUTH-CSRF-MUTATIONS | Cookie-authenticated mutation CSRF behavior | being-hardened | — |
| AUTH-BEARER-TOKENS | Bearer token behavior | being-hardened | — |
| AUTH-JWT-TOKEN-KINDS | JWT token-kind separation and validation | being-hardened | [backend/crates/auth/src/jwt/tests.rs::user_access_token_rejected_by_share_validator](../backend/crates/auth/src/jwt/tests.rs), [backend/server/tests/admin_user_read_auth.rs::wrong_jwt_kinds_are_rejected_by_both_http_endpoint_families](../backend/server/tests/admin_user_read_auth.rs) |
| AUTH-OIDC-FLOW | OIDC flow support | being-hardened | — |
| AUTH-OIDC-PROVIDER-VALIDATION | OIDC provider validation status | being-hardened | — |
| AUTHZ-PERMISSION-MODEL | Permission model levels | being-hardened | — |
| AUTHZ-ACL-CHECKS | ACL check behavior | being-hardened | — |
| AUTHZ-ADMIN-ROUTE-ENFORCEMENT | Admin route enforcement | being-hardened | — |
| TENANT-REPOSITORY-FILTERING | Repository tenant filtering | being-hardened | — |
| TENANT-ANONYMOUS-PUBLIC-ROUTES | Anonymous route tenant resolution | being-hardened | — |
| TENANT-SHARE-SESSION-JWT | Share session tenant claims | being-hardened | — |
| TENANT-RLS-DEFENSE | RLS deployment status | being-hardened | — |
| TENANT-PASSWORD-LOGIN | Password login tenant scope | being-hardened | — |
| TENANT-OBJECT-STORE | Object store integrity and download path | being-hardened | — |
| CRYPTO-ENCRYPTION-AT-REST | Encryption key and data scope | being-hardened | — |
| CRYPTO-KEY-STORAGE | Encryption key storage | being-hardened | — |
| CRYPTO-KEY-ROTATION | Encryption key rotation | being-hardened | — |
| CRYPTO-TLS-TERMINATION | TLS termination responsibility | operator-responsibility | — |
| CRYPTO-INTERNAL-NETWORK | Production transport startup policy | verified | [backend/server/src/config.rs::startup_config_checks_all_backend_transport_endpoints](../backend/server/src/config.rs), [backend/server/src/config/transport.rs::production_database_transport_checks_resolved_host_and_ssl_mode](../backend/server/src/config/transport.rs), [backend/server/src/config/transport.rs::production_http_transport_checks_endpoint_kind_and_host](../backend/server/src/config/transport.rs), [backend/server/src/config/transport.rs::internal_transport_opt_out_reports_only_the_actual_host](../backend/server/src/config/transport.rs) |
| SECRET-REQUIRED-SECRETS | Required secret configuration | operator-responsibility | — |
| SECRET-SECRET-HYGIENE | Secret generation and storage guidance | operator-responsibility | — |
| SECRET-ROTATION-IMPACT | Secret rotation impact | operator-responsibility | — |
| WEBHOOK-INCOMING-SIGNATURES | Incoming webhook signatures | being-hardened | — |
| WEBHOOK-OUTGOING-SIGNATURES | Outgoing webhook signatures | being-hardened | — |
| WEBHOOK-REGISTRATION | Webhook registration controls | being-hardened | — |
| WEBHOOK-SSRF-ADDRESS-VALIDATION | Webhook destination validation | being-hardened | — |
| WEBHOOK-DISPATCH-REVALIDATION | Webhook dispatch validation | being-hardened | — |
| WEBHOOK-REPLAY-PROTECTION | Webhook replay protection | being-hardened | — |
| NETWORK-COMPOSE-TOPOLOGY | Compose network exposure | operator-responsibility | — |
| NETWORK-NGINX-BOUNDARY | Nginx security boundary | operator-responsibility | — |
| UPLOAD-SIZE-LIMITS | Upload size limits | being-hardened | — |
| UPLOAD-CONTENT-TYPE | Uploaded content type handling | being-hardened | — |
| UPLOAD-FILENAME-SANITIZATION | Filename handling | being-hardened | — |
| UPLOAD-VIRUS-SCANNING | Virus scanning scope | being-hardened | — |
| UPLOAD-ANONYMOUS-UPLOADS | Anonymous upload controls | being-hardened | — |
| RATE-LIMITS | Rate limit configuration | being-hardened | — |
| RATE-CLIENT-IP-TRUST | Client IP trust boundary | verified | [backend/server/src/middleware/client_ip.rs::untrusted_peer_ignores_forwarded_headers](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::no_connect_info_never_trusts_forwarded_headers](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::trusted_proxy_chain_is_skipped](../backend/server/src/middleware/client_ip.rs) |
| RATE-OPERATOR-PROXY-CIDR | Trusted proxy configuration | operator-responsibility | — |
| AUDIT-TAXONOMY | Audit event coverage | being-hardened | — |
| AUDIT-APPEND-ONLY-STORAGE | Database-enforced append-only audit storage and self-auditing retention | being-hardened | [backend/tests/audit_append_only_test.rs::audit_rows_are_append_only_and_purge_is_self_audited](../backend/tests/audit_append_only_test.rs) |
| DEPLOY-TLS-TERMINATION | External TLS termination guidance | operator-responsibility | — |
| DEPLOY-SECRET-GENERATION | Production secret configuration | operator-responsibility | — |
| DEPLOY-SECRET-ROTATION | Production secret rotation guidance | operator-responsibility | — |
| DEPLOY-PORT-BINDING | Production port exposure | operator-responsibility | — |
| DEPLOY-COOKIE-SECURE | Production session cookie setting | being-hardened | — |
| DEPLOY-HEADERS | Response header configuration | being-hardened | — |
| CONFIG-AUTH | Authentication and encryption secret settings | operator-responsibility | — |
| CONFIG-PROXY | Trusted proxy configuration | verified | [backend/server/src/middleware/client_ip.rs::parse_accepts_comma_separated_bare_ips_and_cidrs](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::parse_rejects_invalid_entries](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::parse_rejects_ipv4_default_route](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::parse_rejects_ipv6_default_route](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::untrusted_peer_ignores_forwarded_headers](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::trusted_proxy_chain_is_skipped](../backend/server/src/middleware/client_ip.rs) |
| CONFIG-RATE | Rate limiting configuration | being-hardened | — |
| CONFIG-WARNINGS | Security-sensitive configuration warnings | operator-responsibility | — |
| POLICY-SUPPORTED | Supported-version policy | being-hardened | — |
| POLICY-REPORTING | Vulnerability reporting channel and response timeline | being-hardened | — |
| SEC-MODEL-COOKIE-CONFIG | Cookie secure-setting parser honors configured values | verified | [backend/server/src/web_session.rs::session_cookie_secure_env_var_precedence_and_fallback](../backend/server/src/web_session.rs), [backend/server/src/web_session.rs::session_cookie_secure_truthy_values](../backend/server/src/web_session.rs) |
| SEC-MODEL-TENANT | Tenant-scoped public share lookups | verified | [backend/crates/core/src/services/share_service.rs::test_public_share_info_with_mismatched_tenant_fails](../backend/crates/core/src/services/share_service.rs), [backend/crates/core/src/services/share_service.rs::test_get_public_share_info_matching_tenant_succeeds](../backend/crates/core/src/services/share_service.rs) |
| SEC-MODEL-RATE-LIMIT | Rate limiting uses the configured client IP trust boundary | verified | [backend/server/src/middleware/client_ip.rs::untrusted_peer_ignores_forwarded_headers](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::no_connect_info_never_trusts_forwarded_headers](../backend/server/src/middleware/client_ip.rs), [backend/server/src/middleware/client_ip.rs::trusted_proxy_chain_is_skipped](../backend/server/src/middleware/client_ip.rs) |
| POLICY-CONFIG | Security-related operator configuration guidance | operator-responsibility | — |
| POLICY-SCOPE | Security report scope | being-hardened | — |
| AUTHZ-LEVEL-OWNER | Owner access | being-hardened | — |
| AUTHZ-LEVEL-INTERNAL-SHARE | Internal share access | being-hardened | — |
| AUTHZ-LEVEL-GROUP-SHARE | Group share access | being-hardened | — |
| AUTHZ-LEVEL-PUBLIC-LINK | Public link access | being-hardened | — |
| AUDIT-SECURITY-LOGIN | Login audit record | being-hardened | — |
| AUDIT-SECURITY-LOGOUT | Logout audit record | being-hardened | — |
| AUDIT-SECURITY-FAILED-AUTH | Failed authentication audit record | being-hardened | — |
| AUDIT-SECURITY-PERMISSION-DENIED | Permission denial audit record | being-hardened | — |
| AUDIT-SECURITY-PASSWORD-CHANGED | Password change audit record | being-hardened | — |
| AUDIT-SECURITY-SESSION-REVOKED | Session revocation audit record | being-hardened | — |
| AUDIT-SECURITY-USER-DISABLED | User disable audit record | being-hardened | — |
| AUDIT-FILE-UPLOAD | File upload audit record | being-hardened | — |
| AUDIT-FILE-DOWNLOAD | File download audit record | being-hardened | — |
| DESKTOP-SERVER-URL-TRANSPORT | Desktop server URL transport requirements | verified | [crates/sync-engine/src/server_url.rs::validates_server_urls](../crates/sync-engine/src/server_url.rs), [apps/desktop/src/main.rs::cli_rejects_plaintext_remote_server_without_opt_in](../apps/desktop/src/main.rs), [crates/sync-engine/src/client.rs::api_client_does_not_follow_any_redirect](../crates/sync-engine/src/client.rs), [apps/desktop/src/api/auth.rs::pairing_client_does_not_follow_any_redirect](../apps/desktop/src/api/auth.rs) |
| AUDIT-FILE-REPLACE | File replacement audit record | being-hardened | — |
| AUDIT-FILE-RENAME | File rename audit record | being-hardened | — |
| AUDIT-FILE-MOVE | File move audit record | being-hardened | — |
| AUDIT-FILE-DELETE | File deletion audit record | being-hardened | — |
| AUDIT-FILE-RESTORE | File restore audit record | being-hardened | — |
| AUDIT-SHARE-CREATED | Share creation audit record | being-hardened | — |
| AUDIT-SHARE-REVOKED | Share revocation audit record | being-hardened | — |
| AUDIT-SHARE-PUBLIC-ACCESS | Allowed public link access audit record | being-hardened | — |
| AUDIT-SHARE-PERMISSION-CHANGED | Share permission change audit record | being-hardened | — |
| AUDIT-ADMIN-USER-CREATED | Administrator user creation audit record | being-hardened | — |
| AUDIT-ADMIN-USER-DISABLED | Administrator user disable audit record | being-hardened | — |
| AUDIT-ADMIN-CONFIG-UPDATED | Administrator configuration update audit record | being-hardened | — |
| AUDIT-LOGGED-AUTH | Authentication audit destinations | being-hardened | — |
| AUDIT-LOGGED-PASSWORD | Password change audit destination | being-hardened | — |
| AUDIT-LOGGED-SESSION | Session revocation audit destination | being-hardened | — |
| AUDIT-LOGGED-ADMIN | Administrator action audit destinations | being-hardened | — |
| AUDIT-LOGGED-FILE | File operation audit destination | being-hardened | — |
| AUDIT-LOGGED-SHARE | Share operation audit destination | being-hardened | — |
| AUDIT-LOGGED-PUBLIC | Public share access audit destination | being-hardened | — |
| AUDIT-LOGGED-DENIED | Denied public share access status | being-hardened | — |
| AUDIT-LOGGED-REPLICATION | Replication failure audit destination | being-hardened | — |
<!-- security-claims:end -->

## 1. Threat Model

### What RustShare Protects Against

| Threat | Mitigation |
|--------|------------|
| Unauthorized file access | Control area tracked in the claims registry. |
| Cross-tenant data access | Control area tracked in the claims registry. |
| Credential stuffing / brute force | Control area tracked in the claims registry. |
| Session hijacking | Control area tracked in the claims registry. |
| Data exposure at rest | Control area tracked in the claims registry. |
| Share-link abuse | Control area tracked in the claims registry. |
| Cross-site scripting (XSS) | Control area tracked in the claims registry. |
| Cross-site request forgery (CSRF) | Control area tracked in the claims registry. |
| SQL injection | Control area tracked in the claims registry. |
| Webhook spoofing / tampering | Control area tracked in the claims registry. |
| Insecure session cookies | Control area tracked in the claims registry. |
| Object-store blob corruption | Control area tracked in the claims registry. |

### What RustShare Does NOT Protect Against

| Limitation | Notes |
|------------|-------|
| Compromised host OS | Scope tracked in the claims registry. |
| Network interception without TLS | TLS configuration is an operator responsibility; see [deployment guidance](DEPLOYMENT.md#required-external-tls-termination). |
| Malicious file contents | Scope tracked in the claims registry. |
| Social engineering | Scope tracked in the claims registry. |
| Insider threats from admins | Scope tracked in the claims registry. |

> External security assessment status is described in [production readiness](PRODUCTION_READINESS.md).

---

## 2. Authentication

### Browser Sessions (Primary)

Session mechanisms, settings, and route behavior are tracked individually in the claims registry. Consult each status before treating a control as verified.

### Bearer Tokens (API / Mobile / Desktop)

User access JWTs and public-share session JWTs use separate claim types, audiences, JOSE `typ` values, and HS256 keys derived from `JWT_SECRET` with HKDF-SHA256. `RUSTSHARE_JWT_ACTIVE_KID` selects the signing key ID; `RUSTSHARE_JWT_ACCEPTED_KIDS` keeps verification-only IDs available during rotation. Every typed decode pins HS256 and validates issuer, kind-specific audience, expiry, issue time, and lifetime. The server is the only JWT verifier in the current architecture, so HS256 is retained; EdDSA can be reconsidered if a non-server verifier is introduced.

Pre-kind user JWTs are accepted only until a persisted cutoff. By default, the database records the time of the first successful server initialization after the migration and the configured user-token lifetime. Applying migrations before rollout does not start the compatibility window. Restarts and lifetime increases or override removal cannot extend the cutoff; lowering the configured lifetime may shorten it. `RUSTSHARE_JWT_ACCEPT_LEGACY_UNTIL` is an explicit RFC3339 override, and a shorter override is persisted. Legacy share-session JWTs are not accepted; share users can reopen the link and re-enter its password. Successful legacy acceptance increments `jwt_legacy_user_acceptances_total` without labels or token content.

Changing a key ID with the same root secret supports a controlled key rollover: keep the old ID in the accepted list until its tokens expire. Changing `JWT_SECRET` invalidates tokens signed under the old root. Rolling back to a server version before typed token support invalidates tokens issued by the new version.

Bearer-token behavior and client flows are tracked in the claims registry; unverified entries remain under hardening.

The desktop client and sync engine validate server URLs and require HTTPS for remote servers; loopback HTTP is allowed for development, and non-loopback HTTP requires the explicit `--allow-insecure-http` flag with a warning.

### OIDC Integration

OIDC behavior and configuration are tracked in the claims registry; unverified entries remain under hardening. See [production readiness](PRODUCTION_READINESS.md) for deployment context.

---

## 3. Authorization

### Permission Model

Permission model details are tracked in the claims registry; unverified entries remain under hardening.

| Level | Status |
|-------|--------|
| Owner | Tracked in the claims registry. |
| Internal share | Tracked in the claims registry. |
| Group share | Tracked in the claims registry. |
| Public link | Tracked in the claims registry. |

### ACL Checks

Authorization behavior is tracked in the claims registry; unverified entries remain under hardening.

### Admin Route Enforcement

Admin route enforcement is tracked in the claims registry; unverified entries remain under hardening.

---

## 4. Multi-Tenant Isolation

### Active Control: Repository-Level Filtering

Tenant isolation controls and their evidence status are tracked in the claims registry. Details without linked verification are under hardening.

### Anonymous Public Routes

Tenant resolution for anonymous routes is tracked in the claims registry; unverified entries remain under hardening.

### Share-Session JWT

Share-session tenant handling is tracked in the claims registry; unverified entries remain under hardening.

### RLS Defense-in-Depth

- PostgreSQL row-level security is not part of the current deployment control set. Any future RLS design will be documented after its request and connection handling are verified.

### Password Login Tenant Scoping

Password login tenant handling is tracked in the claims registry; unverified entries remain under hardening.

### Object-Store Integrity

Object-store integrity and download behavior are tracked in the claims registry; unverified entries remain under hardening.

---

## 5. Encryption

### Data at Rest

Encryption scope, key handling, and rotation are tracked in the claims registry. Follow the [deployment secret guidance](DEPLOYMENT.md#required-production-secrets) when configuring keys.

### Data in Transit

TLS termination is an operator responsibility. See the [deployment TLS guidance](DEPLOYMENT.md#required-external-tls-termination).

Production startup requires HTTPS for browser presigned URLs and verifies the configured transport requirements for external PostgreSQL, object-store and Memory worker connections. Operators select the trusted CAs and keep plaintext internal hops on a private network. The explicit internal opt-out emits a startup warning with endpoint hosts and keeps the HTTPS requirement for presigned URLs. See [verified internal transport](DEPLOYMENT.md#verified-internal-transport).

Outbound IMAP and SMTP connections verify certificate chains and hostnames by default. Invalid-certificate acceptance requires both `RUSTSHARE_ALLOW_INTERNAL_MAIL_SERVERS=true` and an explicit truthy `RUSTSHARE_MAIL_TLS_ACCEPT_INVALID_CERTS` value, and applies only when every resolved address is internal/private.

---

## 6. Secrets Management

### Required Secrets

The Compose quickstart uses `info` logging and skips demo viewer creation
when its password is empty. Pre-flight leaves that password unset. Check
existing `.env` overrides and remove any existing demo accounts separately.

See the [deployment secret guidance](DEPLOYMENT.md#required-production-secrets) for operator configuration. Secret-related claims are tracked in the registry.

### Secret Hygiene

Production startup applies a shared validator to configured machine credentials before the server opens listeners or connects to dependencies. It enforces token length, placeholder and entropy screening, prevents reuse, and checks the encryption key's decoded length and uniform-byte condition. Errors list variable names only. `scripts/pre-flight.sh` uses the matching policy, validates the alpha Compose Buzz service and relay key aliases, and rejects drift in the Rust placeholder and token inventories. Reuse is limited to the documented `BUZZ_SERVICE_SK` / `RUSTSHARE_CHAT_BRIDGE_SECRET_KEY` alias and the `AWS_SECRET_ACCESS_KEY` / `RUSTFS_ROOT_PASSWORD` compatibility pair. Human account passwords and database URI parsing use separate policies.

### Rotation Impact Summary

Rotation behavior is tracked in the claims registry. Coordinate credential changes with the corresponding service operators.

---

## 7. Webhook Security

### Incoming Webhooks

Incoming webhook validation is tracked in the claims registry; unverified entries remain under hardening.

### Outgoing Webhooks

Outgoing webhook behavior is tracked in the claims registry; configure production webhook destinations according to deployment policy.

### Webhook Registration and SSRF Hardening

Webhook registration and destination handling are tracked in the claims registry; unverified entries remain under hardening.

### Replay Protection

Webhook replay handling is tracked in the claims registry; unverified entries remain under hardening.

---

## 8. Network Security

### Default Docker Compose Topology

```text
┌─────────────────────────────────────────┐
│           Docker Network                │
│  ┌────────┐  ┌────────┐  ┌─────────┐  │
│  │  Nginx │──│ Backend│──│PostgreSQL│  │
│  └────────┘  └───┬────┘  └─────────┘  │
│                  │                     │
│              ┌───┴───┐                 │
│              │ RustFS│                 │
│              └───────┘                 │
└─────────────────────────────────────────┘
```

- Host-published ports depend on the selected Compose files. The default development configuration publishes PostgreSQL and RustFS ports; the production override binds service ports to loopback. Review the [deployment port-binding guidance](DEPLOYMENT.md#internal-port-binding) for the topology in use.
- Keep the backend behind the configured reverse proxy and limit public exposure to the intended ingress.

### Nginx as Security Boundary

The included `docker/nginx.conf` sets:

- `Referrer-Policy: no-referrer`
- `client_max_body_size 0` (size limits enforced by the backend, not Nginx)
- WebSocket upgrade headers for `/api/` routes

The backend supplies CSP, frame restrictions, MIME sniffing protection and HSTS for HTTPS public origins. Verify the [browser headers](DEPLOYMENT.md#security-headers) at the ingress.

---

## 9. File Upload Security

| Control | Implementation |
|---------|----------------|
| Size limits | `MAX_UPLOAD_SIZE_MB` (default: 5000 MB); public uploads limited to `MAX_PUBLIC_UPLOAD_SIZE` (100 MB); resumable chunk uploads limited to `MAX_CHUNK_SIZE` (100 MB). |
| Content-Type | Stored on upload but not strictly validated against file magic bytes. |
| Filename sanitization | Path traversal prevention; filenames normalized before storage. `Content-Disposition` parameters strip control characters, backslashes, and quotes. |
| Virus scanning | **Out of scope.** Integrate ClamAV or a cloud scanning API via a post-upload hook if required. |
| Anonymous uploads | Allowed only via upload-only folder share links; attribution is tracked via share session IDs. |

---

## 10. Rate Limiting

Rate limiting is applied per IP address and can be backed by Redis (distributed) or in-memory (single-node).

**Client IP trust boundary:** the backend uses the immediate TCP peer address by default. Forwarded headers (`X-Forwarded-For`, `X-Real-IP`, `Forwarded`) are honored only when that peer belongs to `RUSTSHARE_TRUSTED_PROXY_CIDRS`; the resolver walks the forwarded chain right-to-left, skips trusted proxy hops, and treats the first non-trusted hop as the client. That hop may be a private/loopback LAN address. A request without a known peer never trusts forwarded headers.

Configure trusted proxy networks as described in [deployment guidance](DEPLOYMENT.md#required-external-tls-termination).

Trust only the actual proxy networks. Determine proxy source addresses from the
deployment topology, set `RUSTSHARE_TRUSTED_PROXY_CIDRS` to those networks, and
verify the deployed forwarding chain. See the [deployment guidance](DEPLOYMENT.md#required-external-tls-termination).

| Route Category | Default Limit | Purpose |
|----------------|---------------|---------|
| Auth login | 10 / minute | Brute-force protection |
| OIDC login | 30 / minute | SSO abuse protection |
| Share session creation | 5 / minute | Slow down token scanning |
| Share info / download | 30 / minute | Prevent hot-link abuse |
| Share upload | 20 / minute | Limit anonymous upload spam |
| Authenticated share admin | 120 / minute | Normal user sharing operations |

Configuration is via environment variables prefixed with `RUSTSHARE_RATE_LIMIT_`.

---

## 11. Audit Logging

### Audit Taxonomy

Audit event categories and related behavior are tracked in the claims registry. Entries without linked verification remain under hardening.

#### Security Events

Stored in `user_security_events`.

| Event | Event Type | Actor | Detail |
|-------|------------|-------|--------|
| Login | `login` | User ID | IP, user-agent, session ID |
| Logout | `logout` | User ID | Session ID |
| Failed authentication | `login_failed` | User ID (or `NULL`) | IP, user-agent, reason |
| Permission denied | `permission_denied` | User ID | Resource type, resource ID, action attempted |
| Password changed | `password_changed` | User ID | IP, user-agent |
| Session revoked | `session_revoked` | User ID | IP, user-agent, session metadata |
| User disabled | `user.disabled` | Admin ID | Reason |

#### File Events

Stored in the `events` table (event-sourced aggregate log) with `aggregate_type = 'file'`.

| Event | Event Type | Aggregate | Durable Payload |
|-------|------------|-----------|-----------------|
| Upload | `FileUploaded` | File ID | Name, path, size, hash, owner, actor info |
| Download | *(via share_access_log for public links)* | File/Share ID | IP, user-agent, session |
| Replace / new version | `FileModified` | File ID | Old/new version, old/new hash, size delta |
| Rename | `FileRenamed` | File ID | Old/new name, old/new path |
| Move | `FileMoved` | File ID | Old/new parent folder, old/new path |
| Delete | `FileDeleted` | File ID | File name, folder ID |
| Restore | `FileRestored` | File ID | Restored-from version, hash, size |

#### Share Events

Stored in both the `events` table (event-sourced) and `share_access_log` (projection).

| Event | Event Type | Destination | Durable Payload |
|-------|------------|-------------|-----------------|
| Share created | `ShareCreated` | `events` | Share ID, file/folder ID, token, permissions, expiry |
| Share revoked | `ShareRevoked` | `events` | Share ID, file/folder ID, revoked-by user |
| Public link accessed (allowed) | `download` / `upload` / `browse` | `share_access_log` | IP, user-agent, actor type, session ID, success=true |
| Share permission changed | `SharePermissionChanged` | `events` | Old/new permissions, changed-by user |

#### Admin Actions

Stored in `admin_actions`.

| Event | Event Type | Actor | Target | Detail |
|-------|------------|-------|--------|--------|
| User created | `user.created` | Admin ID | User ID | Created-by, initial quota |
| User disabled | `user.disabled` | Admin ID | User ID | Reason |
| Config updated | `config.*` | Admin ID | Tenant/system | Changed keys, old/new values |

### What Is Logged

| Action | Destination |
|--------|-------------|
| Login / logout / failed auth | `user_security_events` table |
| Password changes | `user_security_events` table |
| Session revocation | `user_security_events` table |
| User disabled / password changed by admin | `user_security_events` + `admin_actions` tables |
| File uploaded / modified / renamed / moved / deleted / restored | `events` table (aggregate log) |
| Share created / revoked / permission changed | `events` table + `share_access_log` |
| Public share accessed / downloaded / uploaded (allowed) | `share_access_log` (with IP, user-agent, actor type) |
| Public share access denied | Coverage is being hardened; see the claims registry. |
| Replication failures | `replication_attempts` table + application logs |

### Log Locations

- **Application logs:** Container stdout/stderr, captured by Docker logging driver.
- **Nginx logs:** `/var/log/nginx/access.log` and `error.log` inside the Nginx container.
- **PostgreSQL logs:** Container stdout or configured log file.
- **RustFS logs:** Container stdout and `/logs` volume.
- **Audit tables:** `events`, `user_security_events`, `share_access_log`, `admin_actions` — all in PostgreSQL.

> **Note:** Centralized log aggregation (e.g., Loki, ELK, CloudWatch) is not included in the default deployment. Operators should configure this according to their monitoring stack.

The database guards `admin_actions`, `user_security_events`, `share_access_log`, and `events` against application-session updates, deletes, and truncation. Retention uses the `audit_maintenance.purge_audit_before` security-definer function, which enforces a 30-day minimum and writes an `audit.retention_purge` admin action in the same transaction before deleting older rows. Production startup fails if any append-only guard trigger is missing or disabled. Audit records keep their historical actor, user, and share identifiers when those referenced records are deleted.

This protection covers ordinary application SQL sessions. A database owner or superuser can alter the schema and remove triggers; deployments should move the application to a non-owner runtime role as part of the role separation work tracked by #801. This release does not provide external anchoring or hash-chain verification.

---

## 12. Vulnerability Reporting

Vulnerability reporting channels and response commitments are being finalized. See [SECURITY.md](../SECURITY.md) for the current policy status.

---

## 13. Security Checklist (Pre-Deployment)

Use this checklist before exposing RustShare to the internet.

- [ ] Run `./scripts/pre-flight.sh` to generate strong secrets.
- [ ] Change **all** default passwords and keys (`JWT_SECRET`, `RUSTSHARE_SECRET_ENCRYPTION_KEY`, PostgreSQL, RustFS, S3 credentials).
- [ ] Configure TLS termination at Nginx or a load balancer.
- [ ] Remove or firewall direct access to PostgreSQL (`5432`) and RustFS (`9000/9001`).
- [ ] Disable `PASSWORD_LOGIN_ENABLED` if you intend to use OIDC exclusively.
- [ ] Configure OIDC with a production identity provider and test the full flow.
- [ ] Disable dev-only overrides (`RUSTSHARE_ALLOW_HTTP_WEBHOOKS`, `localfs` metadata backend).
- [ ] Verify rate-limiting behavior under load.
- [ ] Run `./scripts/backup-stack.sh` and confirm the bundle is restorable.
- [ ] Verify CSP and HTTPS HSTS at the public edge.
- [ ] Enable automated dependency updates (Dependabot is already configured).
- [ ] Set up log aggregation and alerting for auth failures and replication errors.
- [ ] Document your secret rotation procedure and store `.env` in a secrets manager.

---

## See Also

- [SECURITY.md](../SECURITY.md)
- [Production Readiness](PRODUCTION_READINESS.md)
- [Deployment Guide](DEPLOYMENT.md)
- [Security Incident Runbook](runbooks/security-incident.md)
- [Backup/Restore Runbook](runbooks/backup-restore.md)
- [Troubleshooting](troubleshooting.md)
