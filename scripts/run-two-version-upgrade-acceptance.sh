#!/usr/bin/env bash
set -euo pipefail

[[ $# == 3 ]] || { echo "Usage: $0 <previous-bundle.tar.gz> <candidate-bundle.tar.gz> <evidence-dir>" >&2; exit 2; }
for cmd in docker tar sha256sum python3; do command -v "$cmd" >/dev/null || { echo "Missing command: $cmd" >&2; exit 1; }; done
previous_archive="$(realpath "$1")"; candidate_archive="$(realpath "$2")"
evidence="$(mkdir -p "$3" && cd "$3" && pwd)"; chmod 700 "$evidence"
work="$(mktemp -d "${TMPDIR:-/tmp}/rustshare-upgrade.XXXXXX")"; chmod 700 "$work"
project="rustshare-upgrade-$(python3 -c 'import secrets; print(secrets.token_hex(5))')"; started=false
for archive in "$previous_archive" "$candidate_archive"; do
  [[ -f "$archive.sha256" ]] || { echo "Missing bundle checksum: $archive.sha256" >&2; exit 1; }
  (cd "$(dirname "$archive")" && sha256sum --check --strict "$(basename "$archive.sha256")")
done
cleanup() {
  rc=$?
  if [[ "$started" == true ]]; then
    for root in "$previous" "$candidate"; do
      (cd "$root" && COMPOSE_PROJECT_NAME="$project" ./scripts/elembra.sh down) >/dev/null 2>&1 || rc=1
      (cd "$root" && docker compose --project-name "$project" -f docker-compose.yml -f docker-compose.prod.yml -f docker-compose.alpha.yml -f docker-compose.dogfood.yml -f docker-compose.pilot.yml down -v --remove-orphans) >/dev/null 2>&1 || rc=1
    done
  fi
  rm -rf -- "$work"; exit "$rc"
}
trap cleanup EXIT
extract() {
  python3 - "$1" "$2" <<'PY'
import pathlib, sys, tarfile
archive, destination = map(pathlib.Path, sys.argv[1:])
with tarfile.open(archive, "r:gz") as bundle:
    members = bundle.getmembers()
    roots = {pathlib.PurePosixPath(m.name).parts[0] for m in members if pathlib.PurePosixPath(m.name).parts}
    if len(roots) != 1 or any(pathlib.PurePosixPath(m.name).is_absolute() or ".." in pathlib.PurePosixPath(m.name).parts for m in members):
        raise SystemExit("Unsafe or ambiguous bundle archive paths")
    bundle.extractall(destination, filter="data")
print(destination / roots.pop())
PY
}
previous="$(extract "$previous_archive" "$work/previous")"; candidate="$(extract "$candidate_archive" "$work/candidate")"
verify() {
  local root="$1" archive="$2" kind="$3" output="$4"
  [[ -x "$root/scripts/verify-installed-release-bundle.sh" ]] || { echo "Unsupported bundle: $root" >&2; return 1; }
  python3 "$(dirname "$0")/verify-two-version-bundle-evidence.py" --archive "$archive" --bundle "$root" --evidence-kind "$kind" >"$output"
}
verify "$previous" "$previous_archive" previous "$evidence/previous-identity.env"
verify "$candidate" "$candidate_archive" candidate "$evidence/candidate-identity.env"
field() { sed -n "s/^$2=//p" "$1"; }
previous_version="$(field "$evidence/previous-identity.env" VERSION)"; candidate_version="$(field "$evidence/candidate-identity.env" VERSION)"
previous_sha="$(field "$evidence/previous-identity.env" SOURCE_COMMIT)"; candidate_sha="$(field "$evidence/candidate-identity.env" SOURCE_COMMIT)"
previous_image="$(field "$evidence/previous-identity.env" RUSTSHARE_BACKEND_IMAGE)"; candidate_image="$(field "$evidence/candidate-identity.env" RUSTSHARE_BACKEND_IMAGE)"
[[ "$previous_version" != "$candidate_version" && "$previous_sha" =~ ^[0-9a-f]{40}$ && "$candidate_sha" =~ ^[0-9a-f]{40}$ && "$previous_image" =~ @sha256:[0-9a-f]{64}$ && "$candidate_image" =~ @sha256:[0-9a-f]{64}$ ]] || { echo "Bundle identities are invalid or inconsistent." >&2; exit 1; }
for kind in previous candidate; do
  identity="$evidence/${kind}-identity.env"
  qualified_run="$work/${kind}-qualified-run.env"
  source_sha="$(field "$identity" SOURCE_COMMIT)"; version="$(field "$identity" VERSION)"
  backend="$(field "$identity" RUSTSHARE_BACKEND_IMAGE)"; observer="$(field "$identity" ELEMBRA_CHAT_OBSERVER_IMAGE)"
  python3 "$(dirname "$0")/verify-qualified-release-images.py" --repo kubedoio/rustshare --source-sha "$source_sha" --version "$version" --github-output "$qualified_run" "$backend" "$observer"
  grep -Fxq "qualification_run_id=$(field "$identity" QUALIFICATION_RUN_ID)" "$qualified_run"
  grep -Fxq "qualification_attempt=$(field "$identity" QUALIFICATION_ATTEMPT)" "$qualified_run"
done
"$previous/scripts/verify-installed-release-bundle.sh" "$previous" | grep -Fxq 'INSTALLED_BUNDLE_VERIFIED=true'
"$candidate/scripts/verify-installed-release-bundle.sh" "$candidate" | grep -Fxq 'INSTALLED_BUNDLE_VERIFIED=true'
export COMPOSE_PROJECT_NAME="$project" PILOT_DEPLOYMENT_ID="$project" PILOT_CONFIG_ID=two-version-upgrade PILOT_PRESERVE_DATA=1 PILOT_EXERCISE_USER_LIFECYCLE=1 REPORT_DIR="$evidence"
verify_running_identity() {
  local root="$1" image="$2" revision="$3" version="$4" container expected running
  container="$(docker compose --project-name "$project" -f "$root/docker-compose.yml" -f "$root/docker-compose.prod.yml" -f "$root/docker-compose.alpha.yml" -f "$root/docker-compose.dogfood.yml" -f "$root/docker-compose.pilot.yml" ps -q backend)"
  [[ -n "$container" ]] || { echo "No running backend in isolated project $project" >&2; return 1; }
  expected="$(docker image inspect "$image" --format '{{.Id}}')"; running="$(docker inspect --format '{{.Image}}' "$container")"
  [[ "$running" == "$expected" ]] || { echo "Running backend image does not match qualified bundle." >&2; return 1; }
  [[ "$(docker image inspect "$image" --format '{{index .Config.Labels "org.opencontainers.image.revision"}}')" == "$revision" ]]
  [[ "$(docker image inspect "$image" --format '{{index .Config.Labels "org.opencontainers.image.version"}}')" == "$version" ]]
}
started=true; export RUSTSHARE_BACKEND_IMAGE="$previous_image"; cd "$previous"
./scripts/elembra.sh init --with-chat --release; ./scripts/elembra.sh up
verify_running_identity "$previous" "$previous_image" "$previous_sha" "$previous_version"
PILOT_MODE=upgrade-previous PILOT_SOURCE_SHA="$previous_sha" PILOT_BUILD_VERSION="$previous_version" PILOT_REPORT_PATH="$evidence/previous-smoke.env" ./scripts/run-beta-smoke.sh
PILOT_IMAGE_ID="$(docker image inspect "$previous_image" --format '{{.Id}}')" ./scripts/run-installed-group-acceptance.sh >"$evidence/previous-permissions.env"
grep -Fxq 'GROUP_MEMBERSHIP_ACCESS=passed' "$evidence/previous-permissions.env"; grep -Fxq 'GROUP_MEMBERSHIP_REVOCATION=passed' "$evidence/previous-permissions.env"
./scripts/backup-stack.sh --with-chat "$work/backups" >/dev/null
backup="$(find "$work/backups" -mindepth 1 -maxdepth 1 -type d -print -quit)"; [[ -n "$backup" ]]
./scripts/verify-backup-bundle.sh "$backup" >"$evidence/pre-upgrade-backup-verification.txt"
cp .env "$candidate/.env"; cp config/buzz-compatibility.env "$candidate/config/buzz-compatibility.env"
mkdir -p "$candidate/.elembra"; cp .elembra/chat.env "$candidate/.elembra/chat.env"; ./scripts/elembra.sh down
cd "$candidate"; export RUSTSHARE_BACKEND_IMAGE="$candidate_image"; ./scripts/elembra.sh up
verify_running_identity "$candidate" "$candidate_image" "$candidate_sha" "$candidate_version"
PILOT_MODE=upgrade-candidate PILOT_VERIFY_STATE_FILE="$evidence/previous-smoke.env" PILOT_SOURCE_SHA="$candidate_sha" PILOT_BUILD_VERSION="$candidate_version" PILOT_REPORT_PATH="$evidence/candidate-smoke.env" ./scripts/run-beta-smoke.sh
PILOT_IMAGE_ID="$(docker image inspect "$candidate_image" --format '{{.Id}}')" ./scripts/run-installed-group-acceptance.sh >"$evidence/candidate-permissions.env"
grep -Fxq 'GROUP_MEMBERSHIP_ACCESS=passed' "$evidence/candidate-permissions.env"; grep -Fxq 'GROUP_MEMBERSHIP_REVOCATION=passed' "$evidence/candidate-permissions.env"
./scripts/elembra.sh down
docker compose --project-name "$project" -f docker-compose.yml -f docker-compose.prod.yml -f docker-compose.alpha.yml -f docker-compose.dogfood.yml -f docker-compose.pilot.yml down -v --remove-orphans
# Recovery starts the previous version on fresh volumes and restores the verified backup; no downgrade is attempted.
cd "$previous"; export RUSTSHARE_BACKEND_IMAGE="$previous_image"; ./scripts/elembra.sh up
verify_running_identity "$previous" "$previous_image" "$previous_sha" "$previous_version"
PILOT_SOURCE_SHA="$previous_sha" PILOT_BUILD_VERSION="$previous_version" ./scripts/restore-stack.sh --with-chat "$backup"
verify_running_identity "$previous" "$previous_image" "$previous_sha" "$previous_version"
PILOT_MODE=restore-verify PILOT_VERIFY_STATE_FILE="$evidence/previous-smoke.env" PILOT_SOURCE_SHA="$previous_sha" \
  PILOT_BUILD_VERSION="$previous_version" PILOT_REPORT_PATH="$evidence/recovery-smoke.env" ./scripts/run-beta-smoke.sh
grep -Fxq 'BETA_SMOKE_PERSISTENCE_STATE_VERIFIED=passed' "$evidence/recovery-smoke.env"
grep -Fxq "BETA_SMOKE_SOURCE_SHA=$previous_sha" "$evidence/recovery-smoke.env"
grep -Fxq "BETA_SMOKE_BUILD_VERSION=$previous_version" "$evidence/recovery-smoke.env"
PILOT_IMAGE_ID="$(docker image inspect "$previous_image" --format '{{.Id}}')" ./scripts/run-installed-group-acceptance.sh >"$evidence/recovery-permissions.env"
grep -Fxq 'GROUP_MEMBERSHIP_ACCESS=passed' "$evidence/recovery-permissions.env"
grep -Fxq 'GROUP_MEMBERSHIP_REVOCATION=passed' "$evidence/recovery-permissions.env"
printf 'TWO_VERSION_UPGRADE_STATUS=passed\nPREVIOUS_VERSION=%s\nCANDIDATE_VERSION=%s\nPREVIOUS_SOURCE=%s\nCANDIDATE_SOURCE=%s\nPREVIOUS_BUNDLE_SHA256=%s\nCANDIDATE_BUNDLE_SHA256=%s\n' \
  "$previous_version" "$candidate_version" "$previous_sha" "$candidate_sha" \
  "$(field "$evidence/previous-identity.env" BUNDLE_SHA256)" "$(field "$evidence/candidate-identity.env" BUNDLE_SHA256)" >"$evidence/two-version-upgrade.env"
