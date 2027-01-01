#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "${ROOT}/scripts/chat-recovery-drill-safety.sh"
TEMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TEMP_DIR}"' EXIT

mkdir -m 700 "${TEMP_DIR}/bin"
cat >"${TEMP_DIR}/bin/docker" <<'DOCKER'
#!/usr/bin/env bash
set -euo pipefail
printf 'docker %s\n' "$*" >>"${FAKE_CALLS}"
case "$*" in
	"compose "*)
		if [[ "${FAKE_DOWN_FAIL:-0}" == 1 ]]; then exit 1; fi
		;;
	"ps -aq "*) if [[ "${FAKE_RESOURCES:-0}" == 1 ]]; then echo leftover-container; fi ;;
	"volume ls -q "*) if [[ "${FAKE_RESOURCES:-0}" == 1 ]]; then echo leftover-volume; fi ;;
	"network ls -q "*) if [[ "${FAKE_RESOURCES:-0}" == 1 ]]; then echo leftover-network; fi ;;
esac
DOCKER
cat >"${TEMP_DIR}/bin/git" <<'GIT'
#!/usr/bin/env bash
set -euo pipefail
printf 'git %s\n' "$*" >>"${FAKE_CALLS}"
if [[ "${FAKE_GIT_REMOVE_FAIL:-0}" == 1 ]]; then exit 1; fi
if [[ "$*" == *"worktree remove --force"* ]]; then rm -rf -- "${@: -1}"; fi
GIT
chmod +x "${TEMP_DIR}/bin/docker" "${TEMP_DIR}/bin/git"
export PATH="${TEMP_DIR}/bin:${PATH}" FAKE_CALLS="${TEMP_DIR}/calls"

# Backup/restore must ignore inherited Compose files, separators, project and
# service names, even when a caller has a different Compose environment.
export COMPOSE_FILE=/attacker/compose.yml COMPOSE_PATH_SEPARATOR=';'
export COMPOSE_PROJECT_NAME=attacker POSTGRES_SERVICE=attacker-postgres
export RUSTFS_SERVICE=attacker-rustfs BUZZ_POSTGRES_SERVICE=attacker-buzz-postgres
pin_recovery_compose_environment fixture-project
[[ "${COMPOSE_FILE}" == docker-compose.yml && "${COMPOSE_PATH_SEPARATOR}" == : ]]
[[ "${COMPOSE_PROJECT_NAME}" == fixture-project ]]
[[ "${POSTGRES_SERVICE}" == postgres && "${RUSTFS_SERVICE}" == rustfs ]]
[[ "${BUZZ_POSTGRES_SERVICE}" == buzz-postgres && "${BUZZ_RUSTFS_SERVICE}" == buzz-rustfs ]]

# Execute the real login helper without global cookie state or a live backend.
(
	unset cookie
	BASE_URL=http://127.0.0.1:65535
	eval "$(sed -n '/^login_private_test_user() {$/,/^}$/p' "${ROOT}/scripts/run-chat-recovery-drill.sh")"
	curl() {
		[[ "$*" == *"-c ${TEMP_DIR}/login-cookie"* ]] || return 1
		[[ "$*" == *"--data-binary @${TEMP_DIR}/login-cookie.json"* ]] || return 1
		printf 200
	}
	login_private_test_user fixture@example.test fixture-password "${TEMP_DIR}/login-cookie"
	python3 - "${TEMP_DIR}/login-cookie.json" <<'PY'
import json,sys
assert json.load(open(sys.argv[1])) == {'email':'fixture@example.test','password':'fixture-password'}
PY
)

