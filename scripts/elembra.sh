#!/usr/bin/env bash
# Canonical bundled Elembra deployment entry point.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STATE_DIR="${ROOT}/.elembra"
CHAT_ENV="${STATE_DIR}/chat.env"
source "${ROOT}/scripts/docker-project-safety.sh"
cd "${ROOT}"

usage() {
	cat <<'EOF'
Usage: ./scripts/elembra.sh <init|up|status|down|admin-recover-sole-enabled|reset|rotate-chat-keys|support-bundle>

  init [--with-chat|--core-only] create .env and, when requested, bootstrap Chat identities
      [--release]          use an immutable registry-pinned Elembra image from RUSTSHARE_BACKEND_IMAGE
  up                       start the configured core or bundled Buzz stack
  status                   show service and Chat observer health
  resources                show host, container, and PostgreSQL resource use
  down                     stop services without deleting data
  admin-recover-sole-enabled <password-file>
                           reset the sole enabled admin; restarts backend afterward
  reset --yes              destroy Compose volumes and generated Chat state
  rotate-chat-keys --yes   deliberately replace the deployment identities
  support-bundle [dir]     collect secret-safe diagnostics for support
EOF
}

load_env() {
	if [[ ! -f .env ]]; then
		echo "Missing .env; run './scripts/elembra.sh init --with-chat' first." >&2
		exit 2
	fi
	set -a
	# shellcheck disable=SC1091
	. ./.env
	# shellcheck disable=SC1091
	. ./config/buzz-compatibility.env
	if [[ -f "${CHAT_ENV}" ]]; then
		# shellcheck disable=SC1090
		. "${CHAT_ENV}"
	fi
	set +a
	export ELEMBRA_HOST_UID="$(id -u)" ELEMBRA_HOST_GID="$(id -g)"
	if [[ "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == "release" ]]; then
		if [[ ! "${RUSTSHARE_BACKEND_IMAGE:-}" =~ @sha256:[0-9a-fA-F]{64}$ ]]; then
			echo "Release profile requires RUSTSHARE_BACKEND_IMAGE pinned by OCI digest." >&2
			exit 2
		fi
		if [[ "${ELEMBRA_CORE_ONLY:-false}" != true && ! "${ELEMBRA_CHAT_OBSERVER_IMAGE:-}" =~ @sha256:[0-9a-fA-F]{64}$ ]]; then
			echo "Release profile requires ELEMBRA_CHAT_OBSERVER_IMAGE pinned by OCI digest." >&2
			exit 2
		fi
	fi
}

compose() {
	local files=(-f docker-compose.yml)
	local project_name="${COMPOSE_PROJECT_NAME:-${ROOT##*/}}"
	if [[ "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == "release" ]]; then
		files+=(-f docker-compose.prod.yml)
	fi
	if [[ "${ELEMBRA_CORE_ONLY:-false}" != true ]]; then
		files+=(-f docker-compose.alpha.yml -f docker-compose.dogfood.yml)
	fi
	if [[ "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == "release" ]]; then
		files+=(-f docker-compose.pilot.yml)
	fi
	if [[ -n "${ELEMBRA_COMPOSE_EXTRA_FILE:-}" ]]; then
		files+=(-f "${ELEMBRA_COMPOSE_EXTRA_FILE}")
	fi
	docker compose --project-name "${project_name}" "${files[@]}" "$@"
}

prepare_running_compose() {
	local backend_id project working_dir config_files compose_file
	local -a backend_ids compose_files image_ids
	mapfile -t backend_ids < <(
		docker ps --no-trunc -q \
			--filter "label=com.docker.compose.project.working_dir=${ROOT}" \
			--filter "label=com.docker.compose.service=backend"
	)
	if [[ "${#backend_ids[@]}" -ne 1 ]]; then
		echo "Expected exactly one running backend owned by '${ROOT}'; refusing operation." >&2
		return 1
	fi
	backend_id="${backend_ids[0]}"
	read -r project working_dir config_files < <(
		docker inspect --format '{{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.project.working_dir"}} {{index .Config.Labels "com.docker.compose.project.config_files"}}' "${backend_id}"
	)
	if [[ -z "${project}" || "${working_dir}" != "${ROOT}" || -z "${config_files}" ]]; then
		echo "Backend Compose ownership metadata is incomplete; refusing operation." >&2
		return 1
	fi
	IFS=',' read -r -a compose_files <<<"${config_files}"
	RUNNING_COMPOSE=(docker compose --project-directory "${working_dir}" --project-name "${project}")
	for compose_file in "${compose_files[@]}"; do
		if [[ "${compose_file}" != "${ROOT}"/* || ! -f "${compose_file}" ]]; then
			echo "Backend Compose configuration is outside '${ROOT}'; refusing operation." >&2
			return 1
		fi
		RUNNING_COMPOSE+=(-f "${compose_file}")
	done
	local compose_backend_id
	compose_backend_id="$("${RUNNING_COMPOSE[@]}" ps -q backend)"
	if [[ "${compose_backend_id}" != "${backend_id}" ]]; then
		echo "Compose does not resolve to the inspected backend; refusing operation." >&2
		return 1
	fi
	RUNNING_BACKEND_ID="${backend_id}"
	RUNNING_PROJECT="${project}"
	RUNNING_BACKEND_IMAGE_ID="$(docker inspect --format '{{.Image}}' "${backend_id}")"
	mapfile -t image_ids < <("${RUNNING_COMPOSE[@]}" images -q backend)
	if [[ "${#image_ids[@]}" -ne 1 || "$(docker image inspect "${image_ids[0]}" --format '{{.Id}}')" != "${RUNNING_BACKEND_IMAGE_ID}" ]]; then
		echo "Compose image does not match the running backend image; refusing operation." >&2
		return 1
	fi
	RUNNING_COMPOSE_CONFIG_HASH="$("${RUNNING_COMPOSE[@]}" config | sha256sum)"
	RUNNING_COMPOSE_CONFIG_HASH="${RUNNING_COMPOSE_CONFIG_HASH%% *}"
}

compose_running() {
	"${RUNNING_COMPOSE[@]}" "$@"
}

verify_running_compose() {
	local require_running_backend="${1:-true}"
	local config_hash current_backend_id
	local -a image_ids
	config_hash="$("${RUNNING_COMPOSE[@]}" config | sha256sum)"
	config_hash="${config_hash%% *}"
	mapfile -t image_ids < <("${RUNNING_COMPOSE[@]}" images -q backend)
	if [[ "${config_hash}" != "${RUNNING_COMPOSE_CONFIG_HASH}" || "${#image_ids[@]}" -ne 1 || "$(docker image inspect "${image_ids[0]}" --format '{{.Id}}')" != "${RUNNING_BACKEND_IMAGE_ID}" ]]; then
		echo "Compose configuration or backend image changed; refusing operation." >&2
		return 1
	fi
	if [[ "${require_running_backend}" == "true" ]]; then
		current_backend_id="$("${RUNNING_COMPOSE[@]}" ps -q backend)"
		if [[ "${current_backend_id}" != "${RUNNING_BACKEND_ID}" ]]; then
			echo "Backend container changed; refusing operation." >&2
			return 1
		fi
	fi
}

verify_backend_stopped() {
	local running_ids all_ids running
	local -a containers
	running_ids="$(docker ps --no-trunc -q \
		--filter "label=com.docker.compose.project=${RUNNING_PROJECT}" \
		--filter 'label=com.docker.compose.service=backend')"
	all_ids="$(docker ps --no-trunc -aq \
		--filter "label=com.docker.compose.project=${RUNNING_PROJECT}" \
		--filter 'label=com.docker.compose.service=backend')"
	mapfile -t containers <<<"${all_ids}"
	if [[ -n "${running_ids}" || "${#containers[@]}" -ne 1 || "${containers[0]}" != "${RUNNING_BACKEND_ID}" ]]; then
		echo "The verified backend is not the sole stopped backend for this Compose project; refusing recovery." >&2
		return 1
	fi
	running="$(docker inspect --format '{{.State.Running}}' "${RUNNING_BACKEND_ID}")"
	if [[ "${running}" != "false" ]]; then
		echo "The verified backend is still running; refusing recovery." >&2
		return 1
	fi
}

wait_for_chat() {
	for _ in $(seq 1 60); do
		if compose --profile chat exec -T chat-observer wget -q -O - http://127.0.0.1:8091/ready >/dev/null 2>&1; then
			return 0
		fi
		sleep 2
	done
	echo "Chat did not become ready; inspect './scripts/elembra.sh status' and Compose logs." >&2
	compose --profile chat ps >&2 || true
	return 1
}

init() {
	local with_chat=false
	local core_only=false
	local release=false
	while (($#)); do
		case "$1" in
			--with-chat) with_chat=true ;;
			--core-only) core_only=true ;;
			--release) release=true ;;
			*) usage; exit 2 ;;
		esac
		shift
	done
	if [[ "${core_only}" == true && "${with_chat}" == true ]]; then
		echo "--core-only and --with-chat are mutually exclusive." >&2
		exit 2
	fi
	if [[ ! -f .env ]]; then cp .env.example .env; fi
	if [[ "${release}" == true ]]; then
		local backend_image="${RUSTSHARE_BACKEND_IMAGE:-}"
		local observer_image="${ELEMBRA_CHAT_OBSERVER_IMAGE:-}"
		if [[ -z "${backend_image}" ]]; then
			backend_image="$(sed -n 's/^RUSTSHARE_BACKEND_IMAGE=//p' .env | tail -n 1)"
		fi
		if [[ -z "${observer_image}" ]]; then
			observer_image="$(sed -n 's/^ELEMBRA_CHAT_OBSERVER_IMAGE=//p' .env | tail -n 1)"
		fi
		if [[ -z "${backend_image}" ]]; then
			echo "--release requires RUSTSHARE_BACKEND_IMAGE=registry/image@sha256:<digest>." >&2
			exit 2
		fi
		if [[ ! "${backend_image}" =~ @sha256:[0-9a-fA-F]{64}$ ]]; then
			echo "RUSTSHARE_BACKEND_IMAGE must be pinned by OCI digest; tags are not supported." >&2
			exit 2
		fi
		if [[ "${core_only}" != true && ! "${observer_image}" =~ @sha256:[0-9a-fA-F]{64}$ ]]; then
			echo "ELEMBRA_CHAT_OBSERVER_IMAGE must be pinned by OCI digest; tags are not supported." >&2
			exit 2
		fi
		if grep -q '^RUSTSHARE_BACKEND_IMAGE=' .env; then
			sed -i "s|^RUSTSHARE_BACKEND_IMAGE=.*|RUSTSHARE_BACKEND_IMAGE=${backend_image}|" .env
		else
			printf '\nRUSTSHARE_BACKEND_IMAGE=%s\n' "${backend_image}" >>.env
		fi
		if grep -q '^ELEMBRA_CHAT_OBSERVER_IMAGE=' .env; then
			sed -i "s|^ELEMBRA_CHAT_OBSERVER_IMAGE=.*|ELEMBRA_CHAT_OBSERVER_IMAGE=${observer_image}|" .env
		else
			printf 'ELEMBRA_CHAT_OBSERVER_IMAGE=%s\n' "${observer_image}" >>.env
		fi
		if grep -q '^ELEMBRA_DEPLOYMENT_PROFILE=' .env; then
			sed -i 's|^ELEMBRA_DEPLOYMENT_PROFILE=.*|ELEMBRA_DEPLOYMENT_PROFILE=release|' .env
		else
			printf 'ELEMBRA_DEPLOYMENT_PROFILE=release\n' >>.env
		fi
	fi
	if [[ "${core_only}" == true || "${with_chat}" == true ]]; then
		sed -i '/^ELEMBRA_CORE_ONLY=/d' .env
		printf '\nELEMBRA_CORE_ONLY=%s\n' "${core_only}" >> .env
	fi
	./scripts/pre-flight.sh >/dev/null
	if [[ "${with_chat}" == true ]]; then
		mkdir -p "${STATE_DIR}"
		chmod 700 "${STATE_DIR}"
		load_env
		if [[ "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == "release" ]]; then
			compose --profile chat-init pull chat-bootstrap >/dev/null
		else
			compose --profile chat-init build chat-bootstrap >/dev/null
		fi
		RUSTSHARE_CHAT_AUTHORITY=buzz RUSTSHARE_CHAT_PROVISIONING=auto \
			ELEMBRA_CHAT_ROTATE=false compose --profile chat-init run --rm --no-deps chat-bootstrap
		chmod 600 "${CHAT_ENV}"
		echo "Elembra initialized with bundled Buzz Chat."
	else
		echo "Elembra initialized without bundled Buzz Chat."
	fi
}

case "${1:-}" in
	init)
		shift
		init "$@"
		;;
	up)
		load_env
		if [[ "${ELEMBRA_CORE_ONLY:-false}" == true ]]; then
			if [[ "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == release ]]; then
				compose up -d postgres rustfs backend nginx
			else
				compose up -d --build postgres rustfs backend nginx
			fi
			exit 0
		fi
		if [[ ! -f "${CHAT_ENV}" ]]; then
			init --with-chat
			load_env
		fi
		if [[ "${ELEMBRA_DEPLOYMENT_PROFILE:-source}" == "release" ]]; then
			compose --profile chat up -d --remove-orphans
		else
			compose --profile chat up -d --build --remove-orphans
		fi
		wait_for_chat
		;;
	status)
		load_env
		compose --profile chat ps
		if compose --profile chat exec -T chat-observer wget -q -O - http://127.0.0.1:8091/health 2>/dev/null; then
			echo
		else
			echo "Chat observer health is unavailable" >&2
		fi
		;;
	resources)
		load_env
		prepare_running_compose
		verify_running_compose
		printf 'Host resources at %s\n' "$(date --iso-8601=seconds)"
		printf 'CPU cores: '
		nproc
		free -h
		df -h "${ROOT}"
		mapfile -t project_containers < <(compose_running --profile chat ps -q)
		if [[ "${#project_containers[@]}" -eq 0 ]]; then
			echo "No running containers found for the verified Compose project." >&2
			exit 1
		fi
		docker stats --no-stream --format 'table {{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}\t{{.MemPerc}}' "${project_containers[@]}"
		compose_running --profile chat exec -T postgres sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -c "SELECT current_database() AS database, pg_size_pretty(pg_database_size(current_database())) AS database_size, (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()) AS connections;"'
		;;
	down)
		load_env
		compose --profile chat down --remove-orphans
		;;
	admin-recover-sole-enabled)
		[[ $# -eq 2 && -f "${2:-}" ]] || {
			echo "Recovery requires one password file with mode 0600." >&2
			usage
			exit 2
		}
		[[ "$(stat -c '%a' "$2")" == 600 ]] || {
			echo "Recovery requires one password file with mode 0600." >&2
			exit 2
		}
		load_env
		prepare_running_compose
		restart_backend() {
			local status=$?
			trap - EXIT
			if ! compose_running start backend; then
				echo "Administrator recovery ended, but the backend did not restart." >&2
				status=1
			fi
			exit "${status}"
		}
		trap restart_backend EXIT
		verify_running_compose
		compose_running stop backend
		verify_running_compose false
		verify_backend_stopped
		compose_running run --pull never --rm --no-deps -T backend rustshare-server admin-recover-sole-enabled <"$2"
		compose_running start backend
		trap - EXIT
		;;
	reset)
		[[ "${2:-}" == "--yes" ]] || { echo "reset requires --yes" >&2; exit 2; }
		load_env
		project_name="${COMPOSE_PROJECT_NAME:-${ROOT##*/}}"
		docker_assert_project_ownership "${project_name}"
		compose --profile chat down --volumes --remove-orphans
		docker_assert_project_empty "${project_name}"
		rm -rf "${STATE_DIR}"
		echo "Elembra data volumes and generated Chat identities were removed."
		;;
	rotate-chat-keys)
		[[ "${2:-}" == "--yes" ]] || { echo "rotate-chat-keys requires --yes" >&2; exit 2; }
		load_env
		mkdir -p "${STATE_DIR}"
		RUSTSHARE_CHAT_AUTHORITY=buzz RUSTSHARE_CHAT_PROVISIONING=auto \
			ELEMBRA_CHAT_ROTATE=true compose --profile chat-init run --rm --no-deps chat-bootstrap
		chmod 600 "${CHAT_ENV}"
		echo "Chat identities rotated; existing Buzz admissions and mappings require deliberate reprovisioning."
		;;
	support-bundle)
		load_env
		./scripts/support-bundle.sh "${2:-}"
		;;
	*)
		usage
		exit 2
		;;
esac
