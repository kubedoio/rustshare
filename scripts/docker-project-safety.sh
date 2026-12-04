#!/usr/bin/env bash

docker_project_resource_ids() {
	local type="$1" project="$2"
	case "${type}" in
		containers) docker ps -aq --filter "label=com.docker.compose.project=${project}" ;;
		volumes) docker volume ls -q --filter "label=com.docker.compose.project=${project}" ;;
		networks) docker network ls -q --filter "label=com.docker.compose.project=${project}" ;;
		*) return 2 ;;
	esac
}

docker_project_resource_owner() {
	local type="$1" id="$2"
	case "${type}" in
		containers) docker inspect --format '{{index .Config.Labels "com.docker.compose.project"}}' "${id}" ;;
		volumes) docker volume inspect --format '{{index .Labels "com.docker.compose.project"}}' "${id}" ;;
		networks) docker network inspect --format '{{index .Labels "com.docker.compose.project"}}' "${id}" ;;
		*) return 2 ;;
	esac
}

docker_assert_project_empty() {
	local project="$1" type ids
	for type in containers volumes networks; do
		if ! ids="$(docker_project_resource_ids "${type}" "${project}")"; then
			echo "Unable to inventory Docker ${type} for project '${project}'; refusing cleanup." >&2
			return 1
		fi
		if [[ -n "${ids}" ]]; then
			echo "Docker ${type} already exist for project '${project}': ${ids}; refusing to reuse or remove them." >&2
			return 1
		fi
	done
}

docker_assert_project_ownership() {
	local project="$1" type ids id owner
	for type in containers volumes networks; do
		if ! ids="$(docker_project_resource_ids "${type}" "${project}")"; then
			echo "Unable to inventory Docker ${type} for project '${project}'; refusing cleanup." >&2
			return 1
		fi
		while IFS= read -r id; do
			[[ -n "${id}" ]] || continue
			if ! owner="$(docker_project_resource_owner "${type}" "${id}")" || [[ "${owner}" != "${project}" ]]; then
				echo "Docker ${type} resource '${id}' is not verified as owned by project '${project}'; refusing cleanup." >&2
				return 1
			fi
			echo "Verified Docker ${type} identity ${id} belongs to project '${project}'."
		done <<<"${ids}"
	done
}
