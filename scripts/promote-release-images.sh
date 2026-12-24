#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
QUALIFICATION_ONLY="${QUALIFICATION_ONLY:-false}"
if [[ "${QUALIFICATION_ONLY}" != true && "${QUALIFICATION_ONLY}" != false ]]; then
	echo "Invalid qualification mode: ${QUALIFICATION_ONLY}" >&2
	exit 1
fi
allow_rolling_alias_updates="${ALLOW_ROLLING_ALIAS_UPDATES:-false}"
if [[ "${allow_rolling_alias_updates}" != true && "${allow_rolling_alias_updates}" != false ]]; then
	echo "Invalid rolling alias update mode: ${allow_rolling_alias_updates}" >&2
	exit 1
fi

for digest in "${IMAGE_DIGEST}" "${OBSERVER_IMAGE_DIGEST}"; do
	[[ "${digest}" =~ ^sha256:[0-9a-f]{64}$ ]] || {
		echo "Invalid image digest: ${digest}" >&2
		exit 1
	}
done

ensure_tag_absent() {
	local ref="$1" inspect_output
	if inspect_output="$(docker buildx imagetools inspect "${ref}" 2>&1)"; then
		echo "::error::image tag already exists: ${ref}" >&2
		return 1
	fi
	last_line="$(sed '/^[[:space:]]*$/d' <<<"${inspect_output}" | tail -n 1)"
	if [[ ! "${last_line}" =~ ^(ERROR: )?(manifest\ unknown|no\ such\ manifest(:\ .+)?|.+:\ not\ found)$ ]]; then
		echo "::error::unable to verify image tag absence: ${ref}" >&2
		printf '%s\n' "${inspect_output}" >&2
		return 1
	fi
}

if [[ "${QUALIFICATION_ONLY}" == true ]]; then
	tag="qualified-${RELEASE_COMMIT}"
	backend_ref="${IMAGE_NAME}:${tag}"
	observer_ref="${OBSERVER_IMAGE_NAME}:${tag}"
	ensure_tag_absent "${backend_ref}"
	ensure_tag_absent "${observer_ref}"
	docker buildx imagetools create --tag "${backend_ref}" "${IMAGE_NAME}@${IMAGE_DIGEST}"
	docker buildx imagetools create --tag "${observer_ref}" "${OBSERVER_IMAGE_NAME}@${OBSERVER_IMAGE_DIGEST}"
	"${ROOT}/scripts/resolve-qualified-image-digests.sh" --verify \
		"${backend_ref}" "${IMAGE_DIGEST}" \
		"${observer_ref}" "${OBSERVER_IMAGE_DIGEST}"
	{
		echo '## Pre-tag qualification passed'
		echo
		echo "Source: \`${GITHUB_SHA}\`"
		echo "Backend: \`${IMAGE_NAME}@${IMAGE_DIGEST}\`"
		echo "Observer: \`${OBSERVER_IMAGE_NAME}@${OBSERVER_IMAGE_DIGEST}\`"
		echo "Qualified tags: \`${backend_ref}\`, \`${observer_ref}\`"
	} >> "${GITHUB_STEP_SUMMARY}"
	exit 0
fi

if [[ -z "${RELEASE_TAGS//[[:space:]]/}" ]]; then
	echo "Release image tags are required before publication." >&2
	exit 1
fi
immutable_backend_tags=()
immutable_observer_tags=()
immutable_verify_refs=()
rolling_backend_tags=()
rolling_observer_tags=()
rolling_verify_refs=()
while IFS= read -r entry; do
	[[ -n "${entry}" ]] || continue
	[[ "${entry}" == type=raw,value=* ]] || {
		echo "::error::unexpected docker_tags entry: ${entry}" >&2
		exit 1
	}
	tag="${entry#type=raw,value=}"
	backend_ref="${IMAGE_NAME}:${tag}"
	observer_ref="${OBSERVER_IMAGE_NAME}:${tag}"
	if [[ "${tag}" == latest || "${tag}" =~ ^[0-9]+$ || "${tag}" =~ ^[0-9]+\.[0-9]+$ ]]; then
		rolling_backend_tags+=(--tag "${backend_ref}")
		rolling_observer_tags+=(--tag "${observer_ref}")
		rolling_verify_refs+=("${backend_ref}" "${IMAGE_DIGEST}" "${observer_ref}" "${OBSERVER_IMAGE_DIGEST}")
	else
		immutable_backend_tags+=(--tag "${backend_ref}")
		immutable_observer_tags+=(--tag "${observer_ref}")
		immutable_verify_refs+=("${backend_ref}" "${IMAGE_DIGEST}" "${observer_ref}" "${OBSERVER_IMAGE_DIGEST}")
	fi
done <<<"${RELEASE_TAGS}"

sha_tag="sha-${RELEASE_COMMIT:0:7}"
backend_sha_ref="${IMAGE_NAME}:${sha_tag}"
observer_sha_ref="${OBSERVER_IMAGE_NAME}:${sha_tag}"
immutable_backend_tags+=(--tag "${backend_sha_ref}")
immutable_observer_tags+=(--tag "${observer_sha_ref}")
immutable_verify_refs+=("${backend_sha_ref}" "${IMAGE_DIGEST}" "${observer_sha_ref}" "${OBSERVER_IMAGE_DIGEST}")

# Check every immutable target before mutating either repository's release tags.
for ((index = 0; index < ${#immutable_verify_refs[@]}; index += 2)); do
	ensure_tag_absent "${immutable_verify_refs[index]}"
done
if [[ "${allow_rolling_alias_updates}" != true ]]; then
	for ((index = 0; index < ${#rolling_verify_refs[@]}; index += 2)); do
		ensure_tag_absent "${rolling_verify_refs[index]}"
	done
fi

docker buildx imagetools create "${immutable_backend_tags[@]}" "${IMAGE_NAME}@${IMAGE_DIGEST}"
docker buildx imagetools create "${immutable_observer_tags[@]}" "${OBSERVER_IMAGE_NAME}@${OBSERVER_IMAGE_DIGEST}"
"${ROOT}/scripts/resolve-qualified-image-digests.sh" --verify "${immutable_verify_refs[@]}"

if (( ${#rolling_backend_tags[@]} > 0 )); then
	docker buildx imagetools create "${rolling_backend_tags[@]}" "${IMAGE_NAME}@${IMAGE_DIGEST}"
	docker buildx imagetools create "${rolling_observer_tags[@]}" "${OBSERVER_IMAGE_NAME}@${OBSERVER_IMAGE_DIGEST}"
	"${ROOT}/scripts/resolve-qualified-image-digests.sh" --verify "${rolling_verify_refs[@]}"
fi
