#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TEMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TEMP_DIR}"' EXIT

mkdir -p "${TEMP_DIR}/bin" "${TEMP_DIR}/backup"
for file in postgres.sql.gz rustfs-data.tar.gz buzz-postgres.sql.gz buzz-rustfs-data.tar.gz; do
	: >"${TEMP_DIR}/backup/${file}"
done
printf '%s\n' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
gzip -c </dev/null >"${TEMP_DIR}/backup/rustfs-data.tar.gz"
printf '%s\n' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/buzz-postgres.sql.gz"
gzip -c </dev/null >"${TEMP_DIR}/backup/buzz-rustfs-data.tar.gz"
mkdir -p "${TEMP_DIR}/empty"
tar -czf "${TEMP_DIR}/backup/rustfs-data.tar.gz" -C "${TEMP_DIR}/empty" .
tar -czf "${TEMP_DIR}/backup/buzz-rustfs-data.tar.gz" -C "${TEMP_DIR}/empty" .

cat >"${TEMP_DIR}/bin/docker" <<'DOCKER'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"${DOCKER_CALLS_FILE}"
if [[ "$*" == *" -d postgres -v ON_ERROR_STOP=1" ]]; then
	if [[ "${TEST_FAIL_ROLE_PREFLIGHT:-false}" == true ]]; then
		exit 1
	fi
	printf '%s\n' "-- $*" >>"${DOCKER_SQL_FILE}"
	cat >>"${DOCKER_SQL_FILE}"
	elif [[ "$*" == *" psql -U "* && "$*" == *" -v ON_ERROR_STOP=1" ]]; then
	cat >/dev/null
fi
case "$*" in
	*" ps -q "*) echo fake-container ;;
	"inspect --format "*) echo healthy ;;
	esac
DOCKER
chmod +x "${TEMP_DIR}/bin/docker"

cat >"${TEMP_DIR}/base.yml" <<'YAML'
services:
  postgres: {image: postgres:16}
  rustfs: {image: rustfs/rustfs:latest}
  backend: {image: rustshare-backend:test}
  nginx: {image: nginx:alpine}
  buzz-postgres: {image: postgres:16}
  buzz-rustfs: {image: rustfs/rustfs:latest}
  buzz-redis: {image: redis:7}
  buzz-relay: {image: buzz-relay:test}
  chat-observer: {image: rustshare-observer:test}
YAML
cat >"${TEMP_DIR}/extra.yml" <<'YAML'
services:
  buzz-relay:
    image: ghcr.io/kubedoio/buzz-elembra@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
YAML
chmod 600 "${TEMP_DIR}/extra.yml"

export PATH="${TEMP_DIR}/bin:${PATH}"
export DOCKER_CALLS_FILE="${TEMP_DIR}/docker-calls"
export DOCKER_SQL_FILE="${TEMP_DIR}/docker-sql"
export COMPOSE_FILE="${TEMP_DIR}/base.yml"
export ELEMBRA_COMPOSE_EXTRA_FILE="${TEMP_DIR}/extra.yml"
export DRILL_PROJECT_NAME="elembra-restore-compose-test"
export BUZZ_POSTGRES_SERVICE=buzz-postgres BUZZ_RUSTFS_SERVICE=buzz-rustfs

"${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup"

compose_calls="$(grep '^compose ' "${DOCKER_CALLS_FILE}")"
[[ -n "${compose_calls}" ]] || { echo "Restore did not call Docker Compose." >&2; exit 1; }
while IFS= read -r invocation; do
	if [[ "${invocation}" != *"-f ${TEMP_DIR}/extra.yml"* ]]; then
		echo "A restore Compose invocation omitted ELEMBRA_COMPOSE_EXTRA_FILE: ${invocation}" >&2
		exit 1
	fi
	if [[ "${invocation}" != *"-f docker-compose.dogfood.yml"* ]]; then
		echo "A restore Compose invocation omitted the dogfood network config: ${invocation}" >&2
		exit 1
	fi
done <<<"${compose_calls}"
if grep -Eq 'psql -U .* -d postgres -v ON_ERROR_STOP=1$' "${DOCKER_CALLS_FILE}"; then
	echo "A pre-migration backup unexpectedly provisioned the audit role." >&2
	exit 1
fi

printf '%s\n' 'COPY public.example (value) FROM stdin;' 'CREATE SCHEMA audit_maintenance;' '\.' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
: >"${DOCKER_CALLS_FILE}"
"${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup"
if grep -Eq 'psql -U .* -d postgres -v ON_ERROR_STOP=1$' "${DOCKER_CALLS_FILE}"; then
	echo "A schema statement inside a COPY row unexpectedly provisioned the audit role." >&2
	exit 1