[[ "$(grep -c 'pin_recovery_compose_environment "${PROJECT}"' "${ROOT}/scripts/run-chat-recovery-drill.sh")" == 2 ]]
grep -F 'ELEMBRA_ORIGIN="${ELEMBRA_ORIGIN:-${ELEMBRA_API%/api/v1}}"' "${ROOT}/scripts/run-alpha-dogfood.sh" >/dev/null
grep -F 'url="${ELEMBRA_ORIGIN}${path}"' "${ROOT}/scripts/run-alpha-dogfood.sh" >/dev/null
grep -F 'local jar="${SESSION[$name]:-$TMP/sess.$name}"' "${ROOT}/scripts/run-alpha-dogfood.sh" >/dev/null
grep -F 'if ! grep -q "rustshare_session" "$jar" 2>/dev/null; then' "${ROOT}/scripts/run-alpha-dogfood.sh" >/dev/null
grep -F 'compose restart nginx buzz-relay' "${ROOT}/scripts/run-alpha-dogfood.sh" >/dev/null
grep -F 'ELEMBRA_ORIGIN="${BASE_URL}"' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'BUZZ_RELAY_HEALTH_URL="${RELAY_URL/ws:/http:}"' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'ACCEPTANCE_EVIDENCE="${CHANNEL_EVIDENCE_RELATIVE}"' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'ACCEPTANCE_RECOVERY_STATE_FILE="${TEMP_DIR}/recovery-state.json"' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F "flag: 'wx', mode: 0o600" "${ROOT}/frontend/tests/chat-channel-acceptance.e2e.ts" >/dev/null
grep -F "const skHex = suppliedSkHex || process.env.BUZZ_PUBLISH_SK" "${ROOT}/frontend/scripts/alpha-buzz-ops.mjs" >/dev/null
grep -F 'RECOVERY_RELAY_IMAGE="${NEW_IMAGE}" ./scripts/elembra.sh up' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'RECOVERY_RELAY_IMAGE="${OLD_IMAGE}" ./scripts/restore-stack.sh --with-chat' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F "row.get('status')" "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'compare-chat-recovery-observer.py' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'wait_relay_and_observer "${OLD_IMAGE}"' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'compose_call stop chat-observer' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'projectionAbsentWhileStopped' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'signature_verified IS TRUE' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'POST_RESTORE_PRIVATE_RELAY_READ=PASS' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'POST_RESTORE_PRIVATE_RELAY_WRITE=PASS' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'resolve({ events, denied: false, authenticated })' "${ROOT}/frontend/scripts/chat-relay-history-probe.mjs" >/dev/null
grep -F 'authenticated && expectRestricted && /restricted: not a channel member/i.test(detail)' "${ROOT}/frontend/scripts/chat-relay-history-probe.mjs" >/dev/null
grep -F 'if (removed.eventCount !== 0 || !removed.accessDenied || !removed.relayAuthenticated)' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'removedMemberNip42Authenticated: removed.relayAuthenticated' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'if (!expectRestricted && (!relayAuthenticated || denied || foundEvents.length === 0))' "${ROOT}/frontend/scripts/chat-relay-history-probe.mjs" >/dev/null
[[ "$(grep -c '^  backend:$' "${ROOT}/scripts/run-chat-recovery-drill.sh")" == 1 ]]
grep -F 'BUZZ_RELAY_REQUESTED_OCI_INDEX_DIGEST=' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'BUZZ_RELAY_PLATFORM_MANIFEST_DIGEST=' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'BUZZ_RELAY_CONFIG_DIGEST=' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'BUZZ_RELAY_INITIAL_RUNTIME_IMAGE_ID=' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'REVISION: \${ELEMBRA_RECOVERY_SOURCE_SHA:?set exact drill source SHA}' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
[[ "$(grep -F -c 'REVISION: \${ELEMBRA_RECOVERY_SOURCE_SHA:?set exact drill source SHA}' "${ROOT}/scripts/run-chat-recovery-drill.sh")" == 2 ]]
grep -F 'ELEMBRA_RECOVERY_SOURCE_SHA=${SOURCE_SHA}' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F '"${BACKEND_OCI_REVISION}" == "${SOURCE_SHA}"' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F '"${OBSERVER_OCI_REVISION}" == "${SOURCE_SHA}"' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'org.opencontainers.image.revision="${REVISION}"' "${ROOT}/docker/chat-observer.Dockerfile" >/dev/null
grep -F 'org.opencontainers.image.version="${VERSION}"' "${ROOT}/docker/chat-observer.Dockerfile" >/dev/null
grep -F 'apk upgrade --no-cache busybox' "${ROOT}/docker/chat-observer.Dockerfile" >/dev/null
grep -F 'args.get("REVISION") == revision' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'BACKEND_OCI_REVISION=${BACKEND_OCI_REVISION}' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'OBSERVER_OCI_REVISION=${OBSERVER_OCI_REVISION}' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'unauthorized Files response body contains attachment bytes or hash' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'attachment in body' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'base64.b64encode(attachment) in body' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'digest in body' "${ROOT}/scripts/run-chat-recovery-drill.sh" >/dev/null
grep -F 'Generated test credentials and signing-key material remain only inside this private directory tree.' "${ROOT}/scripts/chat-recovery-drill-safety.sh" >/dev/null
grep -F 'They are never included in published evidence.' "${ROOT}/scripts/chat-recovery-drill-safety.sh" >/dev/null
grep -F 'After manually cleaning up any remaining project resources, remove the retained worktree and private run directory.' "${ROOT}/scripts/chat-recovery-drill-safety.sh" >/dev/null
! grep -F 'CLEANUP_FAILED.txt' "${ROOT}/scripts/run-chat-recovery-drill.sh" | grep -F 'failure_artifacts'
! grep -F '"buzzRelayImageId"' "${ROOT}/scripts/run-chat-recovery-drill.sh"
! grep -F "DELETE FROM chat_observed_events" "${ROOT}/scripts/run-chat-recovery-drill.sh"
printf '[{"event_id":"e","event_type":"created","active":true,"observed_at":"1","author":"a"}]\n' >"${TEMP_DIR}/observer-before.json"
printf '[{"event_id":"e","event_type":"deleted","active":false,"observed_at":"2","author":"a"}]\n' >"${TEMP_DIR}/observer-after.json"
python3 "${ROOT}/scripts/compare-chat-recovery-observer.py" "${TEMP_DIR}/observer-before.json" "${TEMP_DIR}/observer-after.json" | grep -F 'tombstone promotions=1' >/dev/null
printf '[{"event_id":"e","event_type":"created","active":true,"observed_at":"2","author":"b"}]\n' >"${TEMP_DIR}/observer-after.json"
if python3 "${ROOT}/scripts/compare-chat-recovery-observer.py" "${TEMP_DIR}/observer-before.json" "${TEMP_DIR}/observer-after.json" >/dev/null 2>&1; then
	echo "Expected immutable observer author changes to fail." >&2
	exit 1
