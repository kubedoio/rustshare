# RustShare Configuration Reference

Complete environment variable reference for operators deploying or self-hosting RustShare.

---

## Required Variables

These variables must be set before the application will start. Run `scripts/pre-flight.sh` to generate missing quickstart credentials. Production startup rejects weak, placeholder, malformed, or reused configured machine secrets without printing their values. Pre-flight preserves invalid nonempty credentials and reports their variable names, so replace those values deliberately and rerun it.

| Variable | Description | Example | Required? |
|----------|-------------|---------|-----------|
| `POSTGRES_PASSWORD` | PostgreSQL password | `openssl rand -hex 24` | **Yes** |
| `DATABASE_URL` | PostgreSQL connection string | `postgres://rustshare:password@postgres:5432/rustshare` | **Yes** |
| `JWT_SECRET` | Signing key for JWT tokens | `openssl rand -base64 32` | **Yes** |
| `RUSTSHARE_SECRET_ENCRYPTION_KEY` | Encryption key for sensitive data at rest | `openssl rand -base64 32` | **Yes** |
| `AWS_ACCESS_KEY_ID` | AWS/S3 access key (used by backend SDK) | Same as `RUSTFS_ROOT_USER` | **Yes** |
| `AWS_SECRET_ACCESS_KEY` | AWS/S3 secret key (used by backend SDK) | Same as `RUSTFS_ROOT_PASSWORD` | **Yes** |
| `VITE_API_URL` | Backend API URL (browser perspective) | `http://localhost/api` | **Yes** |
| `VITE_WS_URL` | WebSocket URL for real-time sync | `ws://localhost/api` | **Yes** |

---

## Database

| Variable | Description | Default | Required? |
|----------|-------------|---------|-----------|
| `POSTGRES_PASSWORD` | PostgreSQL password. Must be strong; used by both the postgres service and `DATABASE_URL`. | — | **Yes** |
| `DATABASE_URL` | Full PostgreSQL connection string for the backend and its migrations. Pre-flight constructs it if empty. | — | **Yes** |
| `MEMORY_DATABASE_URL` | PostgreSQL connection string for the external Memory worker. | — | Worker only |
| `RUSTSHARE_DATABASE_SSL_ROOT_CERT` | Path to a PEM CA bundle for the backend, migrations and worker. | System roots | Optional |

Use `sslmode=verify-full` for external PostgreSQL hosts. It verifies both the certificate chain and the hostname. Production also accepts `sslmode=verify-ca`, which verifies the chain alone. Set `RUSTSHARE_DATABASE_SSL_ROOT_CERT` to add a managed or private CA and mount the bundle read-only in each connecting service.

---

## Object Storage

RustShare supports any S3-compatible store (RustFS, AWS S3, etc.).

| Variable | Description | Default | Required? |
|----------|-------------|---------|-----------|
| `AWS_ACCESS_KEY_ID` | AWS SDK access key. Typically set to the same value as `RUSTFS_ROOT_USER`. | — | **Yes** |
| `AWS_SECRET_ACCESS_KEY` | AWS SDK secret key. Typically set to the same value as `RUSTFS_ROOT_PASSWORD`. | — | **Yes** |
| `AWS_SESSION_TOKEN` | Optional AWS temporary credential session token. | — | Optional |

**Docker-internal variables:**

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTFS_ENDPOINT` | Internal Docker endpoint for RustFS | `http://rustfs:9000` |
| `RUSTFS_PUBLIC_ENDPOINT` | Presigned URL endpoint reachable by clients. Use HTTPS in production. | `http://localhost:9000` in quickstart, otherwise `RUSTFS_ENDPOINT` if unset |
| `RUSTFS_CA_BUNDLE` | Path to a PEM CA bundle added to system roots for both server-side S3 clients. | System roots |
| `RUSTFS_REGION` | RustFS region | `us-east-1` |
| `RUSTFS_BUCKET` | RustFS bucket | `rustshare-files` |
| `RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET` | Create the bucket at backend startup when missing. Keep disabled in production; Docker Compose defaults it to `true` for local bootstrap. | `false` |
| `RUSTFS_ACCESS_KEY` | RustFS access key (Docker alias) | — |
| `RUSTFS_SECRET_KEY` | RustFS secret key (Docker alias) | — |

