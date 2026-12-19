#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUN_ID="public-share-${BASHPID}-${RANDOM}"
RUN_DIR="$(mktemp -d "${TMPDIR:-/tmp}/rustshare-public-share.XXXXXX")"
PROJECT="rustshare-${RUN_ID}"
PORT_BASE="$((20000 + RANDOM % 20000))"
PUBLIC_PORT="$((PORT_BASE + 4))"
QUALIFICATION_MODE="${PUBLIC_SHARE_QUALIFICATION_MODE:-false}"
[[ "$QUALIFICATION_MODE" == true || "$QUALIFICATION_MODE" == false ]] || {
	echo "PUBLIC_SHARE_QUALIFICATION_MODE must be exactly true or false" >&2
	exit 2
}
BACKEND_IMAGE="rustshare-backend:${RUN_ID}"
ENV_FILE="$RUN_DIR/compose.env"
OVERRIDE_FILE="$RUN_DIR/compose.override.yml"
EVIDENCE="$RUN_DIR/evidence.json"
cleanup() {
	local result=$?
	local cleanup_status=0
	trap - EXIT
	if [[ -f "$ENV_FILE" && -f "$OVERRIDE_FILE" ]]; then
		docker compose -p "$PROJECT" --env-file "$ENV_FILE" -f "$ROOT/docker-compose.restore-drill.yml" -f "$OVERRIDE_FILE" down -v --remove-orphans >/dev/null || cleanup_status=1
	fi
	if [[ "${KEEP_PUBLIC_SHARE_EVIDENCE:-}" == "1" && -f "$EVIDENCE" ]]; then
		install -m 600 "$EVIDENCE" "${PUBLIC_SHARE_EVIDENCE_DEST:-$ROOT/public-share-evidence.json}"
	fi
	if (( cleanup_status == 0 )); then
		rm -rf "$RUN_DIR"
	else
		printf 'Synthetic stack teardown failed; recovery files: %s (Compose project: %s)\n' "$RUN_DIR" "$PROJECT" >&2
		result=1
	fi
	exit "$result"
}
trap cleanup EXIT

if [[ "$QUALIFICATION_MODE" == "true" ]]; then
	: "${PUBLIC_SHARE_CANDIDATE_IMAGE:?Set a digest-pinned backend image}"
	: "${PUBLIC_SHARE_EXPECTED_SOURCE_SHA:?Set the expected source revision}"
	: "${PUBLIC_SHARE_EXPECTED_VERSION:?Set the expected image version}"
	[[ "$PUBLIC_SHARE_CANDIDATE_IMAGE" =~ ^[^[:space:]@]+@sha256:[0-9a-f]{64}$ ]] || { echo "Candidate backend image must be pinned by sha256 digest" >&2; exit 1; }
	BACKEND_IMAGE="$PUBLIC_SHARE_CANDIDATE_IMAGE"
	IMAGE_ID="$(docker image inspect "$BACKEND_IMAGE" --format '{{.Id}}')"
	IMAGE_DIGESTS="$(docker image inspect "$BACKEND_IMAGE" --format '{{json .RepoDigests}}')"
	IMAGE_REVISION="$(docker image inspect "$BACKEND_IMAGE" --format '{{index .Config.Labels "org.opencontainers.image.revision"}}')"
	IMAGE_VERSION="$(docker image inspect "$BACKEND_IMAGE" --format '{{index .Config.Labels "org.opencontainers.image.version"}}')"
	[[ "$IMAGE_DIGESTS" == *"${BACKEND_IMAGE##*@}"* && "$IMAGE_REVISION" == "$PUBLIC_SHARE_EXPECTED_SOURCE_SHA" && "$IMAGE_VERSION" == "$PUBLIC_SHARE_EXPECTED_VERSION" ]] || { echo "Candidate backend image digest or OCI identity mismatch" >&2; exit 1; }
fi

