#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf -- "${TMP}"' EXIT
mkdir -p "${TMP}/bin"
cat >"${TMP}/bin/docker" <<'DOCKER'
#!/usr/bin/env bash
set -euo pipefail
case "$*" in
	"ps -aq --filter label=com.docker.compose.project="*)
		[[ "${MOCK_MODE}" == query-failure ]] && exit 2
		[[ "${MOCK_MODE}" == collision || "${MOCK_MODE}" == wrong-owner ]] && printf 'container-id\n'
		exit 0
		;;
	"volume ls -q --filter label=com.docker.compose.project="*)
		[[ "${MOCK_MODE}" == collision ]] && printf 'volume-id\n'
		exit 0
		;;
	"network ls -q --filter label=com.docker.compose.project="*)
		[[ "${MOCK_MODE}" == collision ]] && printf 'network-id\n'
		exit 0
		;;
	"inspect --format "*)
		[[ "${MOCK_MODE}" == wrong-owner ]] && printf 'other-project\n' || printf 'owned-project\n'
		;;
	"volume inspect --format "*)
		[[ "${MOCK_MODE}" == wrong-owner ]] && printf 'other-project\n' || printf 'owned-project\n'
		;;
	"network inspect --format "*)
		[[ "${MOCK_MODE}" == wrong-owner ]] && printf 'other-project\n' || printf 'owned-project\n'
		;;
	*) echo "unexpected docker call: $*" >&2; exit 99 ;;
esac
DOCKER
chmod +x "${TMP}/bin/docker"
source "${ROOT}/scripts/docker-project-safety.sh"

PATH="${TMP}/bin:${PATH}" MOCK_MODE=empty docker_assert_project_empty owned-project
PATH="${TMP}/bin:${PATH}" MOCK_MODE=empty docker_assert_project_ownership owned-project

if PATH="${TMP}/bin:${PATH}" MOCK_MODE=collision docker_assert_project_empty owned-project 2>/dev/null; then
	echo "project collision was accepted" >&2
	exit 1
fi
if PATH="${TMP}/bin:${PATH}" MOCK_MODE=query-failure docker_assert_project_empty owned-project 2>/dev/null; then
	echo "failed inventory query was accepted" >&2
	exit 1
fi
if PATH="${TMP}/bin:${PATH}" MOCK_MODE=wrong-owner docker_assert_project_ownership owned-project 2>/dev/null; then
	echo "foreign project resource was accepted" >&2
	exit 1
fi

echo "Docker project ownership guards passed."