fi

: >"${DOCKER_CALLS_FILE}"
"${ROOT}/scripts/restore-stack.sh" "${TEMP_DIR}/backup"
grep -q '^compose ' "${DOCKER_CALLS_FILE}" || {
	echo "A normal-mode restore did not call Docker Compose." >&2
	exit 1
}
if grep -Fq 'docker-compose.alpha.yml' "${DOCKER_CALLS_FILE}"; then
	echo "A normal-mode restore unexpectedly enabled chat services." >&2
	exit 1
fi

printf '%s\n' 'payload' >"${TEMP_DIR}/payload"
tar -czf "${TEMP_DIR}/complete.tar.gz" -C "${TEMP_DIR}" payload
gzip -dc "${TEMP_DIR}/complete.tar.gz" | head -c 512 | gzip -c >"${TEMP_DIR}/backup/rustfs-data.tar.gz"
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "A truncated normal-mode RustFS tar unexpectedly passed restore preflight." >&2
	exit 1
fi
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "A truncated normal-mode RustFS tar stopped services or modified the database." >&2
	exit 1
fi
tar -czf "${TEMP_DIR}/backup/rustfs-data.tar.gz" -C "${TEMP_DIR}/empty" .

printf '%s\n' 'CREATE SCHEMA audit_maintenance;' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
: >"${DOCKER_CALLS_FILE}"
: >"${DOCKER_SQL_FILE}"
"${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup"
preflight_line="$(grep -nE 'psql -U .* -d postgres -v ON_ERROR_STOP=1$' "${DOCKER_CALLS_FILE}" | head -n1 | cut -d: -f1)"
stop_line="$(grep -nF 'stop backend nginx' "${DOCKER_CALLS_FILE}" | head -n1 | cut -d: -f1)"
drop_line="$(grep -nF 'DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}" | head -n1 | cut -d: -f1)"
[[ -n "${preflight_line}" && -n "${stop_line}" && -n "${drop_line}" && "${preflight_line}" -lt "${stop_line}" && "${preflight_line}" -lt "${drop_line}" ]] || {
	echo "Audit role preflight did not precede stopping traffic and replacing the database." >&2
	exit 1
}
grep -Fq 'CREATE ROLE rustshare_audit_maintainer' "${DOCKER_SQL_FILE}"
grep -Fq 'rustshare audit maintenance role v1' "${DOCKER_SQL_FILE}"
grep -Fq "WHERE rolname = current_user AND rolsuper" "${ROOT}/scripts/provision-audit-maintainer-role.sql"

printf '%s\n' 'SELECT 1;' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "An incomplete SQL dump unexpectedly passed restore preflight." >&2
	exit 1
fi
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "An incomplete SQL dump stopped services or modified the database." >&2
	exit 1
fi

printf '%s\n' '-- PostgreSQL database dump complete' 'SELECT 1;' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "SQL after the dump-complete marker unexpectedly passed restore preflight." >&2
	exit 1
fi
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "SQL after the dump-complete marker stopped services or modified the database." >&2
	exit 1
fi

printf '%s\n' 'COPY public.example (value) FROM stdin;' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "A dump marker inside an unterminated COPY block unexpectedly passed preflight." >&2
	exit 1
fi
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "An unterminated COPY dump stopped services or modified the database." >&2
	exit 1
fi

printf '%s\n' 'COPY public.example (value) FROM stdin;' '-- PostgreSQL database dump complete' '\.' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
printf '%s\n' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/buzz-postgres.sql.gz"
: >"${DOCKER_CALLS_FILE}"
"${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null
grep -Fq 'stop backend nginx' "${DOCKER_CALLS_FILE}" || {
	echo "A complete COPY block with a marker row was rejected." >&2
	exit 1
}

printf '%s\n' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
printf '%s\n' 'payload' >"${TEMP_DIR}/payload"
tar -czf "${TEMP_DIR}/complete.tar.gz" -C "${TEMP_DIR}" payload
gzip -dc "${TEMP_DIR}/complete.tar.gz" | head -c 512 | gzip -c >"${TEMP_DIR}/backup/rustfs-data.tar.gz"
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "A truncated RustFS tar unexpectedly passed restore preflight." >&2
	exit 1
fi
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "A truncated RustFS tar stopped services or modified the database." >&2
	exit 1
fi

python3 - "${TEMP_DIR}/backup/rustfs-data.tar.gz" <<'PYTHON'
import gzip
import io
import sys
import tarfile