---

## Internal transport

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTSHARE_INTERNAL_PLAINTEXT_HOSTS` | Comma-separated exact internal hosts that may use plaintext for PostgreSQL, the server-side S3 endpoint and the Files API. An empty value permits only loopback and local PostgreSQL sockets. | `postgres,rustfs,backend` |
| `RUSTSHARE_ALLOW_INSECURE_INTERNAL_TRANSPORT` | Set to `true` for a temporary exception for service connections, including unlisted hosts. Public S3 still requires HTTPS in production. Startup warns with endpoint variable names and hosts. | `false` |
| `RUSTSHARE_LOCAL_DEVELOPMENT` | Allows loopback HTTP presigned URLs for a loopback application public origin. Base Compose enables this for quickstart and the production overlay forces it off. | `false` outside local Compose |
| `RUSTSHARE_API_BASE_URL` | Files API origin for the external Memory worker. In Compose, set it with `MEMORY_WORKER_API_ORIGIN`. | `http://backend:8080` in Compose |
| `RUSTSHARE_API_CA_BUNDLE` | Path to a PEM CA bundle added to the worker Files API client's trust store. | Standard roots |
| `RUSTSHARE_API_CLIENT_CERT` | Path to the worker's PEM client certificate chain. Requires HTTPS and the matching key. | Unset |
| `RUSTSHARE_API_CLIENT_KEY` | Path to the worker's unencrypted PEM private key. Set with the certificate. | Unset |