fi
grep -F 'ADMIN_PASSWORD="${ACCEPTANCE_ADMIN_PASSWORD:-$(scripts/read-bootstrap-password.sh "${backend_container}")}"' "${ROOT}/scripts/run-chat-channel-acceptance.sh" >/dev/null
hash_recovery_output_fixture() { printf 'fixture fingerprint'; }
expected_hash="$(printf 'fixture fingerprint' | sha256sum | awk '{print $1}')"
[[ "$(hash_recovery_command_output hash_recovery_output_fixture)" == "${expected_hash}" ]]
if hash_recovery_command_output false >/dev/null 2>&1; then
	echo "Expected failed fingerprint command to propagate." >&2
	exit 1
fi

# Never chmod or reuse a caller-owned evidence directory.
mkdir -m 755 "${TEMP_DIR}/existing"
printf 'keep\n' >"${TEMP_DIR}/existing/marker"
if create_recovery_evidence_dir "${TEMP_DIR}/existing" "${TEMP_DIR}" unused >/dev/null 2>&1; then
	echo "Expected existing evidence directory to be refused." >&2
	exit 1
fi
[[ "$(stat -c '%a' "${TEMP_DIR}/existing")" == 755 ]]
[[ "$(cat "${TEMP_DIR}/existing/marker")" == keep ]]
relative_dir="$(cd "${TEMP_DIR}" && create_recovery_evidence_dir relative-evidence "${TEMP_DIR}" unused)"
[[ "${relative_dir}" == "${TEMP_DIR}/relative-evidence" ]]
[[ -d "${relative_dir}" && "$(stat -c '%a' "${relative_dir}")" == 700 ]]

# New destinations are private; evidence publication refuses overwrite.
new_dir="$(create_recovery_evidence_dir "${TEMP_DIR}/fresh-evidence" "${TEMP_DIR}" unused)"
[[ "$(stat -c '%a' "${new_dir}")" == 700 ]]
mkdir -m 700 "${TEMP_DIR}/source"
printf 'summary\n' >"${TEMP_DIR}/source/result.env"
publish_recovery_evidence "${TEMP_DIR}/source" "${new_dir}" result.env
[[ "$(stat -c '%a' "${new_dir}/result.env")" == 600 ]]
if publish_recovery_evidence "${TEMP_DIR}/source" "${new_dir}" result.env >/dev/null 2>&1; then
	echo "Expected existing evidence file to be protected from overwrite." >&2
	exit 1
fi
[[ "$(cat "${new_dir}/result.env")" == summary ]]

# The drill keeps umask 077 for secrets, but its child worktree must be
# readable by non-root container runtime users after Docker copies source.
(
	umask 077
	mkdir -m 700 "${TEMP_DIR}/private-worktree"
	printf 'source\n' >"${TEMP_DIR}/private-worktree/observer.mjs"
	[[ "$(stat -c '%a' "${TEMP_DIR}/private-worktree/observer.mjs")" == 600 ]]
	chmod -R a+rX "${TEMP_DIR}/private-worktree"
	[[ -r "${TEMP_DIR}/private-worktree/observer.mjs" ]]
	[[ "$(stat -c '%a' "${TEMP_DIR}/private-worktree/observer.mjs")" == 644 ]]
	[[ "$(stat -c '%a' "${TEMP_DIR}/private-worktree")" == 755 ]]
)

