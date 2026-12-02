#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf -- "${TMP}"' EXIT
mkdir -p "${TMP}/bin"
cat >"${TMP}/bin/docker" <<'DOCKER'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"${DOCKER_CALLS_FILE}"
case "$1" in
	run) printf '%064d\n' 0 ;;
	inspect) printf '%s rustshare-chat-e2e\n' "${TEST_CONTAINER_ID}" ;;
	stop) [[ "$2" == "${TEST_CONTAINER_ID}" ]] ;;
	*) echo "unexpected docker operation: $1" >&2; exit 99 ;;
esac
DOCKER
cat >"${TMP}/bin/node" <<'NODE'
#!/usr/bin/env bash
exit 0
NODE
chmod +x "${TMP}/bin/docker" "${TMP}/bin/node"
TEST_CONTAINER_ID="$(printf '%064d' 0)"
DOCKER_CALLS_FILE="${TMP}/calls"
PATH="${TMP}/bin:${PATH}" \
BUZZ_RELAY_IMAGE=test-relay \
BUZZ_RELAY_WS=ws://127.0.0.1:7447 \
BUZZ_SERVICE_SK=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
TEST_CONTAINER_ID="${TEST_CONTAINER_ID}" \
DOCKER_CALLS_FILE="${DOCKER_CALLS_FILE}" \
	"${ROOT}/scripts/run-chat-e2e.sh" >/dev/null

grep -Eq '^run .*--label org\.rustshare\.owner=rustshare-chat-e2e .*test-relay$' "${DOCKER_CALLS_FILE}"
grep -Eq "^inspect --format .* ${TEST_CONTAINER_ID}$" "${DOCKER_CALLS_FILE}"
grep -Eq "^stop ${TEST_CONTAINER_ID}$" "${DOCKER_CALLS_FILE}"
if grep -Eq '^rm ' "${DOCKER_CALLS_FILE}"; then
	echo "chat E2E cleanup attempted name-based container removal" >&2
	exit 1
fi

echo "Chat E2E cleanup uses the exact verified container identity."