Mount configured PEM files read-only and make them readable by the corresponding
service account. A configured bundle that cannot be read or parsed fails
startup. See [verified internal transport](DEPLOYMENT.md#verified-internal-transport).

---

## Authentication & Security

Security claims about runtime settings are tracked in the [security claims registry](security/claims.toml).

| Variable | Description | Default | Required? |
|----------|-------------|---------|-----------|
| `JWT_SECRET` | Secret key used to sign and verify JWT tokens. **Must be changed from any default.** | — | **Yes** |
| `RUSTSHARE_SECRET_ENCRYPTION_KEY` | AES-256-GCM key for encrypting secrets at rest (API keys, passwords). **Must be strong.** | — | **Yes** |
| `JWT_EXPIRY_HOURS` | JWT token lifetime in hours. | `24` | No |
| `PASSWORD_LOGIN_ENABLED` | Enable username/password login. Set to `false` to force OIDC-only. | `true` | No |

**Session / cookie configuration:**

| Variable | Description | Default |
|----------|-------------|---------|
| `SESSION_TTL_SECONDS` | Session time-to-live in seconds. | — |
| `SESSION_USE_REVOCATION_CACHE` | Enable in-memory session revocation cache. | — |
| `SESSION_COOKIE_SECURE` | Set `Secure` flag on session cookies. | — |
| `SESSION_COOKIE_NAME` | Name of the session cookie. | — |
| `SESSION_COOKIE_SAME_SITE` | `SameSite` policy for session cookies (`Strict`, `Lax`, `None`). | — |

---

## Server

Forwarded-header trust is restricted to configured proxy networks; see the [security model](security-model.md#rate-limiting).

| Variable | Description | Default | Required? |
|----------|-------------|---------|-----------|
| `SERVER_HOST` | Interface to bind. Use `0.0.0.0` for all interfaces; `127.0.0.1` for localhost only. | `0.0.0.0` | No |
| `SERVER_PORT` | HTTP server port. | `8080` | No |
| `FRONTEND_DIST_DIR` | Path to the compiled frontend SPA for static serving. | `/app/frontend-build` | No |
| `RUSTSHARE_PUBLIC_URL` | Public base URL of the server (share links, device auth, OAuth redirect URIs). Must be absolute; release builds reject the development default and require `https` for non-loopback hosts. | `http://localhost:5173` | Yes for external calendar/webhook features |
| `RUSTSHARE_TRUSTED_PROXY_CIDRS` | Comma-separated IPv4/IPv6 CIDRs of reverse proxies whose `X-Forwarded-For`, `X-Real-IP`, and `Forwarded` headers are trusted. Empty trusts no proxy and ignores all forwarded headers. Forwarded headers are only honored when the immediate TCP peer is in this set; the rightmost non-trusted hop is treated as the client and may be a private/loopback LAN address. Invalid entries fail startup, and default routes (`/0`) are rejected because they would trust every peer. Trust only actual proxies: every host in the set can assert arbitrary client IPs. | empty (Compose sets `172.16.0.0/12`) | No, but required for correct client IPs behind a proxy |
| `BROADCAST_CAPACITY` | Internal WebSocket event broadcast channel capacity. | — | No |

---

## Organizations / Tenancy

| Variable | Description | Default | Required? |
|----------|-------------|---------|-----------|
| `RUSTSHARE_DEFAULT_TENANT_ID` | UUID of the deployment's default organization. Principal-creating paths (admin user/group creation, seed, OIDC binding) resolve it explicitly and bind it on the INSERT; the column default is never the source of a new row. Unset or unparsable resolves to the nil UUID, which *is* the default organization of a fresh single-organization deployment (ADR-0040 D4, ADR-0043). The resolved state is logged at startup as `set to <uuid>` / `unset` / `unparsable`. | nil UUID | No |

---

## Rate Limiting

Rate-limit settings are listed below. Behavior details are tracked in the security claims registry; unverified entries remain under hardening.

For reverse-proxy deployments, configure `RUSTSHARE_TRUSTED_PROXY_CIDRS` with
the actual proxy network and verify the deployed topology. See the [deployment
guidance](DEPLOYMENT.md#required-external-tls-termination).

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTSHARE_RATE_LIMIT_AUTH_LOGIN_PER_MINUTE` | Password login attempts | `10` |
| `RUSTSHARE_RATE_LIMIT_OIDC_LOGIN_PER_MINUTE` | OIDC login attempts | `30` |
| `RUSTSHARE_RATE_LIMIT_SHARE_SESSION_PER_MINUTE` | Public share session creation (brute-force protection) | `5` |
| `RUSTSHARE_RATE_LIMIT_SHARE_INFO_PER_MINUTE` | Public share metadata / folder listing | `30` |
| `RUSTSHARE_RATE_LIMIT_SHARE_DOWNLOAD_PER_MINUTE` | Anonymous downloads from public links | `30` |
| `RUSTSHARE_RATE_LIMIT_SHARE_UPLOAD_PER_MINUTE` | Anonymous uploads to public folder links | `20` |
| `RUSTSHARE_RATE_LIMIT_AUTHENTICATED_SHARE_ADMIN_PER_MINUTE` | Authenticated share management (create/update/delete) | `120` |
| `RUSTSHARE_RATE_LIMIT_AI_QUERY_PER_MINUTE` | AI search / summarize / ask endpoints | `30` |

**Legacy variables** (recognized but not actively used by current backend):

| Variable | Description | Default |
|----------|-------------|---------|
| `RATE_LIMIT_REQUESTS_PER_MINUTE` | Legacy global rate limit placeholder | `60` |
| `RATE_LIMIT_BURST` | Legacy burst capacity placeholder | `100` |

---

## Quotas

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTSHARE_DEFAULT_STORAGE_QUOTA_BYTES` | Default per-user storage quota in bytes. | `10737418240` (10 GB) |
| `DEFAULT_USER_QUOTA_GB` | Legacy quota in GB (recognized but prefer bytes). | `10` |
| `MAX_UPLOAD_SIZE_MB` | Maximum single-file upload size in MB. | `5000` |

---

## Frontend / CORS

| Variable | Description | Example | Required? |
|----------|-------------|---------|-----------|
| `VITE_API_URL` | Backend API base URL from the browser's perspective. | `http://localhost/api` | **Yes** |
| `VITE_WS_URL` | WebSocket endpoint URL from the browser's perspective. | `ws://localhost/api` | **Yes** |

---

## Mail TLS

Mail IMAP and SMTP connections verify certificate chains and hostnames by default. To use invalid or hostname-mismatched certificates on a self-hosted mail server, an operator must set both `RUSTSHARE_ALLOW_INTERNAL_MAIL_SERVERS=true` and `RUSTSHARE_MAIL_TLS_ACCEPT_INVALID_CERTS` to `true`, `1`, `yes`, or `on` (case-insensitive). Relaxed verification applies only when every resolved address is internal/private; public or mixed DNS results always keep verification enabled. Prefer configuring a trusted private CA when available.

## Mail Import Worker

These settings control asynchronous processing for user-selected IMAP imports.

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTSHARE_MAIL_IMPORT_WORKER_ENABLED` | Enable the background mail import worker. | `true` |
| `RUSTSHARE_MAIL_IMPORT_WORKER_POLL_SECS` | Seconds between checks for queued imports. | `10` |
| `RUSTSHARE_MAIL_IMPORT_WORKER_MAX_CONCURRENT` | Maximum import jobs processed concurrently. | `2` |
| `RUSTSHARE_MAIL_IMPORT_WORKER_STALE_SECS` | Seconds before a stuck running import can be reclaimed. | `300` |

---

## Admin & Demo

| Variable | Description | Default | Required? |
|----------|-------------|---------|-----------|
| `RUSTSHARE_ADMIN_USERNAME` | Default admin username created on first boot. | `admin` | No |
| `RUSTSHARE_ADMIN_EMAIL` | Default admin email created on first boot. | `admin@localhost` | No |
| `RUSTSHARE_ADMIN_PASSWORD` | Initial admin password. If empty, the backend writes a generated password to its secure bootstrap file on first boot. | — | No |
| `RUSTSHARE_DEMO_VIEWER_USERNAME` | Demo viewer account username. | `viewer` | No |
| `RUSTSHARE_DEMO_VIEWER_EMAIL` | Demo viewer account email. | `viewer@localhost` | No |
| `RUSTSHARE_DEMO_VIEWER_PASSWORD` | Opt into the demo viewer in Compose. Pre-flight leaves this blank. Clearing it later does not disable an existing account. | — | No |
| `RUSTSHARE_DEMO_VIEWER_DISPLAY_NAME` | Demo viewer display name. | `Viewer User` | No |
| `RUSTFS_ROOT_USER` | RustFS root user (must match `AWS_ACCESS_KEY_ID`). | — | **Yes** |
| `RUSTFS_ROOT_PASSWORD` | RustFS root password (must match `AWS_SECRET_ACCESS_KEY`). | — | **Yes** |

---

## Logging

| Variable | Description | Default |
|----------|-------------|---------|
| `RUST_LOG` | Rust tracing filter. Use `info` for production. Existing `.env` overrides are preserved. | `info` in Compose and `.env.example` |

Examples:

```bash
RUST_LOG=info                    # Production
RUST_LOG=debug                   # Verbose development
RUST_LOG=info,rustshare=debug    # Development only, debug for RustShare crates
RUST_LOG=error                   # Quiet: errors only
```

---

## Metadata Backend

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTSHARE_METADATA_BACKEND` | Metadata storage backend. Options: `postgres`, `rustfs`, `dual_write`, `rustfs_reads`, `localfs`. | `postgres` |
| `RUSTSHARE_METADATA_PREFIX` | Object key prefix for metadata in object storage. | `apps/rustshare` |
| `RUSTSHARE_METADATA_NAMESPACE` | Metadata namespace for multi-tenancy. | `default` |
| `RUSTSHARE_METADATA_CACHE` | Enable in-memory metadata cache (`true`/`false`). | `true` |
| `RUSTSHARE_LOCALFS_PATH` | Filesystem path for `localfs` backend (development only). | `./local-metadata` |

**Migration stages:**

- `postgres` — PostgreSQL only (legacy, default).
- `rustfs` — Object storage only (new system).
- `dual_write` — Write to both; read from PostgreSQL (migration phase).
- `rustfs_reads` — Write to both; read from RustFS (validation phase).
- `localfs` — Local filesystem (**development only**).

---

## OIDC / SSO

| Variable | Description | Default |
|----------|-------------|---------|
| `OIDC_ISSUER_URL` | OIDC issuer URL (e.g., `https://auth.example.com`). | — |
| `OIDC_CLIENT_ID` | OIDC client ID for web login. | — |
| `OIDC_CLIENT_SECRET` | OIDC client secret for web login. | — |
| `OIDC_REDIRECT_URL` | OIDC redirect URL for web login (e.g., `https://files.example.com/api/v1/auth/oidc/callback`). | — |
| `OIDC_LOGIN_LABEL` | Button label shown on the login page (e.g., "Sign in with SSO"). | — |
| `OIDC_SCOPES` | Space-separated OIDC scopes. | `openid profile email` |
| `OIDC_MOBILE_CLIENT_ID` | Separate OIDC client ID for mobile apps. | — |
| `OIDC_MOBILE_CLIENT_SECRET` | Separate OIDC client secret for mobile apps. | — |
| `OIDC_MOBILE_REDIRECT_URIS` | Comma-separated allowed redirect URIs for mobile auth. | — |

---

## SCIM Provisioning

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTSHARE_SCIM_BEARER_TOKEN` | Bearer token for SCIM v1/v2 API authentication. Unset disables SCIM (`503`). | — |
| `RUSTSHARE_SCIM_TENANT_ID` | UUID of the single organization (tenant) this integration is scoped to. One token binds to one organization; multiple independently scoped IdP integrations per installation are not supported. If unset, an explicitly configured `RUSTSHARE_DEFAULT_TENANT_ID` supplies the scope; otherwise every SCIM endpoint fails closed with `500`. | — |
| `RUSTSHARE_SCIM_BASE_URL` | Base URL used in SCIM resource URLs. | `http://localhost:8080` |

---

## AI Features

| Variable | Description | Default |
|----------|-------------|---------|
| `RUSTSHARE_AI_ENABLED` | Enable AI endpoints (search, summarize, ask). | — |
| `ELEMBRA_LLM_API_KEY` | Optional secret for the OpenAI-compatible Ask Workspace provider. | — |
| `ELEMBRA_LLM_BASE_URL` | OpenAI-compatible API base URL. | `https://api.openai.com/v1` |
| `ELEMBRA_LLM_MODEL` | Provider model identifier. | `gpt-4o-mini` |
| `ELEMBRA_LLM_TIMEOUT_SECS` | Per-request provider timeout, clamped to 1–120 seconds. | `30` |
| `ELEMBRA_LLM_MAX_OUTPUT_TOKENS` | Maximum provider output tokens, clamped to 1–8000. | `1500` |
| `ELEMBRA_LLM_TEMPERATURE` | Optional provider temperature, accepted range 0–2. | — |
| `RUSTSHARE_UPLOAD_STORE_PATH` | Path for temporary upload document storage. | — |

---

## Supplying secrets from files

The server accepts a secret through its normal environment variable or the
corresponding `<VARIABLE>_FILE` path. Set exactly one source; an environment
value and a file path cannot be set together, even when the value is empty.
For example,
`JWT_SECRET_FILE=/run/secrets/jwt_secret` makes the server read that mounted
file during startup. The path is resolved inside the server container; a
Compose host source path belongs in the secret definition, while Kubernetes
uses the pod's mounted volume path. File values use the same secret validation
as environment values, and missing, unreadable, or non-regular files stop
startup. The server reads once at startup, so changes require a service/pod
restart.

The optional bootstrap passwords `RUSTSHARE_ADMIN_PASSWORD` and
`RUSTSHARE_DEMO_VIEWER_PASSWORD` use the same resolver and also accept their
`_FILE` forms. The admin password is validated on every startup but only
applied when the database has no users. Resolved file contents are not written
to the process environment or inherited by child processes.

The supported Docker Compose example is [docker-compose.secrets.yml](../docker-compose.secrets.yml);
deployment steps, Kubernetes `secretKeyRef` and volume examples, and a Vault
Agent template are in the [deployment guide](DEPLOYMENT.md#file-based-secrets).
The pinned PostgreSQL image supports `POSTGRES_PASSWORD_FILE`. RustFS image
credentials and the backend `DATABASE_URL` still use their existing
environment configuration in the Compose example.
`AWS_SESSION_TOKEN` also supports the corresponding `_FILE` form when using
temporary AWS credentials. For Compose, include
`docker-compose.aws-session-token.secrets.yml` with the main secrets overlay.

For `secretKeyRef`, supply the value under the normal variable name (such as
`JWT_SECRET`). For a mounted secret, use the `_FILE` variable. Do not set both
the environment value and its file path; the server rejects ambiguous
configuration. Keep mounted files readable by
the service account and limit access to operators and the service.

## Generating Secrets

Use `scripts/pre-flight.sh` to automatically generate and validate all required secrets:

```bash
source ./scripts/pre-flight.sh
```

This will:

1. Back up your current `.env`.
2. Generate cryptographically strong values for any missing or weak secrets.
3. Auto-construct `DATABASE_URL` if empty.
4. Export all variables for `docker compose`.

To generate a single secret manually:

```bash
# For JWT_SECRET and RUSTSHARE_SECRET_ENCRYPTION_KEY
openssl rand -base64 32

# For POSTGRES_PASSWORD
openssl rand -hex 24
```

---

## Security Warnings

### ⚠️ Must change before production

The following variables **must** be set to strong, unique values. The server refuses to start with weak or missing credentials:

| Variable | Why it matters |
|----------|----------------|
| `JWT_SECRET` | Compromise allows token forgery and account takeover. |
| `RUSTSHARE_SECRET_ENCRYPTION_KEY` | Compromise exposes all encrypted secrets (API keys, passwords) at rest. |
| `POSTGRES_PASSWORD` | Compromise exposes all application data. |
| `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` | Compromise allows unrestricted access to all stored files; used by the S3 SDK. |
| `RUSTFS_ROOT_PASSWORD` | Root access to the object storage backend. |

### ⚠️ Dangerous if weak

| Variable | Risk |
|----------|------|
| `RUSTSHARE_ADMIN_PASSWORD` | If left empty, retrieve the generated password from the container’s bootstrap file before recreating the container. |
| `RUSTSHARE_DEMO_VIEWER_PASSWORD` | If set, creates a publicly accessible demo account. Use a strong password or leave empty. |
| `RUSTSHARE_SCIM_BEARER_TOKEN` | If leaked, allows provisioning/unprovisioning of users **within the single organization bound via `RUSTSHARE_SCIM_TENANT_ID`** (unset that token or the scope to disable the integration). |

### Production deployment checklist

- [ ] Generate strong `JWT_SECRET` (`openssl rand -base64 32`)
- [ ] Generate strong `RUSTSHARE_SECRET_ENCRYPTION_KEY` (`openssl rand -base64 32`)
- [ ] Update `POSTGRES_PASSWORD` and ensure `DATABASE_URL` reflects it
- [ ] Change RustFS credentials (`RUSTFS_ROOT_USER` / `RUSTFS_ROOT_PASSWORD`)
- [ ] Update `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`
- [ ] Configure SSL/TLS with a reverse proxy
- [ ] Adjust `RUSTSHARE_DEFAULT_STORAGE_QUOTA_BYTES` based on capacity
- [ ] Set `RUST_LOG=info` for production
- [ ] Configure firewall rules
- [ ] Set up database backups
- [ ] Set up RustFS/S3 backups
- [ ] Plan metadata migration if moving from `postgres` to `rustfs` backend