# A teardown failure removes any private PASS marker before retaining evidence.
mkdir -m 700 "${TEMP_DIR}/cleanup-failure-evidence"
mkdir -m 755 "${TEMP_DIR}/retained-worktree" "${TEMP_DIR}/private-run"
printf 'test key material\n' >"${TEMP_DIR}/retained-worktree/key-material"
chmod 644 "${TEMP_DIR}/retained-worktree/key-material"
printf 'RECOVERY_DRILL_STATUS=PASS\n' >"${TEMP_DIR}/cleanup-failure-evidence/result.env"
record_recovery_cleanup_failure "${TEMP_DIR}/cleanup-failure-evidence" fixture-project \
	"${TEMP_DIR}/retained-worktree" "${TEMP_DIR}/private-run"
[[ ! -e "${TEMP_DIR}/cleanup-failure-evidence/result.env" ]]
[[ "$(stat -c '%a' "${TEMP_DIR}/retained-worktree")" == 700 ]]
[[ "$(stat -c '%a' "${TEMP_DIR}/private-run")" == 700 ]]
[[ "$(stat -c '%a' "${TEMP_DIR}/cleanup-failure-evidence")" == 700 ]]
[[ "$(stat -c '%a' "${TEMP_DIR}/retained-worktree/key-material")" == 600 ]]
grep -F 'Do not treat this run as qualified.' "${TEMP_DIR}/cleanup-failure-evidence/CLEANUP_FAILED.txt" >/dev/null
grep -F 'Generated test credentials and signing-key material remain only inside this private directory tree.' "${TEMP_DIR}/cleanup-failure-evidence/CLEANUP_FAILED.txt" >/dev/null
grep -F 'They are never included in published evidence.' "${TEMP_DIR}/cleanup-failure-evidence/CLEANUP_FAILED.txt" >/dev/null
! grep -F 'RECOVERY_DRILL_STATUS=PASS' "${TEMP_DIR}/cleanup-failure-evidence/CLEANUP_FAILED.txt"
[[ "$(stat -c '%a' "${TEMP_DIR}/cleanup-failure-evidence/CLEANUP_FAILED.txt")" == 600 ]]

# Successful cleanup removes only the exact Compose project, verifies all
# resource classes, then removes that drill's temporary worktree.
mkdir -m 700 "${TEMP_DIR}/repo" "${TEMP_DIR}/success-worktree"
cleanup_recovery_project "${TEMP_DIR}/repo" fixture-project "${TEMP_DIR}/success-worktree" \
	"ghcr.io/example/relay@sha256:$(printf 'a%.0s' {1..64})"
[[ ! -e "${TEMP_DIR}/success-worktree" ]]
grep -F 'docker compose --project-name fixture-project --profile chat' "${FAKE_CALLS}" >/dev/null
grep -F -- '--volumes --remove-orphans' "${FAKE_CALLS}" >/dev/null
grep -F 'docker ps -aq --filter label=com.docker.compose.project=fixture-project' "${FAKE_CALLS}" >/dev/null
if grep -E 'system prune|volume prune|image prune' "${FAKE_CALLS}"; then
	echo "Unexpected global prune in cleanup." >&2
	exit 1
fi

# A failed down with leftover project resources is a hard cleanup failure; the
# worktree stays available and no evidence publisher can mark it PASS.
mkdir -m 700 "${TEMP_DIR}/failed-worktree"
if FAKE_DOWN_FAIL=1 FAKE_RESOURCES=1 cleanup_recovery_project \
	"${TEMP_DIR}/repo" fixture-project "${TEMP_DIR}/failed-worktree" \
	"ghcr.io/example/relay@sha256:$(printf 'b%.0s' {1..64})" >/dev/null 2>&1; then
	echo "Expected failed Compose cleanup to propagate." >&2
	exit 1
fi
[[ -d "${TEMP_DIR}/failed-worktree" ]]
if grep -F 'failed-worktree' "${FAKE_CALLS}" | grep -E 'worktree remove'; then
	echo "Failed cleanup unexpectedly removed its worktree." >&2
	exit 1
fi

# Worktree deletion failures also propagate instead of being swallowed.
mkdir -m 700 "${TEMP_DIR}/git-failed-worktree"
if FAKE_GIT_REMOVE_FAIL=1 cleanup_recovery_project \
	"${TEMP_DIR}/repo" fixture-project "${TEMP_DIR}/git-failed-worktree" \
	"ghcr.io/example/relay@sha256:$(printf 'c%.0s' {1..64})" >/dev/null 2>&1; then
	echo "Expected worktree cleanup failure to propagate." >&2
	exit 1
fi
[[ -d "${TEMP_DIR}/git-failed-worktree" ]]

echo "Recovery drill evidence ownership and cleanup failure tests passed."
