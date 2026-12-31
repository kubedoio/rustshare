# RustShare Deployment Guide

## Mail server certificate verification

IMAP and SMTP connections verify certificate chains and hostnames by default. For self-hosted mail servers with invalid or hostname-mismatched certificates, explicitly enable both `RUSTSHARE_ALLOW_INTERNAL_MAIL_SERVERS=true` and `RUSTSHARE_MAIL_TLS_ACCEPT_INVALID_CERTS=true`. The relaxed mode remains limited to internal/private resolved addresses. Prefer installing a trusted private CA for the mail service when possible.

## Architecture Overview

RustShare deploys as a multi-container Docker Compose stack. The frontend is **built into the backend image** and served by the Axum backend. Nginx acts as a reverse proxy for all traffic.

```
┌─────────────┐
│   Client    │
└──────┬──────┘
       │
       ▼
┌─────────────┐     ┌─────────────┐
│    Nginx    │────▶│   Backend   │
│   (Port 80) │     │  (Port 8080)│
└─────────────┘     └──────┬──────┘
                           │
           ┌───────────────┴───────────────┐
           ▼                               ▼
    ┌─────────────┐                ┌─────────────┐
    │  PostgreSQL │                │   RustFS    │
    │  (Port 5432)│                │(Port 9000/1)│
    └─────────────┘                └─────────────┘
```

### Why no separate frontend container?

The backend Dockerfile uses a multi-stage build:
1. **Frontend builder** — compiles the SvelteKit SPA
2. **Rust builder** — compiles the backend binary
3. **Runtime** — copies the backend binary and the built frontend assets (`/app/frontend-build`)

This keeps the production runtime simple: one backend container serves both the API and the static SPA.

---

## Quick Start

For the customer-facing Alpha operating contract, use the concise
[Customer Alpha Operations Runbook](runbooks/customer-alpha.md). It defines
the supported single-host topology, immutable artifact requirement, TLS/OIDC,
backup/restore, upgrade, and support workflow.

The documented Docker Compose workflow has been validated on Ubuntu 22.04 LTS,
Ubuntu 24.04 LTS, and Debian 12. Other distributions with a supported Docker
Engine and Docker Compose plugin may work but are not part of the validated
quickstart matrix.

### 1. Clone and enter the repository

```bash
git clone <repository-url>
cd rustshare
```

### 2. Generate required secrets (REQUIRED)

`.env.example` ships with **empty** secrets, and the backend refuses to start
until they are set. Copy the example file, then generate strong secrets into
it with the pre-flight script:

```bash
cp .env.example .env
./scripts/pre-flight.sh
```

The script adds missing required values to `.env`. It validates configured machine secrets before and after generation. An invalid existing credential is preserved and reported by variable name for deliberate replacement. Optional demo and disabled Buzz values remain unset. If you prefer to edit
`.env` manually, generate real values with `openssl rand -base64 32` (or
`openssl rand -hex 32` where noted in `.env.example`) for at least:

```bash
JWT_SECRET=<openssl rand -base64 32>
RUSTSHARE_SECRET_ENCRYPTION_KEY=<openssl rand -base64 32>
POSTGRES_PASSWORD=<openssl rand -hex 32>
DATABASE_URL=postgres://rustshare:<POSTGRES_PASSWORD>@postgres:5432/rustshare
RUSTFS_ROOT_USER=<alphanumeric access key>
RUSTFS_ROOT_PASSWORD=<openssl rand -hex 32>
AWS_ACCESS_KEY_ID=<same as RUSTFS_ROOT_USER>
AWS_SECRET_ACCESS_KEY=<same as RUSTFS_ROOT_PASSWORD>
RUSTSHARE_CHAT_WEBHOOK_SECRET=<openssl rand -base64 32>
```