raw = io.BytesIO()
with tarfile.open(fileobj=raw, mode="w") as archive:
    root = tarfile.TarInfo(".")
    root.type = tarfile.DIRTYPE
    archive.addfile(root)
    payload = b"payload"
    entry = tarfile.TarInfo("payload")
    entry.size = len(payload)
    archive.addfile(entry, io.BytesIO(payload))
# Keep both complete entries, including the payload's padded data block, but no tar trailer.
with open(sys.argv[1], "wb") as compressed:
    with gzip.GzipFile(fileobj=compressed, mode="wb") as output:
        output.write(raw.getvalue()[:1536])
PYTHON
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "A tar truncated at a complete entry boundary unexpectedly passed preflight." >&2
	exit 1
fi
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "An entry-boundary truncated tar stopped services or modified the database." >&2
	exit 1
fi

mkdir -p "${TEMP_DIR}/tmp"
export TMPDIR="${TEMP_DIR}/tmp"
python3 - "${TEMP_DIR}/backup/rustfs-data.tar.gz" <<'PYTHON'
import io
import sys
import tarfile

with tarfile.open(sys.argv[1], "w:gz") as archive:
    entry = tarfile.TarInfo("../escaped")
    entry.size = 1
    archive.addfile(entry, io.BytesIO(b"x"))
PYTHON
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "A RustFS tar with a parent path unexpectedly passed restore preflight." >&2
	exit 1
fi
if [[ -e "${TEMP_DIR}/tmp/escaped" ]] || grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "A parent-path RustFS tar escaped staging or modified the database." >&2
	exit 1
fi

python3 - "${TEMP_DIR}/backup/rustfs-data.tar.gz" <<'PYTHON'
import io
import sys
import tarfile

with tarfile.open(sys.argv[1], "w:gz") as archive:
    link = tarfile.TarInfo("escape")
    link.type = tarfile.SYMTYPE
    link.linkname = "../"
    archive.addfile(link)
    entry = tarfile.TarInfo("escape/escaped")
    entry.size = 1
    archive.addfile(entry, io.BytesIO(b"x"))
PYTHON
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "A symlink RustFS tar unexpectedly passed restore preflight." >&2
	exit 1
fi
if [[ -e "${TEMP_DIR}/tmp/escaped" ]] || grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "A symlink RustFS tar escaped staging or modified the database." >&2
	exit 1
fi

python3 - "${TEMP_DIR}/backup/rustfs-data.tar.gz" <<'PYTHON'
import io
import sys
import tarfile

with tarfile.open(sys.argv[1], "w:gz") as archive:
    for name in ("conflict", "conflict/child"):
        entry = tarfile.TarInfo(name)
        entry.size = 1
        archive.addfile(entry, io.BytesIO(b"x"))
PYTHON
: >"${DOCKER_CALLS_FILE}"
if "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1; then
	echo "A conflicting RustFS tar unexpectedly passed restore preflight." >&2
	exit 1
fi
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "A conflicting RustFS tar stopped services or modified the database." >&2
	exit 1
fi

printf '%s\n' 'CREATE SCHEMA audit_maintenance;' '-- PostgreSQL database dump complete' | gzip -c >"${TEMP_DIR}/backup/postgres.sql.gz"
tar -czf "${TEMP_DIR}/backup/rustfs-data.tar.gz" -C "${TEMP_DIR}/empty" .
tar -czf "${TEMP_DIR}/backup/buzz-rustfs-data.tar.gz" -C "${TEMP_DIR}/empty" .
: >"${DOCKER_CALLS_FILE}"
TEST_FAIL_ROLE_PREFLIGHT=true "${ROOT}/scripts/restore-stack.sh" --with-chat "${TEMP_DIR}/backup" >/dev/null 2>&1 && {
	echo "A failed audit-role preflight unexpectedly proceeded." >&2
	exit 1
}
grep -Eq 'psql -U .* -d postgres -v ON_ERROR_STOP=1$' "${DOCKER_CALLS_FILE}" || {
	echo "The failing audit-role preflight did not invoke PostgreSQL." >&2
	exit 1
}
if grep -Eq 'stop |DROP DATABASE IF EXISTS' "${DOCKER_CALLS_FILE}"; then
	echo "A failed audit-role preflight stopped services or modified the database." >&2
	exit 1
fi
if grep -Eq '^run ' "${DOCKER_CALLS_FILE}"; then
	echo "A failed audit-role preflight started a restore helper that could replace storage data." >&2
	exit 1
fi
echo "All restore Compose calls preserved dogfood networking and the explicit extra file."
