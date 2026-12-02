#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 5 ]]; then
	echo "Usage: $0 <version> <source-commit> <backend-image@digest> <observer-image@digest> <output-dir>" >&2
	exit 2
fi

VERSION="$1"
SOURCE_COMMIT="$2"
BACKEND_IMAGE="$3"
OBSERVER_IMAGE="$4"
OUT_DIR="$5"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

source "${ROOT}/scripts/release-tag.sh"
resolve_release_tag "v${VERSION}" >/dev/null
[[ "${SOURCE_COMMIT}" =~ ^[0-9a-f]{40}$ ]] || { echo "Invalid source commit" >&2; exit 2; }
[[ "${BACKEND_IMAGE}" =~ ^ghcr\.io/kubedoio/rustshare-backend@sha256:[0-9a-f]{64}$ ]] || { echo "Backend image must use a ghcr.io sha256 digest" >&2; exit 2; }
[[ "${OBSERVER_IMAGE}" =~ ^ghcr\.io/kubedoio/rustshare-chat-observer@sha256:[0-9a-f]{64}$ ]] || { echo "Observer image must use a ghcr.io sha256 digest" >&2; exit 2; }

mkdir -p "${OUT_DIR}"
OUT_DIR="$(cd "${OUT_DIR}" && pwd)"
BUNDLE_NAME="rustshare-v${VERSION}-deployment-bundle"
STAGING_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGING_DIR}"' EXIT
BUNDLE_DIR="${STAGING_DIR}/${BUNDLE_NAME}"
mkdir -p "${BUNDLE_DIR}/config" "${BUNDLE_DIR}/docs/runbooks"

cp "${ROOT}/.env.example" "${ROOT}/README.md" "${ROOT}/CHANGELOG.md" "${ROOT}/LICENSE" "${BUNDLE_DIR}/"
COMPOSE_FILES=(
	"${ROOT}/docker-compose.yml"
	"${ROOT}/docker-compose.prod.yml"
	"${ROOT}/docker-compose.alpha.yml"
	"${ROOT}/docker-compose.dogfood.yml"
	"${ROOT}/docker-compose.pilot.yml"
	"${ROOT}/docker-compose.monitoring.yml"
)
for compose_file in "${COMPOSE_FILES[@]}"; do
	[[ -f "${compose_file}" ]] || { echo "Missing release Compose file: ${compose_file}" >&2; exit 1; }
done
cp "${COMPOSE_FILES[@]}" "${BUNDLE_DIR}/"
cp -R "${ROOT}/docker" "${ROOT}/scripts" "${BUNDLE_DIR}/"
cp "${ROOT}/config/buzz-compatibility.env" "${BUNDLE_DIR}/config/"
cp "${ROOT}/docs/DEPLOYMENT.md" "${ROOT}/docs/PRODUCTION_READINESS.md" \
	"${ROOT}/docs/upgrading.md" "${BUNDLE_DIR}/docs/"
cp "${ROOT}/docs/runbooks/customer-alpha.md" \
	"${ROOT}/docs/runbooks/backup-restore.md" \
	"${ROOT}/docs/runbooks/elembra-alpha.md" \
	"${ROOT}/docs/runbooks/docker-resource-safety.md" "${BUNDLE_DIR}/docs/runbooks/"

printf '%s\n%s\n' "${BACKEND_IMAGE}" "${OBSERVER_IMAGE}" >"${BUNDLE_DIR}/container-images.txt"
cat >"${BUNDLE_DIR}/RELEASE-MANIFEST.env" <<EOF
VERSION=${VERSION}
SOURCE_COMMIT=${SOURCE_COMMIT}
RUSTSHARE_BACKEND_IMAGE=${BACKEND_IMAGE}
ELEMBRA_CHAT_OBSERVER_IMAGE=${OBSERVER_IMAGE}
EOF
cat >"${BUNDLE_DIR}/INSTALL-RELEASE.md" <<EOF
# RustShare deployment bundle v${VERSION}

Source commit: \`${SOURCE_COMMIT}\`.

Verify the bundle contents before installation:

\`\`\`sh
sha256sum -c SHA256SUMS
\`\`\`

The immutable image references are in \`container-images.txt\`. From this
directory, initialize the deployment and start it:

\`\`\`sh
export RUSTSHARE_BACKEND_IMAGE="\$(sed -n '1p' container-images.txt)"
export ELEMBRA_CHAT_OBSERVER_IMAGE="\$(sed -n '2p' container-images.txt)"
./scripts/elembra.sh init --with-chat --release
./scripts/elembra.sh up
./scripts/elembra.sh status
\`\`\`

The release Compose profile uses digest-pinned images and binds nginx to
\`127.0.0.1:8080\`. Configure a same-host TLS reverse proxy before inviting
users. Read \`docs/runbooks/customer-alpha.md\` for administrator setup,
monitoring, support, and known limitations; use \`docs/runbooks/backup-restore.md\`
and \`docs/upgrading.md\` for recovery and upgrade procedures. The GitHub
release page contains the release notes and image provenance. The archive's
GitHub build-provenance attestation is separate from the registry-bound OCI
image attestations.
EOF

(
	cd "${BUNDLE_DIR}"
	find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum >SHA256SUMS
)

ARCHIVE="${OUT_DIR}/${BUNDLE_NAME}.tar.gz"
tar -czf "${ARCHIVE}" -C "${STAGING_DIR}" "${BUNDLE_NAME}"
(
	cd "${OUT_DIR}"
	sha256sum "${BUNDLE_NAME}.tar.gz" >"${BUNDLE_NAME}.tar.gz.sha256"
)
printf '%s\n' "${ARCHIVE}"
