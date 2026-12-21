#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: $0 <deployment-bundle.tar.gz> <evidence-directory>" >&2
}
[[ $# == 2 ]] || { usage; exit 2; }
archive="$(realpath "$1")"
evidence="$(mkdir -p "$2" && cd "$2" && pwd)"
chmod 700 "$evidence"
for command in docker tar sha256sum python3; do command -v "$command" >/dev/null || { echo "Missing command: $command" >&2; exit 1; }; done
[[ -f "${archive}.sha256" ]] || { echo "Missing adjacent bundle checksum: ${archive}.sha256" >&2; exit 1; }
(cd "$(dirname "$archive")" && sha256sum --check --strict "$(basename "${archive}.sha256")")

work="$(mktemp -d "${TMPDIR:-/tmp}/rustshare-installed.XXXXXX")"
chmod 700 "$work"
project="rustshare-installed-$(python3 -c 'import secrets; print(secrets.token_hex(5))')"
started=false
cleanup() {
  rc=$?
  if [[ "$started" == true ]]; then
    (cd "$bundle" && docker compose --project-name "$project" -f docker-compose.yml -f docker-compose.prod.yml -f docker-compose.alpha.yml -f docker-compose.dogfood.yml -f docker-compose.pilot.yml down -v --remove-orphans) >/dev/null 2>&1 || rc=1
  fi
  rm -rf -- "$work"
  exit "$rc"
}
trap cleanup EXIT
python3 - "$archive" "$work" <<'PY'
import pathlib, subprocess, sys, tarfile
archive, destination = map(pathlib.Path, sys.argv[1:])
with tarfile.open(archive, "r:gz") as bundle:
    members = bundle.getmembers()
    root = pathlib.PurePosixPath(members[0].name).parts[0] if members else ""
    if not root or any(pathlib.PurePosixPath(m.name).is_absolute() or ".." in pathlib.PurePosixPath(m.name).parts for m in members):
        raise SystemExit("Unsafe deployment bundle archive paths")
    bundle.extractall(destination, filter="data")
print(destination / root)
PY
bundle="$(find "$work" -mindepth 1 -maxdepth 1 -type d -print -quit)"
[[ -n "$bundle" && -x "$bundle/scripts/verify-installed-release-bundle.sh" ]] || { echo "Archive is not a supported release bundle." >&2; exit 1; }
identity="$($bundle/scripts/verify-installed-release-bundle.sh "$bundle")"
printf '%s\n' "$identity" >"$evidence/image-identity.env"
backend="$(sed -n 's/^RUSTSHARE_BACKEND_IMAGE=//p' "$bundle/RELEASE-MANIFEST.env")"
observer="$(sed -n 's/^ELEMBRA_CHAT_OBSERVER_IMAGE=//p' "$bundle/RELEASE-MANIFEST.env")"
source_sha="$(sed -n 's/^SOURCE_COMMIT=//p' "$bundle/RELEASE-MANIFEST.env")"
version="$(sed -n 's/^VERSION=//p' "$bundle/RELEASE-MANIFEST.env")"
export COMPOSE_PROJECT_NAME="$project" RUSTSHARE_BACKEND_IMAGE="$backend" ELEMBRA_CHAT_OBSERVER_IMAGE="$observer"
export BASE_URL=http://localhost:8080 PILOT_SOURCE_SHA="$source_sha" PILOT_BUILD_VERSION="$version" PILOT_DEPLOYMENT_ID="$project" PILOT_CONFIG_ID="$(sha256sum "$bundle/container-images.txt" | cut -d' ' -f1)"
export PILOT_PRESERVE_DATA=1 PILOT_EXERCISE_USER_LIFECYCLE=1 REPORT_DIR="$evidence/smoke"
export PILOT_REPORT_PATH="$evidence/smoke/installed-smoke.env"
restore_report="$evidence/restore/representative-state.env"
env_file_get() {
  python3 - "$1" .env <<'PY'
import pathlib
import re
import sys

key, path = sys.argv[1:]
lines = pathlib.Path(path).read_text().splitlines() if pathlib.Path(path).is_file() else []
matches = [line[len(key) + 1:].strip() for line in lines if line.startswith(f"{key}=")]
if not matches:
    raise SystemExit(1)
value = matches[-1]
if value.startswith(("'", '"')):
    quote = value[0]
    end = value.find(quote, 1)
    trailing = value[end + 1:].strip() if end >= 0 else ""
    if end < 0 or (trailing and not trailing.startswith("#")):
        raise SystemExit(1)
    value = value[1:end]
else:
    value = re.sub(r"\s+#.*$", "", value).strip()
print(value, end="")
PY
}
cd "$bundle"
started=true
./scripts/elembra.sh init --with-chat --release
viewer_password="${RUSTSHARE_DEMO_VIEWER_PASSWORD:-$(env_file_get RUSTSHARE_DEMO_VIEWER_PASSWORD || true)}"
[[ -n "$viewer_password" ]] || { echo "Missing required RUSTSHARE_DEMO_VIEWER_PASSWORD for installed restore acceptance." >&2; exit 1; }
./scripts/elembra.sh up
./scripts/run-beta-smoke.sh
docker compose --project-name "$project" -f docker-compose.yml -f docker-compose.prod.yml -f docker-compose.alpha.yml -f docker-compose.dogfood.yml -f docker-compose.pilot.yml restart backend
PILOT_VERIFY_STATE_FILE="$PILOT_REPORT_PATH" PILOT_REPORT_PATH="$evidence/smoke/restart-smoke.env" ./scripts/run-beta-smoke.sh
grep -Fxq 'BETA_SMOKE_PERSISTENCE_STATE_VERIFIED=passed' "$evidence/smoke/restart-smoke.env"
./scripts/run-installed-group-acceptance.sh >"$evidence/group-acceptance.env"
grep -Fxq 'INSTALLED_GROUP_ACCEPTANCE_STATUS=passed' "$evidence/group-acceptance.env"
grep -Fxq 'GROUP_MEMBERSHIP_ACCESS=passed' "$evidence/group-acceptance.env"
grep -Fxq 'GROUP_MEMBERSHIP_REVOCATION=passed' "$evidence/group-acceptance.env"
backup_root="$work/backups"
./scripts/backup-stack.sh --with-chat "$backup_root" >/dev/null
backup="$(find "$backup_root" -mindepth 1 -maxdepth 1 -type d -print -quit)"
[[ -n "$backup" ]]
./scripts/verify-backup-bundle.sh "$backup" >"$evidence/backup-verification.txt"
[[ -s "$evidence/backup-verification.txt" ]]
mkdir -p "$(dirname "$restore_report")"
export RUSTSHARE_BACKEND_IMAGE="$backend" DRILL_PROJECT_NAME="${project}-restore" DRILL_REPORT_DIR="$evidence/restore"
VIEWER_PASSWORD="$viewer_password" \
RESTORE_DRILL_STATE_FILE="$PILOT_REPORT_PATH" \
RESTORE_DRILL_PILOT_REPORT_PATH="$restore_report" \
RESTORE_DRILL_GROUP_ACCEPTANCE=true \
PILOT_IMAGE_ID="$(docker image inspect "$backend" --format '{{.Id}}')" \
./scripts/run-restore-drill.sh "$backup" >/dev/null
grep -Fxq 'BETA_SMOKE_PERSISTENCE_STATE_VERIFIED=passed' "$restore_report"
grep -Fxq "BETA_SMOKE_SOURCE_SHA=$source_sha" "$restore_report"
grep -Fxq "BETA_SMOKE_BUILD_VERSION=$version" "$restore_report"
grep -Fxq 'BETA_SMOKE_MODE=restore-verify' "$restore_report"
restore_report_file="$(find "$evidence/restore" -maxdepth 1 -name '*-restore-drill.env' -print -quit)"
[[ -n "$restore_report_file" ]]
grep -Fxq 'RESTORE_DRILL_STATUS=passed' "$restore_report_file"
grep -Fxq "RESTORE_DRILL_BACKEND_IMAGE=$backend" "$restore_report_file"
grep -Fxq "RESTORE_DRILL_BACKEND_IMAGE_ID=$(docker image inspect "$backend" --format '{{.Id}}')" "$restore_report_file"
grep -Fxq "RESTORE_DRILL_IMAGE_REVISION=$source_sha" "$restore_report_file"
grep -Fxq "RESTORE_DRILL_BUILD_VERSION=$version" "$restore_report_file"
grep -Fxq 'GROUP_MEMBERSHIP_ACCESS=passed' "$evidence/restore/group-acceptance.env"
grep -Fxq 'GROUP_MEMBERSHIP_REVOCATION=passed' "$evidence/restore/group-acceptance.env"
printf 'INSTALLED_ACCEPTANCE_STATUS=passed\nSOURCE_SHA=%s\nVERSION=%s\nDEPLOYMENT_ID=%s\n' "$source_sha" "$version" "$project" >"$evidence/installed-acceptance.env"
