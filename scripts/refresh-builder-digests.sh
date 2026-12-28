#!/usr/bin/env bash
# Update only the digests of the currently selected builder tags.
set -euo pipefail
while IFS= read -r pin; do
    tag=${pin%@*}
    digest=$(docker buildx imagetools inspect "$tag" | awk '$1 == "Digest:" {print $2}')
    [[ $digest =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "Invalid digest for $tag" >&2; exit 1; }
    sed -i "s/${pin#*@}/$digest/g" docker/{backend,memory-worker}.Dockerfile .github/workflows/release.yml
done < <(sed -n 's/^ARG [A-Z]*_BUILDER_IMAGE=//p' docker/backend.Dockerfile)
python3 scripts/check_build_pins.py