python3 - "$ENV_FILE" "$PORT_BASE" "$RUN_ID" "$BACKEND_IMAGE" <<'PY'
import base64, secrets, sys
path, port = sys.argv[1], int(sys.argv[2])
rustfs_password = secrets.token_urlsafe(32)
values = {
    'POSTGRES_PASSWORD': secrets.token_urlsafe(32),
    'RUSTFS_ROOT_USER': 'rustshare',
    'RUSTFS_ROOT_PASSWORD': rustfs_password,
    'AWS_ACCESS_KEY_ID': 'rustshare',
    'AWS_SECRET_ACCESS_KEY': rustfs_password,
    'JWT_SECRET': secrets.token_urlsafe(48),
    'RUSTSHARE_SECRET_ENCRYPTION_KEY': base64.b64encode(secrets.token_bytes(32)).decode(),
    'RUSTSHARE_CHAT_WEBHOOK_SECRET': secrets.token_urlsafe(32),
    'RUSTSHARE_ADMIN_PASSWORD': secrets.token_urlsafe(24),
    'RUSTSHARE_DEMO_VIEWER_PASSWORD': secrets.token_urlsafe(24),
    'RUSTSHARE_PUBLIC_URL': f'http://127.0.0.1:{port + 4}',
    'RUSTSHARE_BACKEND_IMAGE': sys.argv[4],
    'RESTORE_DRILL_POSTGRES_HOST_PORT': str(port),
    'RESTORE_DRILL_RUSTFS_HOST_PORT': str(port + 1),
    'RESTORE_DRILL_RUSTFS_CONSOLE_HOST_PORT': str(port + 2),
    'RESTORE_DRILL_BACKEND_HOST_PORT': str(port + 3),
    'RESTORE_DRILL_NGINX_HOST_PORT': str(port + 4),
}
values['DATABASE_URL'] = f"postgres://rustshare:{values['POSTGRES_PASSWORD']}@postgres:5432/rustshare"
values['RUSTSHARE_RATE_LIMIT_SHARE_SESSION_PER_MINUTE'] = '100'
with open(path, 'w') as f:
    for key, value in values.items(): f.write(f'{key}={value}\n')
PY

cat >"$OVERRIDE_FILE" <<'YAML'
services:
  backend:
    environment:
      RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET: "true"
YAML

if [[ "$QUALIFICATION_MODE" != "true" ]]; then
	docker compose -p "$PROJECT" --env-file "$ENV_FILE" -f "$ROOT/docker-compose.yml" -f "$ROOT/docker-compose.restore-drill.yml" build backend
fi
docker compose -p "$PROJECT" --env-file "$ENV_FILE" -f "$ROOT/docker-compose.restore-drill.yml" -f "$OVERRIDE_FILE" up -d --wait
if [[ "$QUALIFICATION_MODE" == "true" ]]; then
	CONTAINER_ID="$(docker compose -p "$PROJECT" --env-file "$ENV_FILE" -f "$ROOT/docker-compose.restore-drill.yml" -f "$OVERRIDE_FILE" ps -q backend)"
	RUNNING_IMAGE_ID="$(docker inspect "$CONTAINER_ID" --format '{{.Image}}')"
	[[ -n "$CONTAINER_ID" && "$RUNNING_IMAGE_ID" == "$IMAGE_ID" ]] || { echo "Running backend image identity mismatch" >&2; exit 1; }
	printf '{"backend_image":"%s","backend_digest":"%s","source_sha":"%s","version":"%s"}\n' "$BACKEND_IMAGE" "${BACKEND_IMAGE##*@}" "$IMAGE_REVISION" "$IMAGE_VERSION" >"$RUN_DIR/image-identity.json"
fi
set -a
source "$ENV_FILE"
set +a
export E2E_BASE_URL="http://127.0.0.1:$PUBLIC_PORT"
export ADMIN_EMAIL=admin@localhost
export ADMIN_PASSWORD="$RUSTSHARE_ADMIN_PASSWORD"
export PUBLIC_SHARE_EVIDENCE="$EVIDENCE"
export PUBLIC_SHARE_COMPOSE_PROJECT="$PROJECT"
export PUBLIC_SHARE_COMPOSE_ENV="$ENV_FILE"
export PUBLIC_SHARE_COMPOSE_OVERRIDE="$OVERRIDE_FILE"
export PUBLIC_SHARE_REPO_ROOT="$ROOT"
if [[ "$QUALIFICATION_MODE" == "true" ]]; then
	export PUBLIC_SHARE_IMAGE_IDENTITY="$RUN_DIR/image-identity.json"
fi
npm --prefix "$ROOT/frontend" run test:e2e -- tests/public-share-installed.e2e.ts --reporter=line
