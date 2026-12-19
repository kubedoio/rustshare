#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 || ! -d "$1" ]]; then
	echo "Usage: $0 <extracted release bundle directory>" >&2
	exit 2
fi
bundle="$(cd "$1" && pwd)"
cd "$bundle"
[[ -f SHA256SUMS && -f RELEASE-MANIFEST.env && -f container-images.txt ]] || {
	echo "Release bundle is missing its manifest, checksums, or image inventory." >&2
	exit 1
}
sha256sum --check --strict SHA256SUMS >/dev/null
mapfile -t images < container-images.txt
[[ ${#images[@]} -eq 2 ]] || { echo "Expected backend and observer image references." >&2; exit 1; }
backend="${images[0]}"
observer="${images[1]}"
[[ "$backend" =~ ^ghcr\.io/kubedoio/rustshare-backend@sha256:[0-9a-f]{64}$ ]] || {
	echo "Backend image must use its qualified GHCR digest." >&2; exit 1;
}
[[ "$observer" =~ ^ghcr\.io/kubedoio/rustshare-chat-observer@sha256:[0-9a-f]{64}$ ]] || {
	echo "Observer image must use its qualified GHCR digest." >&2; exit 1;
}
grep -Fx "RUSTSHARE_BACKEND_IMAGE=$backend" RELEASE-MANIFEST.env >/dev/null
grep -Fx "ELEMBRA_CHAT_OBSERVER_IMAGE=$observer" RELEASE-MANIFEST.env >/dev/null
source_sha="$(sed -n 's/^SOURCE_COMMIT=//p' RELEASE-MANIFEST.env)"
version="$(sed -n 's/^VERSION=//p' RELEASE-MANIFEST.env)"
[[ "$source_sha" =~ ^[0-9a-f]{40}$ && -n "$version" ]] || { echo "Invalid release source identity." >&2; exit 1; }

for image in "$backend" "$observer"; do
	docker pull "$image" >/dev/null
	image_id="$(docker image inspect "$image" --format '{{.Id}}')"
	[[ "$image_id" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "Invalid image ID for $image" >&2; exit 1; }
	mapfile -t digests < <(docker image inspect "$image" --format '{{range .RepoDigests}}{{println .}}{{end}}')
	[[ " ${digests[*]} " == *" $image "* ]] || { echo "Pulled image does not retain requested digest: $image" >&2; exit 1; }
	revision="$(docker image inspect "$image" --format '{{index .Config.Labels "org.opencontainers.image.revision"}}')"
	image_version="$(docker image inspect "$image" --format '{{index .Config.Labels "org.opencontainers.image.version"}}')"
	[[ "$revision" == "$source_sha" && "$image_version" == "$version" ]] || { echo "Image source/version labels do not match the release manifest: $image" >&2; exit 1; }
done
printf 'INSTALLED_BUNDLE_VERIFIED=true\nBACKEND_IMAGE_ID=%s\nOBSERVER_IMAGE_ID=%s\n' \
	"$(docker image inspect "$backend" --format '{{.Id}}')" \
	"$(docker image inspect "$observer" --format '{{.Id}}')"