Skipping this step and running `docker compose up -d` with the verbatim
`.env.example` values fails: the backend exits with a configuration
validation error (see [First-start failures](#first-start-failures)).

### 3. Build and start the stack

```bash
docker compose up -d
```

The first build compiles both the frontend and backend, so it may take
several minutes. Once the images are built, a normal stack start takes
roughly a minute: PostgreSQL and RustFS must report healthy before the
backend runs migrations and seeds the bootstrap accounts. Wait for all
containers to be healthy:

```bash
docker compose ps
```

### 4. Verify health

```bash
curl -fsS http://localhost/health
```

For a full login and sharing smoke test on a disposable installation, set a
strong `RUSTSHARE_DEMO_VIEWER_PASSWORD` in `.env` before startup or provide
an existing test account via `VIEWER_EMAIL` and `VIEWER_PASSWORD`. Then run
`./scripts/final-launch-smoke.sh`. Pre-flight leaves the demo account disabled
by default. Clearing the password later does not delete an existing account.

### 5. Access the application

Open http://localhost in your browser.

Default accounts (when `PASSWORD_LOGIN_ENABLED=true`):
- Admin: `admin@localhost` — password from `RUSTSHARE_ADMIN_PASSWORD` in `.env`
- Optional demo viewer: `viewer@localhost` — created only when `RUSTSHARE_DEMO_VIEWER_PASSWORD` is set in Compose.

> If you left the admin password blank, retrieve it from the secure bootstrap file inside the backend container with `scripts/read-bootstrap-password.sh "$(docker compose ps -q backend)"` (path configurable via `RUSTSHARE_BOOTSTRAP_PASSWORD_FILE`).
>
> **Record the admin password immediately.** The bootstrap file lives in container-local storage and does **not** survive container recreation (`docker compose down`, `--force-recreate`). `RUSTSHARE_ADMIN_PASSWORD` is validated on every startup, but its value is applied only when the database has no users; changing it later does not reset an existing account. If the sole enabled administrator loses access, use the offline recovery procedure below.

## File-based secrets

For Compose deployments, `docker-compose.secrets.yml` shows Docker Compose
`secrets:` mounted read-only and the corresponding `_FILE` variables. Create
the referenced files with the required credentials on the host, keep them
outside source control, and grant read access only to the non-root service
identity inside each container. This mounted-file approach is recommended for
production because secret values stay out of Compose environment files and only
their container paths enter the backend environment. Set the host file
ownership/ACL and parent-directory traversal permissions so the container's
numeric service identity can read the bind-mounted file; Compose ignores `uid`,
`gid`, and `mode` for file sources. The backend and optional memory worker run
as UID 65532 in the supplied images. Verify access from each container after
mounting. The example uses the PostgreSQL image's `POSTGRES_PASSWORD_FILE`
support. For the backend,
the `_FILE` variable contains a path inside the container (for example
`/run/secrets/jwt_secret`); it is not the host path used by the Compose
`secrets.<name>.file` setting. Compose resolves relative host paths from the
project directory. Set a `*_SOURCE` variable to use a different host path.

When using temporary AWS credentials, add
`docker-compose.aws-session-token.secrets.yml` alongside
`docker-compose.secrets.yml`; it mounts `AWS_SESSION_TOKEN` from
`AWS_SESSION_TOKEN_SOURCE` (default `./secrets/aws_session_token`). Remove
`AWS_SESSION_TOKEN` from `.env` and unset it in the shell before starting
Compose.

The overlay clears values from the base Compose files and provides their
`_FILE` paths. Remove the corresponding normal secret variables from `.env`
and unset them in the shell that runs Compose. Compose can pass either source
through; if both reach the backend, startup fails. RustShare rejects an
environment value alongside its `_FILE` path, including an empty value.
`DATABASE_URL` still needs its normal
connection-string configuration, and RustFS's own root credentials remain
environment settings because the pinned RustFS image's `_FILE` support is not
established here. Review those values and the other optional credentials in
your deployment-specific Compose configuration.

The server reads configured secret files once during startup. Changing a host
file does not rotate a running process; recreate/restart the service to load a
new value. A configured secret file must exist and be a regular file. Secret
contents must meet the same validation rules as values supplied in the
environment. Do not put secret contents in this overlay or in command-line
arguments.

For the independent Memory worker profile, include
`docker-compose.memory-worker.secrets.yml` after `docker-compose.memory-worker.yml`.
That overlay mounts the same HMAC secret into the backend and worker so both
ends authenticate with one value:

```bash
docker compose -f docker-compose.yml -f docker-compose.memory-worker.yml \
  -f docker-compose.secrets.yml -f docker-compose.memory-worker.secrets.yml \
  --profile memory-worker up -d
```

### Kubernetes

Create a Kubernetes Secret using your organization's secret-management
workflow, then expose each value as an environment variable or mounted file.
For a mounted file, set the corresponding `_FILE` variable to the path inside
the container:

```yaml
spec:
  securityContext:
    fsGroup: 65532
  containers:
    - name: rustshare
      env:
        - name: JWT_SECRET_FILE
          value: /run/rustshare-secrets/jwt-secret
      volumeMounts:
        - name: rustshare-secrets
          mountPath: /run/rustshare-secrets
          readOnly: true
  volumes:
    - name: rustshare-secrets
      secret:
        secretName: rustshare-runtime
        defaultMode: 0440
```

Alternatively, pass a secret directly with `secretKeyRef` as `JWT_SECRET`;
do not set both `JWT_SECRET` and `JWT_SECRET_FILE`. Mount the other supported
secret keys at paths named in their corresponding `_FILE` variables. The pod
must be recreated to ensure RustShare reads the new file contents at startup.

For example, the direct environment form is:

```yaml
env:
  - name: JWT_SECRET
    valueFrom:
      secretKeyRef:
        name: rustshare-runtime
        key: jwt-secret
```

### Vault Agent template

Vault Agent can render a secret to a file in a shared volume. Keep the
template free of literal credentials and restrict the rendered file and
volume permissions. For example, with a KV v2 secret containing a
`jwt_secret` field:

```hcl
template {
  destination = "/run/rustshare-secrets/jwt-secret"
  perms       = "0400"
  contents    = <<EOT
{{- with secret "kv/data/rustshare" -}}
{{ .Data.data.jwt_secret }}
{{- end -}}
EOT
}
```

Mount the shared volume read-only in RustShare and set
`JWT_SECRET_FILE=/run/rustshare-secrets/jwt-secret`. Vault Agent updates to a
rendered file do not trigger runtime reload; restart the RustShare service
after rotation.

### Recover the sole enabled administrator

Use this only when no authenticated administrator can reset the account. It requires operator access to the deployment host and the deployment's `scripts/elembra.sh` configuration. The command resolves the running backend's Compose project and exact config files from Docker labels, verifies the image and rendered configuration, stops the backend first, confirms that the same backend is the only stopped backend in that project, then restarts it even if recovery fails. It changes no user data, and atomically changes the password while invalidating that administrator's JWTs, sessions, and device tokens. It refuses to run unless exactly one enabled administrator exists. This recovery command supports a single-backend deployment: the operator must first stop every other application process or replica using the same database. The command cannot detect clients in other projects that share the database.

Generate a password into a private file, then pass the file through stdin so it is not placed in shell history or printed in logs. Run the command from the deployment bundle directory; the launcher loads the same environment, image digests, Compose project, and overlays used by the deployment:

```bash
umask 077
recovery_password_file="$(mktemp)"
openssl rand -base64 36 > "$recovery_password_file"
./scripts/elembra.sh admin-recover-sole-enabled "$recovery_password_file"
```

Store the password in the operator's approved password manager, sign in as the administrator, and rotate it in the account settings. Remove the temporary file afterward. This operation requires a backend image containing the recovery command; it does not compile source during installation or recovery.

## Bundled Buzz Chat

The supported bundled Chat installation is one operator entry point. It loads
the pinned compatibility manifest, keeps Buzz PostgreSQL/Redis/RustFS separate
from Elembra storage, generates missing deployment identities in a container,
and starts the managed observation bridge. No host Node.js/npm, community UUID,
channel UUID, or private-key copy/paste is required.

The manifest currently pins Buzz upstream `relay-v0.2.1` at
`6e5c462ac524de60d7edb46c66130fd779cc9006`, the Elembra fork at
`853cc331a80b4fb6551ad895f2d9039d8f903758`, and the immutable multi-arch
image digest. The manifest is authoritative; do not replace it with a Buzz
`main` tag or a locally built floating image. The current fork/image values
are always read from this manifest rather than copied into deployment files.

Before changing the pinned Buzz image, snapshot the Elembra and dedicated Buzz
PostgreSQL volumes plus the Buzz RustFS volume. The relay-v0.2.1 migration was
validated against a copy of the supported schema-28 dataset and preserves
community, channel, membership, message, tombstone, and media state. The
current migration is binary-rollback safe; future schema-changing releases
must repeat the migration test and may require restoring the snapshot.

```bash
./scripts/elembra.sh init --with-chat
./scripts/elembra.sh up
./scripts/elembra.sh status
./scripts/elembra.sh down        # preserves data
./scripts/elembra.sh reset --yes # explicitly deletes volumes and Chat state
```

After login, enable Chat from the admin UI. The existing zero-config bootstrap
discovers and verifies the Buzz community, while the managed observer discovers
visible channels from Buzz's signed registry and reconciles signed state after
restart. Buzz remains the Chat authority; Elembra stores only verified derived
observations and its tenant/application mappings.

For an external compatible Buzz deployment, omit `--with-chat`, keep
`RUSTSHARE_CHAT_PROVISIONING=manual`, and configure the external `ws://` or
`wss://` relay through the admin mapping flow. The bundled private-relay trust
anchor is not applied to external deployments. See the
[Alpha runbook](runbooks/elembra-alpha.md) for lifecycle and recovery details.

---

## TLS / HTTPS Setup

RustShare requires HTTPS in production.

The production Compose profile publishes nginx only on `127.0.0.1:8080`. A
same-host HTTPS reverse proxy must accept public traffic and forward it to that
loopback listener. Do not expose port 80 directly: production sessions use
`Secure` cookies and will not authenticate over HTTP.

### Required External TLS Termination

Use a host reverse proxy such as Caddy, nginx, or HAProxy. A CDN or load
balancer can terminate TLS upstream only when its connection to the host is
carried through a private tunnel.

1. **Run a same-host TLS proxy** that forwards plain HTTP to nginx at
   `127.0.0.1:8080`. A remote CDN or load balancer must connect through a private
   tunnel or a same-host proxy; never expose the HTTP listener publicly.

2. **Set the `X-Forwarded-Proto` header** at your edge proxy:
   ```
   X-Forwarded-Proto: https
   ```

3. The included nginx config validates and preserves `X-Forwarded-Proto: https`
   when forwarding to the backend.

4. **Preserve the real client in `X-Forwarded-For`.** At the first public edge,
   discard client-supplied forwarding headers and set the observed client address.
   Each subsequent trusted proxy, including the bundled nginx, appends the
   address of its immediate peer. Set `RUSTSHARE_TRUSTED_PROXY_CIDRS` to
   cover only the actual proxy hops. Check the deployed network against
   [the trust boundary](security-model.md) and record the
   [ingress and protected-share checks](qa/ingress-and-protected-shares.md).
   Verify that the edge supplies the expected `X-Forwarded-For` value and that
   the configured trusted proxy networks match the deployed hops.

### Verified internal transport

Before upgrading a production deployment, set `RUSTFS_PUBLIC_ENDPOINT` to the
HTTPS URL reachable by browsers. If unset, the server uses `RUSTFS_ENDPOINT`
for presigned URLs and requires that endpoint to use HTTPS. Configure the
public S3 endpoint or proxy with a certificate trusted by your clients. Mounting
a private CA in the backend only configures the SDK clients' trust. Preserve the
presigned request's host, path and query when proxying to S3.

For managed PostgreSQL, use the DNS name in the server certificate and append
`?sslmode=verify-full` to `DATABASE_URL` and `MEMORY_DATABASE_URL`. If the
provider supplies a private CA, mount its PEM bundle read-only and point
`RUSTSHARE_DATABASE_SSL_ROOT_CERT` at the container path in the backend and
worker. The backend applies these settings to its pools and the `--migrate`
connection. Production accepts `verify-ca` for deployments that intentionally
verify only the certificate chain.

Use HTTPS for `RUSTFS_ENDPOINT` and the worker's `RUSTSHARE_API_BASE_URL`
(`MEMORY_WORKER_API_ORIGIN` in Compose) across different hosts or networks.
For private CAs, configure `RUSTFS_CA_BUNDLE` and
`RUSTSHARE_API_CA_BUNDLE` to file paths inside the respective containers.
Mount the files read-only in an operator Compose override.

```yaml
services:
  backend:
    volumes:
      - ./tls/postgres-ca.pem:/run/tls/postgres-ca.pem:ro
      - ./tls/object-store-ca.pem:/run/tls/object-store-ca.pem:ro
  memory-worker:
    volumes:
      - ./tls/postgres-ca.pem:/run/tls/postgres-ca.pem:ro
      - ./tls/files-api-ca.pem:/run/tls/files-api-ca.pem:ro
      - ./tls/memory-worker.crt:/run/tls/memory-worker.crt:ro
      - ./tls/memory-worker.key:/run/tls/memory-worker.key:ro
```

Point the worker at the final Files API origin. The client rejects redirects.

For worker mTLS, set `RUSTSHARE_API_CLIENT_CERT` and
`RUSTSHARE_API_CLIENT_KEY` to the paired PEM paths. Terminate mTLS at a proxy
on the private backend network. The worker continues to sign Files API requests.
An nginx proxy can require the worker's certificate on a dedicated origin.

```nginx
server {
    listen 443 ssl;
    server_name files-worker.example.com;
    ssl_certificate /etc/nginx/tls/files-api.crt;
    ssl_certificate_key /etc/nginx/tls/files-api.key;
    ssl_client_certificate /etc/nginx/tls/memory-client-ca.pem;
    ssl_verify_client on;

    location /internal/v1/memory/files/ {
        proxy_set_header Host $host;
        proxy_pass http://backend:8080;
    }
    location / {
        return 404;
    }
}
```

Local PostgreSQL sockets, loopback and the known Compose hostnames
`postgres`, `rustfs` and `backend` allow plaintext on internal hops.
Set `RUSTSHARE_INTERNAL_PLAINTEXT_HOSTS` to replace the exact-name list.
Use `RUSTSHARE_ALLOW_INSECURE_INTERNAL_TRANSPORT=true` only temporarily
while moving an internal service to verified TLS. The exception covers backend database,
internal S3 and worker API connections even to unlisted hosts. It never
waives production HTTPS for browser-facing presigned URLs. Startup warns with the
affected hosts. The public presigned endpoint still requires HTTPS under the
production profile. The base Compose quickstart uses an explicit development
setting for loopback HTTP when both public origins are on loopback.

Verify a TLS deployment before accepting traffic. Run the migrator and start
the backend and worker with the production configuration. Confirm that readiness
succeeds and that a signed upload or download reaches the HTTPS object-store
endpoint. In a disposable environment, repeat with an unrelated CA or a hostname
absent from the certificates and confirm that the relevant connection fails.
Test each trust store independently with a private CA absent from the system
roots. Restart the affected client after changing its CA file. For PostgreSQL,
check the backend and worker connections in `pg_stat_ssl` and confirm that
each reports `ssl = true`. For S3, upload a synthetic file through the backend
and read the same bytes back. Submit that file to the worker and confirm a
successful Files API fetch in the proxy access log. With mTLS enabled, repeat
the fetch without the worker certificate and confirm the proxy rejects it.
Restore the correct trust and identity files and repeat the successful run.

### RustFS Upgrades

RustFS is pinned by digest because it owns persistent data. To upgrade it:

1. Back up the stack and verify the backup bundle.
2. Run a restore drill with the candidate digest in an isolated environment.
3. Review upstream storage-format or migration requirements.
4. Update the digest in both `docker-compose.yml` and
   `docker-compose.restore-drill.yml`, then run the launch smoke test.
5. Keep the previous digest and verified backup available for rollback.

---

## Compose Profiles

### Standard stack (`docker-compose.yml`)

Services: `postgres`, `rustfs`, `backend`, `nginx`

Use this for local development, self-hosted deployments, and production builds from source.

```bash
docker compose up -d
docker compose build --no-cache backend
docker compose up -d --force-recreate backend
```

### Pilot stack (`docker-compose.pilot.yml`)

Use this only for a published release bundle. Customer Alpha operators should
use [`docs/runbooks/customer-alpha.md`](runbooks/customer-alpha.md), which
also pins the managed observer and Buzz images.

```bash
export RUSTSHARE_BACKEND_IMAGE=ghcr.io/kubedoio/rustshare-backend@sha256:<published-digest>
docker compose -f docker-compose.yml -f docker-compose.pilot.yml up -d
```

The bundled Chat release path must additionally set
`ELEMBRA_CHAT_OBSERVER_IMAGE` to its published immutable digest and use
`./scripts/elembra.sh init --with-chat --release`; do not use this low-level
Compose command for a customer deployment.

### Development override (`docker-compose.dev.yml`)

Overrides the backend with debug-friendly settings (more verbose logging, exposed port 8080).

```bash
docker compose -f docker-compose.yml -f docker-compose.dev.yml up -d
```

### Frontend dev server (`docker-compose.frontend.yml`)

Runs a hot-reload Vite dev server on port 5173. Useful when you want to work on the frontend against a running backend.

```bash
docker compose -f docker-compose.frontend.yml up -d
```

Then open http://localhost:5173.

---

## Rebuilding after code changes

### Frontend changes

Because the frontend is baked into the backend image, you must rebuild the backend container:

```bash
docker compose build --no-cache backend
docker compose up -d --force-recreate backend
```

### Backend changes

```bash
docker compose build backend
docker compose up -d --force-recreate backend
```

### Full reset

```bash
docker compose down
docker compose up -d --build
```

---

## Environment Variables

### Required production secrets

The following values **must** be set for any production deployment. Generate
them with `scripts/pre-flight.sh` or manually with `openssl rand -base64 32`.

| Variable | How to generate | Rotation |
|----------|-----------------|----------|
| `JWT_SECRET` | `openssl rand -base64 32` | Rotate on suspected compromise or at least quarterly. After rotation, existing sessions are invalidated and users must log in again. |
| `RUSTSHARE_SECRET_ENCRYPTION_KEY` | `openssl rand -base64 32` | Rotate on suspected compromise. **Back up the old key** until all data encrypted with it has been re-encrypted, or you will lose access to stored secrets. |
| `POSTGRES_PASSWORD` | `openssl rand -hex 32` | Rotate periodically and whenever a team member with access leaves. Update `DATABASE_URL` and restart the stack. |
| `RUSTFS_ROOT_USER` / `RUSTFS_ROOT_PASSWORD` | Run `scripts/pre-flight.sh` (user: alphanumeric access key; password: `openssl rand -hex 32`) | Rotate together. Update `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` and any S3 clients. |
| `RUSTSHARE_ADMIN_PASSWORD` | Optional — leave empty to auto-generate a password stored in the secure bootstrap file (record it immediately; the bootstrap file does not survive container recreation). | Rotate after first login and whenever the admin credential is suspected to be exposed. |
| `RUSTSHARE_DEMO_VIEWER_PASSWORD` | Optional. Set a separate random password only on a demo or test installation. | Disable or remove demo accounts before production. |

### Optional secrets

| Variable | Purpose | Rotation |
|----------|---------|----------|
| `OIDC_CLIENT_SECRET` | OIDC provider client secret | Follow your IdP's rotation policy; update this value and restart the backend. |
| `RUSTSHARE_CHAT_WEBHOOK_SECRET` | Webhook signing secret | Rotate on suspected compromise. |
| `METRICS_API_TOKEN` | Bearer token for Prometheus `/metrics` endpoint | Rotate periodically if the endpoint is exposed. |

### Backend / runtime

| Variable | Default | Purpose |
|----------|---------|---------|
| `JWT_SECRET` | *(empty — must be set)* | Signing key for session tokens |
| `RUSTSHARE_JWT_ACTIVE_KID` | `k1` | Key identifier used for new user and share JWTs. Change it to rotate derived per-kind signing keys while keeping the same `JWT_SECRET`. |
| `RUSTSHARE_JWT_ACCEPTED_KIDS` | *(empty)* | Comma-separated verification-only key IDs. Include the previous active ID during a `RUSTSHARE_JWT_ACTIVE_KID` rotation; the active ID is always accepted. |
| `RUSTSHARE_JWT_ACCEPT_LEGACY_UNTIL` | Database-persisted first successful server initialization plus the configured user-token lifetime | Optional RFC3339 UTC cutoff override for pre-kind user JWTs. The compatibility window starts at the first successful server initialization after migrations, not when an operator applies migrations. Each initialization keeps the earliest of the stored deadline, the deployment-based limit and the override in `security_config`. Removing an override or increasing the TTL cannot reopen legacy acceptance. Restart every replica to apply a shorter cutoff. Legacy share-session JWTs are not accepted. |
| `RUSTSHARE_SECRET_ENCRYPTION_KEY` | *(empty — must be set)* | Encryption key for sensitive data |
| `DATABASE_URL` | *(empty — must be set)* | PostgreSQL connection |
| `RUSTFS_ENDPOINT` | `http://rustfs:9000` | Internal S3-compatible object storage |
| `RUSTFS_PUBLIC_ENDPOINT` | `http://localhost:9000` in quickstart | Public-facing HTTPS object storage URL in production |
| `RUSTFS_BUCKET` | `rustshare-files` | Object storage bucket |
| `RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET` | `false` | Whether the backend should create a missing object-storage bucket at startup. Keep disabled in production and provision buckets out-of-band. |
| `RUSTSHARE_OBJECT_GC_ENABLED` | `false` | Enable asynchronous deletion of globally unreferenced `blobs/<sha256>` objects. Candidate enqueueing is always active. |
| `RUSTSHARE_OBJECT_GC_INTERVAL_SECONDS` | `300` | Worker interval; minimum 10 seconds. |
| `RUSTSHARE_OBJECT_GC_BATCH_SIZE` | `50` | Maximum candidates per tick; range 1–1000. |
| `RUSTSHARE_OBJECT_GC_GRACE_PERIOD_HOURS` | `24` | Minimum delay since the most recent candidate observation. |
| `RUSTSHARE_OBJECT_GC_MAX_ATTEMPTS` | `10` | Attempt threshold for operator-alert logging; candidates remain visible and retry safely. |
| `RUSTSHARE_OBJECT_GC_LEASE_SECONDS` | `900` | Processing lease before another worker may reclaim a candidate. |
| `RUSTSHARE_OBJECT_GC_MAX_BACKOFF_SECONDS` | `86400` | Maximum retry delay. |
| `RUSTSHARE_METADATA_BACKEND` | `postgres` | Metadata store backend (`postgres`, `rustfs`, `dual_write`, `rustfs_reads`, `localfs`) |
| `PASSWORD_LOGIN_ENABLED` | `true` | Whether password login is available |
| `OIDC_ISSUER_URL` | — | OIDC provider URL |
| `OIDC_CLIENT_ID` | — | OIDC client ID |
| `OIDC_CLIENT_SECRET` | — | OIDC client secret |
| `OIDC_REDIRECT_URL` | — | OIDC callback URL |
| `RUSTSHARE_CALENDAR_GOOGLE_CLIENT_ID` | — | Google Calendar OAuth client ID. Both Google credentials must be set for the connect button to work; empty/absent disables the provider (connect returns 503, not a startup error). |
| `RUSTSHARE_CALENDAR_GOOGLE_CLIENT_SECRET` | — | Google Calendar OAuth client secret |
| `RUSTSHARE_CALENDAR_MICROSOFT_CLIENT_ID` | — | Microsoft/Outlook OAuth client ID. Both Microsoft credentials must be set for the connect button to work; empty/absent disables the provider (connect returns 503, not a startup error). |
| `RUSTSHARE_CALENDAR_MICROSOFT_CLIENT_SECRET` | — | Microsoft/Outlook OAuth client secret |

### PostgreSQL audit roles

The audit append-only migration creates the `rustshare_audit_maintainer`
`NOLOGIN` role and the `audit_maintenance` schema. The role owns the purge
function and receives only the table rights that function needs. The migration
must run as a PostgreSQL superuser because it creates a restricted owner role
and transfers schema and function ownership. PostgreSQL roles are cluster-wide,
so this role can own the maintenance functions in multiple databases on the
same cluster. Migration reuses it only when its role comment, restricted
attributes, and lack of memberships match the expected migration provenance;
an unrelated or altered role with the same name is rejected.
The default Compose setup remains
compatible because its `DATABASE_URL` role is the PostgreSQL superuser.

When migrations run as a separate operator, grant the non-owner runtime role
only the audit reads, appends, sequence access, and purge execution it needs
(replace `rustshare_app` with its role name):

```sql
REVOKE UPDATE, DELETE, TRUNCATE ON public.admin_actions, public.user_security_events, public.share_access_log, public.events FROM rustshare_app;
GRANT USAGE ON SCHEMA public, audit_maintenance TO rustshare_app;
GRANT SELECT, INSERT ON public.admin_actions, public.user_security_events, public.share_access_log, public.events TO rustshare_app;
GRANT USAGE, SELECT ON SEQUENCE public.events_id_seq TO rustshare_app;
GRANT EXECUTE ON FUNCTION audit_maintenance.purge_audit_before(regclass, timestamptz, text) TO rustshare_app;
```

Do not grant the maintenance role to the runtime account. Database owners and
superusers retain implicit DDL authority and can alter or remove triggers. For
that reason, deployments where the application role owns the audit tables do
not protect against that role changing the schema; move runtime access to a
non-owner role and keep schema ownership with an operator role as part of the
role separation work tracked by #801. The production server checks that all
eight guard triggers exist and are enabled at startup. Audit retention has a
hard 30-day minimum; smaller `RETENTION_AUDIT_LOG_DAYS` values cause the purge
to fail safely and be logged.

Post-migration PostgreSQL backups include ownership references to the
cluster-wide maintenance role, but `pg_dump` does not include global role
creation. `scripts/restore-stack.sh` detects the audit schema in the backup
and verifies or provisions the restricted no-login role before it drops or
recreates the target database. Every post-migration restore therefore needs a
PostgreSQL superuser connection, even when the role already exists: a database
owner cannot restore the dump's cluster-role ownership references. The
preflight aborts before database replacement if the supplied `POSTGRES_USER`
is not a superuser. Restore also validates every compressed backup archive
before it stops application traffic, stages RustFS archives in a temporary
directory to verify extraction, and requires PostgreSQL's dump-complete marker,
so corrupt or truncated payloads cannot be mistaken for a pre-migration
backup. The host needs temporary free space for the uncompressed RustFS
archives during this check. Treat restore bundles as trusted operator input;
staging expands their full contents under `TMPDIR`. Python 3 is required on the
restore host for safe archive path, entry-type, and end-marker validation.
Pre-migration backups have no audit schema and restore without the role step.

### Frontend / build-time

These are passed as `ARG` values in `docker/backend.Dockerfile`:

| Variable | Default | Purpose |
|----------|---------|---------|
| `VITE_API_URL` | `/api/v1` | API base path |
| `VITE_WS_URL` | `/api/ws` | WebSocket endpoint path |
| `VITE_BRANDING_NAME` | `RustShare` | Deployment-wide product name (see `frontend/BRANDING.md`) |
| `VITE_BRANDING_LOGO_URL` | — | Same-origin logo path such as `/branding/logo.svg` |
| `VITE_BRANDING_THEME` | `rustshare` | `rustshare`, `ocean`, or `forest` |

### Dev-only overrides

Values marked `[dev-only]` in `.env.example` are safe defaults for local
development. They must be reviewed and changed before any production or
shared-environment deployment.

---

## Production Hardening

The `docker-compose.prod.yml` override applies production-hardened settings. Use it with the base compose file:

```bash
docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d
```

### Restart Policies

All services are configured with `restart: unless-stopped` so the stack recovers automatically after host reboots or container crashes.

### Resource Limits

CPU and memory limits prevent a single container from consuming all host resources. Default limits are defined in `docker-compose.prod.yml`; adjust them based on your workload and host capacity.

### Log Rotation

Docker logging drivers are configured with `max-size` and `max-file` limits to prevent unbounded log growth:

```yaml
logging:
  driver: "json-file"
  options:
    max-size: "10m"
    max-file: "3"
```

### Internal Port Binding

Internal service ports (postgres 5432, rustfs 9000/9001) are bound to `127.0.0.1` so they are not reachable from outside the host, and the backend port is not published at all. The production override also binds nginx to `127.0.0.1:8080`, so no container port is exposed publicly; a same-host external TLS proxy must accept public traffic and forward it to that loopback listener (see [Required External TLS Termination](#required-external-tls-termination) above).

### Secure Cookies

`docker-compose.prod.yml` sets `SESSION_COOKIE_SECURE=true`. This tells the backend to emit session and CSRF cookies with the `Secure` attribute, which means browsers will only send them over HTTPS. The CSRF cookie's `Secure` flag follows the same setting as the session cookie; there is no separate `CSRF_COOKIE_SECURE` variable. **TLS termination is mandatory when using the production compose file.** If you terminate TLS at an upstream load balancer or CDN, ensure the backend still sees HTTPS requests (for example, via `X-Forwarded-Proto: https`) and that the `Secure` cookie setting matches your TLS topology.

### Non-Root Containers

The backend Dockerfile runs as an unprivileged `appuser`. Nginx already runs as a non-root user in the official `nginx:alpine` image.

---

## Security Headers

Response header configuration is tracked in the security claims registry. Verify the headers at the deployed edge and configure equivalent headers on an external TLS terminator where appropriate:

| Header | Value | Purpose |
|--------|-------|---------|
| `Referrer-Policy` | `strict-origin-when-cross-origin` directly, `no-referrer` through bundled nginx | Limits referrer information leaked to third parties |
| `X-Frame-Options` | `DENY` except `SAMEORIGIN` on file previews | Prevents clickjacking by restricting iframe embedding |
| `X-Content-Type-Options` | `nosniff` | Prevents MIME-type sniffing |
| `Strict-Transport-Security` | `max-age=63072000; includeSubDomains` | Sent when `RUSTSHARE_PUBLIC_URL` uses HTTPS |
| `Content-Security-Policy` | Same-origin resources and generated bootstrap hashes | Limits script execution and embedding |

Deploy frontend and server together and restart after replacing the build.
The backend reads the SvelteKit bootstrap hashes from `200.html` at startup.
Health probes at `/health` and `/health/ready` are exempt. Only
`/api/v1/files/{id}/preview` permits same-origin framing. Inline style
attributes support editor geometry. Mermaid generates diagram-specific CSS
at runtime, so the SPA also permits inline style elements. These exceptions
apply to the whole SPA. [Issue #826](https://github.com/kubedoio/rustshare/issues/826)
tracks narrowing them. Inline scripts require a build hash.
Serve all subdomains over HTTPS before enabling the HTTPS public URL.
Preload requires a separate operator decision.

For a staged rollout set `RUSTSHARE_CSP_REPORT_ONLY=true` and optionally
set `RUSTSHARE_CSP_REPORT_URI` to an operator-controlled HTTPS endpoint or
same-origin absolute path. Protect the collector because reports may contain
document URLs. The backend removes the enforcing meta tag from the staged
shell and sends `Content-Security-Policy-Report-Only`, including a Trusted
Types trial for editor DOM operations. Restore `false` after reviewing
violations. Check the public edge for additional policies that could still
enforce restrictions. Standalone static hosting retains the enforcing meta tag. Static hosts must
also set the HTTP headers above because meta policies cannot enforce
`frame-ancestors`, HSTS or `X-Frame-Options`.

The enforcing response uses the following policy with the actual bootstrap
hashes substituted at startup. File previews always enforce a separate policy, including during rollout,
with `default-src 'none'; script-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'`.
A configured `FRONTEND_DIST_DIR` must contain a complete `200.html` with
matching bootstrap hashes. API-only installations can omit the directory
and variable. Report-only adds
`require-trusted-types-for 'script'`. Either mode appends `report-uri` when configured.

```text
default-src 'self'; worker-src 'self' blob:; connect-src 'self' wss:; font-src 'self'; img-src 'self' data: blob:; object-src 'none'; script-src 'self' <bootstrap-hashes>; style-src 'self'; style-src-elem 'self' 'unsafe-inline'; style-src-attr 'unsafe-inline'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'
```

The documented header values are a configuration reference, not a deployment verification result.

---

## Production Deployment Checklist

Before deploying to production:

1. **Change all default secrets**
   - `JWT_SECRET`
   - `RUSTSHARE_SECRET_ENCRYPTION_KEY`
   - PostgreSQL password
   - RustFS root credentials

2. **Configure OIDC** (if using SSO)
   - `OIDC_ISSUER_URL`
   - `OIDC_CLIENT_ID`
   - `OIDC_CLIENT_SECRET`
   - `OIDC_REDIRECT_URL`

3. **Configure TLS**
   - [ ] Configure a same-host HTTPS reverse proxy in front of `127.0.0.1:8080`
   - [ ] Verify the loopback listener is not publicly reachable
   - [ ] Verify HTTPS is working and HTTP redirects to HTTPS
   - [ ] Set the HTTPS presigned object-store endpoint and verify each external service connection as described in [verified internal transport](#verified-internal-transport)

4. **Use `docker-compose.prod.yml`**
   - [ ] Start the stack with `docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d`
   - [ ] Verify restart policies, resource limits, and log rotation are active
   - [ ] Confirm internal ports are bound to `127.0.0.1`

5. **Verify security headers**
   - [ ] Check `Content-Security-Policy`, `Strict-Transport-Security`, and `Referrer-Policy` are present
   - [ ] Run `curl -I https://yourdomain.com` and inspect response headers

6. **Verify backups and restore**
   - Run `./scripts/backup-stack.sh --with-chat` for the bundled Chat profile
   - Run `./scripts/run-restore-drill.sh` for the core-only isolated drill
   - Separately rehearse `./scripts/restore-stack.sh --with-chat <backup-dir>`
     on an isolated Alpha host to verify bundled Chat recovery
   - Confirm Elembra and Buzz data are recoverable

7. **Run the deployment test**
   ```bash
   ./scripts/final-launch-smoke.sh
   ```

See [docs/PRODUCTION_READINESS.md](PRODUCTION_READINESS.md) for the full launch hardening checklist.

---

## Troubleshooting

### First-start failures

The most common causes of a failed first `docker compose up -d`:

- **Backend exits immediately with a configuration validation error.**
  `docker compose logs backend` lists the offending variables, e.g.
  `JWT_SECRET must be at least 32 characters` or `DATABASE_URL is required`.
  Cause: secrets were left empty (or a weak default was kept) in `.env`.
  Fix: run `./scripts/pre-flight.sh` (or fill in the values manually as in
  [step 2](#2-generate-required-secrets-required)) and recreate the backend:
  `docker compose up -d --force-recreate backend`.

- **Backend exits with an object storage / bucket error.**
  The backend checks the `RUSTFS_BUCKET` bucket at startup and refuses to
  start when the RustFS endpoint is unreachable or the credentials are
  rejected (`AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` must match
  `RUSTFS_ROOT_USER` / `RUSTFS_ROOT_PASSWORD`). Fix: verify RustFS is healthy
  (`docker compose logs rustfs`) and that the credentials line up, then
  restart the backend.

- **No admin password was configured.**
  When `RUSTSHARE_ADMIN_PASSWORD` is empty in `.env`, the backend generates a
  random admin password at bootstrap and writes it to a secure file inside
  the backend container. Retrieve it **immediately after first start** with:
  `scripts/read-bootstrap-password.sh "$(docker compose ps -q backend)"`
  (path configurable via `RUSTSHARE_BOOTSTRAP_PASSWORD_FILE`). The bootstrap
  file lives in container-local storage and does **not** survive container
  recreation (`docker compose down`, `--force-recreate`). Changing
  `RUSTSHARE_ADMIN_PASSWORD` later does not affect an initialized database.
  Use [sole-admin recovery](#recover-the-sole-enabled-administrator) if the
  credential was not recorded. For a durable initial credential, set
  `RUSTSHARE_ADMIN_PASSWORD` in `.env` **before first start** (an empty value
  is treated as unset). Change the password after first login.

### "Welcome to SvelteKit" or blank page

The backend is serving stale frontend assets. Rebuild:

```bash
docker compose build --no-cache backend
docker compose up -d --force-recreate backend
```

### API returns 404

Check that nginx is proxying `/api/` to the backend:

```bash
curl -I http://localhost/api/v1/health
```

For real-time sync and dashboard/module live updates, nginx must also proxy the websocket endpoint explicitly:

```nginx
location = /api/ws {
    proxy_pass http://backend;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection $connection_upgrade;
    proxy_read_timeout 600s;
    proxy_send_timeout 600s;
    proxy_buffering off;
}
```

If nginx returns 404, verify the container is healthy:

```bash
docker compose ps
```

### Database connection errors

Ensure postgres is healthy before the backend starts:

```bash
docker compose logs postgres
docker compose logs backend
```

### Object storage errors

Ensure RustFS is running and reachable:

```bash
curl http://localhost:9000
```

Check the RustFS console at http://localhost:9001 (credentials are `RUSTFS_ROOT_USER` / `RUSTFS_ROOT_PASSWORD` from your `.env` file).

In production, the backend does **not** create a missing bucket by default. Provision `RUSTFS_BUCKET` out-of-band before startup. Local Docker Compose bootstrap defaults `RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET=true`; keep it `false` for production unless you intentionally want the application to create the bucket.

---

## Migration failures

The first supported Elembra release requires an empty database; pre-release
POC migration histories are incompatible. From this baseline onward, migration
files are immutable. A checksum mismatch or unknown migration version is a
hard failure: stop, restore the matching pre-upgrade backup if needed, and
deploy the matching release. Never delete or edit rows in `_sqlx_migrations`
to force startup.
