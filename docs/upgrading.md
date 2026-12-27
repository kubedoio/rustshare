# Upgrading Elembra

This guide helps operators upgrade a running RustShare deployment.

> **Project status:** Pre-1.0. Breaking changes may occur on MINOR version bumps. Always review [`CHANGELOG.md`](../CHANGELOG.md) and the [Breaking Changes](#breaking-changes) section before upgrading.

---

## General Upgrade Steps

Follow this sequence for every upgrade:

1. **Create a backup**
   ```bash
   ./scripts/backup-stack.sh --with-chat
   ```
   Verify the bundle contains the Elembra and, for bundled Chat, Buzz
   PostgreSQL/RustFS artifacts, plus `config.tar.gz` and `manifest.env`.

2. **Review the changelog**
   - Read [`CHANGELOG.md`](../CHANGELOG.md) for the target version.
   - Check [Breaking Changes](#breaking-changes) and [Environment Variable Changes](#environment-variable-changes) below.
   - If upgrading across a MINOR version while `< 1.0.0`, expect potential breaking changes.

3. **Pull the new image**
   ```bash
   docker compose pull
   ```
   Or, if using the pilot profile:
   ```bash
   export RUSTSHARE_BACKEND_IMAGE=ghcr.io/kubedoio/rustshare-backend@sha256:<release-digest>
   export ELEMBRA_CHAT_OBSERVER_IMAGE=ghcr.io/kubedoio/rustshare-chat-observer@sha256:<release-digest>
   docker compose -f docker-compose.yml -f docker-compose.pilot.yml pull
   ```

4. **Run database migrations**
   - Migrations are applied automatically when the backend container starts, or
   - Run manually:
     ```bash
     docker compose exec backend sqlx migrate run
     ```
   - Check backend logs for migration success:
     ```bash
     docker compose logs backend --tail=50
     ```

5. **Restart services**
   ```bash
   docker compose up -d
   ```
   Or with the pilot profile:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.pilot.yml up -d
   ```

6. **Verify health**
   ```bash
   ./scripts/final-launch-smoke.sh
   ```
   Confirm all containers are running and the health endpoint responds.

---

## Pre-1.0 Warning

RustShare is currently pre-1.0. While we adhere to SemVer:

- **MINOR bumps (e.g., `0.2.x` → `0.3.0`) may include breaking changes.**
- **PATCH bumps (e.g., `0.2.1` → `0.2.2`) should be safe.**

**Recommendations:**

- Pin every production image to the release digest recorded by the release
  evidence; tags alone are not an installation contract.
- Read `CHANGELOG.md` and this upgrading guide before any MINOR upgrade.
- Test MINOR upgrades in a staging environment first.

---

## Database Migrations

The first supported release establishes a clean-install baseline. Start it
with an empty Elembra database and empty application object storage. Existing
pre-release POC databases are incompatible and are not upgraded automatically.
Do not point the first-release image at one; create a clean deployment as
described in [`scripts/elembra.sh`](../scripts/elembra.sh).

From this baseline onward, applied release migrations are immutable and
forward-only. The backend applies pending migrations at startup. SQLx checksum
errors and databases with unknown migration versions stop startup; do not edit
`_sqlx_migrations` or delete migration records to force an upgrade. Restore a
pre-upgrade backup to roll back.

CI installs the baseline into an empty PostgreSQL database, checks that a
second run is a no-op, rejects checksum drift, and tests upgrades from the
previous supported migration set. There is no supported alpha.5 or alpha.6 to
first-baseline upgrade path.

---

## Docker Compose Upgrade

### Standard stack

```bash
# 1. Backup
./scripts/backup-stack.sh --with-chat

# 2. Pull new images
docker compose pull

# 3. Recreate containers with new images
docker compose up -d

# 4. Verify
./scripts/final-launch-smoke.sh
```

### Pilot stack (pre-built image)

```bash
# 1. Backup
./scripts/backup-stack.sh --with-chat

# 2. Set the target image
export RUSTSHARE_BACKEND_IMAGE=ghcr.io/kubedoio/rustshare-backend@sha256:<release-digest>
export ELEMBRA_CHAT_OBSERVER_IMAGE=ghcr.io/kubedoio/rustshare-chat-observer@sha256:<release-digest>

# 3. Pull and recreate
docker compose -f docker-compose.yml -f docker-compose.pilot.yml pull
docker compose -f docker-compose.yml -f docker-compose.pilot.yml up -d

# 4. Verify
./scripts/final-launch-smoke.sh
```

---

## Rollback Procedure

If an upgrade fails or causes unexpected behavior:

1. **Stop the current stack**
   ```bash
   docker compose down
   ```

2. **Restore the previous image**
   - For standard stack: rebuild from the previous Git commit.
   - For pilot stack: restore the previous release's recorded image digest.

3. **Restart with the previous image**
   ```bash
   docker compose up -d
   ```
   Or for pilot:
   ```bash
   export RUSTSHARE_BACKEND_IMAGE=ghcr.io/kubedoio/rustshare-backend@sha256:<previous-release-digest>
   export ELEMBRA_CHAT_OBSERVER_IMAGE=ghcr.io/kubedoio/rustshare-chat-observer@sha256:<previous-release-digest>
   docker compose -f docker-compose.yml -f docker-compose.pilot.yml up -d
   ```

4. **If data corruption occurred, restore from backup**
   ```bash
   ./scripts/restore-stack.sh --with-chat ./backups/YYYYMMDDTHHMMSS
   ```
   Then run the post-restore smoke test:
   ```bash
   ./scripts/post-restore-smoke.sh
   ```

5. **Verify rollback**
   ```bash
   ./scripts/final-launch-smoke.sh
   ```

> **Forward-only migrations.** RustShare database migrations are **forward-only**:
> once a migration has been applied, the database is not guaranteed to work with
> the previous release's binary. Rolling back is **not** "start the old image
> against the same database volume". The supported rollback strategy is:
>
> 1. stop the current stack;
> 2. restore the **pre-upgrade PostgreSQL backup** (`scripts/restore-stack.sh`
>    replays the `postgres.sql.gz` bundle from `scripts/backup-stack.sh`);
> 3. restore the **object-storage snapshot** if the bundle contains one
>    (RustFS `/data` volume);
> 4. redeploy the **previous release** (rebuild from the previous Git tag, or
>    use the previous release's recorded immutable image digest);
> 5. run `scripts/final-launch-smoke.sh` to verify.
>
> Take a complete bundled-Chat backup (`./scripts/backup-stack.sh --with-chat`)
> before every upgrade so this path
> is always available.

---

## Breaking Changes

> This section documents known breaking changes by version. Because RustShare is pre-1.0, MINOR version bumps may require operator action.

| Version | Breaking Change | Migration Path |
|---------|-----------------|----------------|
| 0.7.0 | Mail reading is privacy-safe by default: remote images are **blocked** in message previews and imported message bodies unless the user opts in per message. Plaintext SMTP modes configured before the ban are **rejected** at send/test time. The **Mail module is disabled by default** — enable it in admin module settings before the Mail UI/API responds. Desktop WebSocket sync notifications (never wired up) were removed. Database migrations in this release are **forward-only** (see [Rollback Procedure](#rollback-procedure)). | Review `docs/runbooks/backup-restore.md` and take a backup before upgrading. No data migration action is required; migrations run automatically on first start. For SMTP, reconfigure any affected account to a supported TLS mode. Enable the Mail module in admin settings after upgrading. |
| 0.4.0 | No known breaking changes. | Follow the general upgrade steps and verify the deployment health check after restart. |
| — | — | — |

---

## Environment Variable Changes

> This section tracks new, removed, or renamed environment variables by version.

| Version | Change | Details |
|---------|--------|---------|
| 0.7.0 | New environment variables. | `RUSTSHARE_ALLOW_INTERNAL_MAIL_SERVERS` (default `false`) — allow IMAP/SMTP connections to internal/private servers (SSRF guard; off by default). `RUSTSHARE_MAIL_TLS_ACCEPT_INVALID_CERTS` — now defaults to `false`; explicitly set `true`, `1`, `yes`, or `on` together with the internal-server flag to accept invalid TLS certificates for internal mail servers only. Public destinations always verify. `RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET` (default `true`) — auto-create the object-storage bucket at startup. `RUSTSHARE_OBJECT_GC_*` and `RUSTSHARE_BLOB_LOCK_POOL_*` — safe blob garbage-collection operator controls (GC disabled by default). |
| 0.4.0 | No changes. | No new, removed, or renamed environment variables are required for this release. |
| — | — | — |
