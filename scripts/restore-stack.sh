#!/usr/bin/env bash

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
# Pinned multi-architecture helper used only for RustFS volume restores.
ARCHIVE_HELPER_IMAGE="alpine@sha256:ce64758a109eb420d874a118f87920e625e12d3634e03b4a5573fd9f6e5d3507"

usage() {
	cat <<'EOF'
Usage: scripts/restore-stack.sh [--with-chat] <backup_dir>

Restores a Rustshare backup bundle created by scripts/backup-stack.sh.

This command will:
1. stop backend and nginx
2. recreate the PostgreSQL database from `postgres.sql.gz`
3. replace the RustFS data volume contents from `rustfs-data.tar.gz`
4. restart rustfs, backend, and nginx

Pass `--with-chat` to restore the complete bundled Alpha backup, including
Buzz PostgreSQL and dedicated Buzz RustFS state. Deployment secrets remain
external and must be restored separately; never regenerate them during a
restore.

Environment overrides:
- COMPOSE_FILE (optional explicit Compose file list, separated by `:`)
- POSTGRES_SERVICE (default: postgres)
- POSTGRES_DB (default: rustshare)
- POSTGRES_USER (default: rustshare)
- RUSTFS_SERVICE (default: rustfs)
- BACKEND_SERVICE (default: backend)
- EDGE_SERVICE (default: nginx)

Python 3 is required for safe RustFS archive preflight.
EOF
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" || $# -lt 1 ]]; then
	usage
	exit $(( $# < 1 ))
fi

WITH_CHAT=false
if [[ "${1:-}" == "--with-chat" ]]; then
	WITH_CHAT=true
	shift
fi

if [[ $# -lt 1 ]]; then
	usage
	exit 1
fi

require_file() {
	local file="$1"
	if [[ ! -f "${file}" ]]; then
		echo "Required backup artifact missing: ${file}" >&2
		exit 1
	fi
}

wait_for_healthy() {
	local service="$1"
	local timeout_seconds="${2:-60}"
	local container_id
	local started_at
	local health_status

	started_at="$(date +%s)"
	while true; do
		container_id="$(compose ps -q "${service}")"
		if [[ -z "${container_id}" ]]; then
			if (( $(date +%s) - started_at >= timeout_seconds )); then
				echo "Could not determine container ID for service '${service}'." >&2
			compose ps >&2 || true
			compose logs --tail=200 "${service}" >&2 || true
				exit 1
			fi

			sleep 2
			continue
		fi

		health_status="$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "${container_id}")"
		if [[ "${health_status}" == "healthy" || "${health_status}" == "running" ]]; then
			return
		fi

		if (( $(date +%s) - started_at >= timeout_seconds )); then
			echo "Service '${service}' did not become healthy within ${timeout_seconds}s." >&2
			compose ps >&2 || true
			compose logs --tail=200 "${service}" >&2 || true
			exit 1
		fi

		sleep 2
	done
}

BACKUP_DIR="$(cd "$1" && pwd)"
POSTGRES_SERVICE="${POSTGRES_SERVICE:-postgres}"
POSTGRES_DB="${POSTGRES_DB:-rustshare}"
POSTGRES_USER="${POSTGRES_USER:-rustshare}"
RUSTFS_SERVICE="${RUSTFS_SERVICE:-rustfs}"
BACKEND_SERVICE="${BACKEND_SERVICE:-backend}"
EDGE_SERVICE="${EDGE_SERVICE:-nginx}"

cd "${PROJECT_ROOT}"

if [[ -f .env && -z "${COMPOSE_FILE:-}" ]]; then
	# shellcheck disable=SC1091
	set -a
	. ./.env
	set +a
fi
if [[ "${WITH_CHAT}" == true ]]; then
	# shellcheck disable=SC1091
	set -a
	. ./config/buzz-compatibility.env
	if [[ -f .elembra/chat.env ]]; then
		# shellcheck disable=SC1091
		. ./.elembra/chat.env
	fi
	set +a
	BUZZ_POSTGRES_SERVICE="${BUZZ_POSTGRES_SERVICE:-buzz-postgres}"
	BUZZ_RUSTFS_SERVICE="${BUZZ_RUSTFS_SERVICE:-buzz-rustfs}"
fi

compose() {
	local files=()
	if [[ -n "${COMPOSE_FILE:-}" ]]; then
		local compose_file
		local separator="${COMPOSE_PATH_SEPARATOR:-:}"
		local -a compose_files=()
		IFS="${separator}" read -r -a compose_files <<<"${COMPOSE_FILE}"
		for compose_file in "${compose_files[@]}"; do
			files+=(-f "${compose_file}")
		done
	else
		files=(-f docker-compose.yml)
		if [[ "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == "release" ]]; then
			files+=(-f docker-compose.prod.yml)
		fi
	fi
	if [[ "${WITH_CHAT}" == true ]]; then
		files+=(-f docker-compose.alpha.yml -f docker-compose.dogfood.yml)
	fi
	if [[ -z "${COMPOSE_FILE:-}" && "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == "release" ]]; then
		files+=(-f docker-compose.pilot.yml)
	fi
	if [[ "${WITH_CHAT}" == true && -n "${ELEMBRA_COMPOSE_EXTRA_FILE:-}" ]]; then
		files+=(-f "${ELEMBRA_COMPOSE_EXTRA_FILE}")
	fi
	if [[ "${WITH_CHAT}" == true ]]; then
		docker compose "${files[@]}" --profile chat "$@"
	else
		docker compose "${files[@]}" "$@"
	fi
}

require_file "${BACKUP_DIR}/postgres.sql.gz"
require_file "${BACKUP_DIR}/rustfs-data.tar.gz"

if [[ "${WITH_CHAT}" == true ]]; then
	require_file "${BACKUP_DIR}/buzz-postgres.sql.gz"
	require_file "${BACKUP_DIR}/buzz-rustfs-data.tar.gz"
fi

archives=("${BACKUP_DIR}/postgres.sql.gz" "${BACKUP_DIR}/rustfs-data.tar.gz")
if [[ "${WITH_CHAT}" == true ]]; then
	archives+=("${BACKUP_DIR}/buzz-postgres.sql.gz" "${BACKUP_DIR}/buzz-rustfs-data.tar.gz")
fi
for archive in "${archives[@]}"; do
	if ! gzip -t "${archive}"; then
		echo "Backup archive is corrupt or truncated: ${archive}" >&2
		exit 1
	fi
done
tar_archives=("${BACKUP_DIR}/rustfs-data.tar.gz")
if [[ "${WITH_CHAT}" == true ]]; then
	tar_archives+=("${BACKUP_DIR}/buzz-rustfs-data.tar.gz")
fi
staging_root="$(mktemp -d "${TMPDIR:-/tmp}/rustshare-restore.XXXXXX")"
staging_dir="${staging_root}/contents"
mkdir "${staging_dir}"
trap 'rm -rf -- "${staging_root}"' EXIT
trap 'exit 1' HUP INT TERM
if ! command -v python3 >/dev/null 2>&1; then
	echo "Python 3 is required to validate RustFS backup archives." >&2
	exit 1
fi
for archive in "${tar_archives[@]}"; do
	if ! python3 - "${archive}" <<'PYTHON'
import pathlib
import sys
import tarfile

try:
    with tarfile.open(sys.argv[1], "r:gz") as bundle:
        for member in bundle:
            path = pathlib.PurePosixPath(member.name)
            if path.is_absolute() or ".." in path.parts:
                raise ValueError(f"unsafe archive path: {member.name!r}")
            if not (member.isdir() or member.isfile()):
                raise ValueError(f"unsupported archive entry: {member.name!r}")
        bundle.fileobj.seek(bundle.offset)
        trailer = bundle.fileobj.read()
        if len(trailer) < 1024 or any(trailer):
            raise ValueError("missing or invalid tar end-of-archive blocks")
except (OSError, tarfile.TarError, ValueError) as error:
    print(f"Backup tar archive contains an unsafe entry: {error}", file=sys.stderr)
    raise SystemExit(1)
PYTHON
	then
		echo "Backup tar archive is unsafe: ${archive}" >&2
		exit 1
	fi
	if ! tar -xzf "${archive}" --no-same-owner --no-same-permissions -C "${staging_dir}"; then
		echo "Backup tar archive is invalid or truncated: ${archive}" >&2
		exit 1
	fi
	find "${staging_dir}" -mindepth 1 -delete
	chmod 700 "${staging_dir}"
done

if ! gzip -dc "${BACKUP_DIR}/postgres.sql.gz" | awk '
    /^COPY .* FROM stdin;$/ { if (found) invalid = 1; in_copy = 1; next }
    in_copy { if ($0 == "\\.") in_copy = 0; next }
    $0 == "-- PostgreSQL database dump complete" { if (found) invalid = 1; found = 1; next }
    found && $0 != "" && $0 != "--" && $0 !~ /^\\unrestrict [[:alnum:]_+\/=.-]+$/ { invalid = 1 }
    END { exit !(found && !invalid && !in_copy) }
'; then
	echo "PostgreSQL backup is incomplete: ${BACKUP_DIR}/postgres.sql.gz" >&2
	exit 1
fi
if [[ "${WITH_CHAT}" == true ]]; then
	if ! gzip -dc "${BACKUP_DIR}/buzz-postgres.sql.gz" | awk '
        /^COPY .* FROM stdin;$/ { if (found) invalid = 1; in_copy = 1; next }
        in_copy { if ($0 == "\\.") in_copy = 0; next }
        $0 == "-- PostgreSQL database dump complete" { if (found) invalid = 1; found = 1; next }
        found && $0 != "" && $0 != "--" && $0 !~ /^\\unrestrict [[:alnum:]_+\/=.-]+$/ { invalid = 1 }
        END { exit !(found && !invalid && !in_copy) }
    '; then
		echo "PostgreSQL backup is incomplete: ${BACKUP_DIR}/buzz-postgres.sql.gz" >&2
		exit 1
	fi
fi

if gzip -dc "${BACKUP_DIR}/postgres.sql.gz" | awk '
    /^COPY .* FROM stdin;$/ { in_copy = 1; next }
    in_copy { if ($0 == "\\.") in_copy = 0; next }
    $0 == "CREATE SCHEMA audit_maintenance;" { found = 1 }
    END { exit !found }
'; then
	echo "Verifying audit maintenance role before stopping application traffic..."
	compose up -d "${POSTGRES_SERVICE}"
	wait_for_healthy "${POSTGRES_SERVICE}"
	compose exec -T "${POSTGRES_SERVICE}" \
		psql -U "${POSTGRES_USER}" -d postgres -v ON_ERROR_STOP=1 \
		<"${PROJECT_ROOT}/scripts/provision-audit-maintainer-role.sql"
fi

echo "Stopping application traffic..."
compose stop "${BACKEND_SERVICE}" "${EDGE_SERVICE}" >/dev/null 2>&1 || true
if [[ "${WITH_CHAT}" == true ]]; then
	# Stop every writer before restoring either Buzz store. In particular, the
	# relay shares the backend network namespace in the bundled topology.
	# Redis is also stopped so cache/pubsub state cannot outlive the restored
	# Buzz PostgreSQL snapshot.
	compose stop buzz-relay chat-observer buzz-redis >/dev/null 2>&1 || true
fi

echo "Starting core services..."
if [[ "${WITH_CHAT}" == true ]]; then
	compose up -d "${POSTGRES_SERVICE}" "${RUSTFS_SERVICE}" \
		"${BUZZ_POSTGRES_SERVICE}" "${BUZZ_RUSTFS_SERVICE}"
else
	compose up -d "${POSTGRES_SERVICE}" "${RUSTFS_SERVICE}"
fi
wait_for_healthy "${POSTGRES_SERVICE}"
wait_for_healthy "${RUSTFS_SERVICE}"
if [[ "${WITH_CHAT}" == true ]]; then
	wait_for_healthy "${BUZZ_POSTGRES_SERVICE}"
	wait_for_healthy "${BUZZ_RUSTFS_SERVICE}"
fi

echo "Restoring PostgreSQL database..."
compose exec -T "${POSTGRES_SERVICE}" \
	psql -U "${POSTGRES_USER}" -d postgres -v ON_ERROR_STOP=1 \
	-c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '${POSTGRES_DB}' AND pid <> pg_backend_pid();" \
	-c "DROP DATABASE IF EXISTS \"${POSTGRES_DB}\";" \
	-c "CREATE DATABASE \"${POSTGRES_DB}\";"

gunzip -c "${BACKUP_DIR}/postgres.sql.gz" | compose exec -T "${POSTGRES_SERVICE}" \
	psql -U "${POSTGRES_USER}" -d "${POSTGRES_DB}" -v ON_ERROR_STOP=1

echo "Restoring RustFS volume snapshot..."
RUSTFS_CONTAINER_ID="$(compose ps -q "${RUSTFS_SERVICE}")"
if [[ -z "${RUSTFS_CONTAINER_ID}" ]]; then
	echo "Could not determine RustFS container ID." >&2
	exit 1
fi

RUSTFS_VOLUME_NAME="$(docker inspect --format '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}' "${RUSTFS_CONTAINER_ID}")"
if [[ -z "${RUSTFS_VOLUME_NAME}" ]]; then
	echo "Could not determine RustFS data volume name." >&2
	exit 1
fi

compose stop "${RUSTFS_SERVICE}"

docker run --rm -i \
	-v "${RUSTFS_VOLUME_NAME}:/data" \
	"${ARCHIVE_HELPER_IMAGE}" \
	sh -lc 'rm -rf /data/* /data/.[!.]* /data/..?* 2>/dev/null || true; tar -xzf - -C /data' \
	<"${BACKUP_DIR}/rustfs-data.tar.gz"

if [[ "${WITH_CHAT}" == true ]]; then
	echo "Restoring Buzz PostgreSQL database..."
	compose exec -T "${BUZZ_POSTGRES_SERVICE}" \
		psql -U buzz -d postgres -v ON_ERROR_STOP=1 \
		-c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = 'buzz' AND pid <> pg_backend_pid();" \
		-c 'DROP DATABASE IF EXISTS buzz;' \
		-c 'CREATE DATABASE buzz;'
	gunzip -c "${BACKUP_DIR}/buzz-postgres.sql.gz" | compose exec -T "${BUZZ_POSTGRES_SERVICE}" \
		psql -U buzz -d buzz -v ON_ERROR_STOP=1

	echo "Restoring dedicated Buzz RustFS volume snapshot..."
	BUZZ_RUSTFS_CONTAINER_ID="$(compose ps -q "${BUZZ_RUSTFS_SERVICE}")"
	if [[ -z "${BUZZ_RUSTFS_CONTAINER_ID}" ]]; then
		echo "Could not determine Buzz RustFS container ID." >&2
		exit 1
	fi
	BUZZ_RUSTFS_VOLUME_NAME="$(docker inspect --format '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}' "${BUZZ_RUSTFS_CONTAINER_ID}")"
	if [[ -z "${BUZZ_RUSTFS_VOLUME_NAME}" ]]; then
		echo "Could not determine Buzz RustFS data volume name." >&2
		exit 1
	fi
	compose stop "${BUZZ_RUSTFS_SERVICE}"
	docker run --rm -i \
		-v "${BUZZ_RUSTFS_VOLUME_NAME}:/data" \
		"${ARCHIVE_HELPER_IMAGE}" \
		sh -lc 'rm -rf /data/* /data/.[!.]* /data/..?* 2>/dev/null || true; tar -xzf - -C /data' \
		<"${BACKUP_DIR}/buzz-rustfs-data.tar.gz"
fi

echo "Restarting services..."
if [[ "${WITH_CHAT}" == true ]]; then
	compose --profile chat up -d
else
	compose up -d "${RUSTFS_SERVICE}" "${BACKEND_SERVICE}" "${EDGE_SERVICE}"
fi
wait_for_healthy "${RUSTFS_SERVICE}"
wait_for_healthy "${BACKEND_SERVICE}"
wait_for_healthy "${EDGE_SERVICE}"
if [[ "${WITH_CHAT}" == true ]]; then
	wait_for_healthy buzz-redis
	wait_for_healthy buzz-relay
	wait_for_healthy chat-observer
fi

echo "Restore completed from ${BACKUP_DIR}"
