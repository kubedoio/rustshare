#!/usr/bin/env bash
set -euo pipefail

CORE_ONLY=false
QUALIFICATION_RUN_ID=""
QUALIFICATION_ATTEMPT=""
SOURCE_TREE=""
PUBLIC_BACKEND_IMAGE="${RUSTSHARE_PUBLIC_BACKEND_IMAGE:-}"
PUBLIC_IMAGE_REQUESTED=false
POSITIONAL=()
while [[ $# -gt 0 ]]; do
	case "$1" in
		--candidate-qualification)
			[[ $# -ge 4 ]] || { echo "--candidate-qualification requires run-id attempt source-tree" >&2; exit 2; }
			QUALIFICATION_RUN_ID="$2"; QUALIFICATION_ATTEMPT="$3"; SOURCE_TREE="$4"
			shift 4
			;;
		--core-only)
			CORE_ONLY=true
			shift
			;;
		--public-image)
			[[ $# -ge 2 ]] || { echo "--public-image requires a value" >&2; exit 2; }
			PUBLIC_IMAGE_REQUESTED=true
			PUBLIC_BACKEND_IMAGE="$2"
			shift 2
			;;
		--public-image=*)
			PUBLIC_IMAGE_REQUESTED=true
			PUBLIC_BACKEND_IMAGE="${1#*=}"
			shift
			;;
		--)
			shift
			POSITIONAL+=("$@")
			break
			;;
		-*)
			echo "Unknown option: $1" >&2
			exit 2
			;;
		*)
			POSITIONAL+=("$1")
			shift
			;;
	esac
done
set -- ${POSITIONAL[@]+"${POSITIONAL[@]}"}

if [[ "${CORE_ONLY}" == true ]]; then
	INIT_FLAGS="--core-only --release"
else
	INIT_FLAGS="--with-chat --release"
fi
if [[ ( "${CORE_ONLY}" == false && $# -ne 5 ) || ( "${CORE_ONLY}" == true && $# -ne 4 ) ]]; then
	echo "Usage: $0 [--core-only] [--public-image <ghcr-backend@sha256:...>] <version> <source-commit> <backend-image@digest> [<observer-image@digest>] <output-dir>" >&2
	echo "       --public-image may also be set with RUSTSHARE_PUBLIC_BACKEND_IMAGE; an explicitly empty --public-image is rejected." >&2
	exit 2
fi
if [[ "${PUBLIC_IMAGE_REQUESTED}" == true && -z "${PUBLIC_BACKEND_IMAGE}" ]]; then
	echo "--public-image requires a non-empty image reference" >&2
	exit 2
fi

VERSION="$1"
SOURCE_COMMIT="$2"
BACKEND_IMAGE="$3"
if [[ "${CORE_ONLY}" == true ]]; then
	OBSERVER_IMAGE=""
	OUT_DIR="$4"
else
	OBSERVER_IMAGE="$4"
	OUT_DIR="$5"
fi
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

source "${ROOT}/scripts/release-tag.sh"
if [[ -n "${QUALIFICATION_RUN_ID}" ]]; then
	resolve_release_tag "v${VERSION}" >/dev/null
	[[ "${QUALIFICATION_RUN_ID}" =~ ^[0-9]+$ && "${QUALIFICATION_ATTEMPT}" =~ ^[1-9][0-9]*$ && "${SOURCE_TREE}" =~ ^[0-9a-f]{40}$ ]] || { echo "Invalid candidate qualification identity" >&2; exit 2; }
	[[ "$(git -C "${ROOT}" rev-parse "${SOURCE_COMMIT}^{tree}")" == "${SOURCE_TREE}" ]] || { echo "Source commit and tree do not match" >&2; exit 2; }
else
	resolve_release_tag "v${VERSION}" >/dev/null
fi
[[ "${SOURCE_COMMIT}" =~ ^[0-9a-f]{40}$ ]] || { echo "Invalid source commit" >&2; exit 2; }
if [[ "${CORE_ONLY}" == true ]]; then
	[[ "${BACKEND_IMAGE}" =~ ^[a-z0-9][a-z0-9.-]*(:[0-9]+)?/[a-z0-9][a-z0-9._/-]*@sha256:[0-9a-f]{64}$ ]] || { echo "Backend image must use a registry sha256 digest" >&2; exit 2; }
else
	[[ "${BACKEND_IMAGE}" =~ ^ghcr\.io/kubedoio/rustshare-backend@sha256:[0-9a-f]{64}$ ]] || { echo "Backend image must use a ghcr.io sha256 digest" >&2; exit 2; }
	[[ "${OBSERVER_IMAGE}" =~ ^ghcr\.io/kubedoio/rustshare-chat-observer@sha256:[0-9a-f]{64}$ ]] || { echo "Observer image must use a ghcr.io sha256 digest" >&2; exit 2; }
fi

# The optional public backend reference is what an operator on a clean host
# should pull. It must be the canonical GHCR repository and the exact same
# content digest as the (possibly staging-registry) qualified image, so the
# bundle cannot name an image that was never tested.
CANONICAL_BACKEND_IMAGE="${BACKEND_IMAGE}"
if [[ -n "${PUBLIC_BACKEND_IMAGE}" ]]; then
	[[ "${PUBLIC_BACKEND_IMAGE}" =~ ^ghcr\.io/kubedoio/rustshare-backend@sha256:[0-9a-f]{64}$ ]] \
		|| { echo "Public backend image must use a ghcr.io/kubedoio/rustshare-backend sha256 digest" >&2; exit 2; }
	[[ "${PUBLIC_BACKEND_IMAGE##*@}" == "${BACKEND_IMAGE##*@}" ]] \
		|| { echo "Public backend image digest must match the qualified backend image digest" >&2; exit 2; }
	CANONICAL_BACKEND_IMAGE="${PUBLIC_BACKEND_IMAGE}"
fi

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
	"${ROOT}/docker-compose.restore-drill.yml"
)
for compose_file in "${COMPOSE_FILES[@]}"; do
	[[ -f "${compose_file}" ]] || { echo "Missing release Compose file: ${compose_file}" >&2; exit 1; }
done
cp "${COMPOSE_FILES[@]}" "${BUNDLE_DIR}/"
cp -R "${ROOT}/docker" "${ROOT}/scripts" "${BUNDLE_DIR}/"
find "${BUNDLE_DIR}/scripts" -type d -name __pycache__ -prune -exec rm -rf {} +
cp "${ROOT}/config/buzz-compatibility.env" "${BUNDLE_DIR}/config/"
cp "${ROOT}/docs/DEPLOYMENT.md" "${ROOT}/docs/PRODUCTION_READINESS.md" \
	"${ROOT}/docs/upgrading.md" "${BUNDLE_DIR}/docs/"
cp "${ROOT}/docs/runbooks/customer-alpha.md" \
	"${ROOT}/docs/runbooks/backup-restore.md" \
	"${ROOT}/docs/runbooks/elembra-alpha.md" \
	"${ROOT}/docs/runbooks/docker-resource-safety.md" "${BUNDLE_DIR}/docs/runbooks/"

printf '%s\n' "${CANONICAL_BACKEND_IMAGE}" >"${BUNDLE_DIR}/container-images.txt"
if [[ "${CORE_ONLY}" == false ]]; then printf '%s\n' "${OBSERVER_IMAGE}" >>"${BUNDLE_DIR}/container-images.txt"; fi
if [[ -n "${PUBLIC_BACKEND_IMAGE}" ]]; then
	printf '%s\n' "${BACKEND_IMAGE}" >"${BUNDLE_DIR}/container-images.qualification.txt"
	if [[ "${CORE_ONLY}" == false ]]; then printf '%s\n' "${OBSERVER_IMAGE}" >>"${BUNDLE_DIR}/container-images.qualification.txt"; fi
fi
cat >"${BUNDLE_DIR}/RELEASE-MANIFEST.env" <<EOF
VERSION=${VERSION}
SOURCE_COMMIT=${SOURCE_COMMIT}
DEPLOYMENT_TOOLING_COMMIT=$(git -C "${ROOT}" rev-parse HEAD)
ELEMBRA_CORE_ONLY=${CORE_ONLY}
RUSTSHARE_BACKEND_IMAGE=${CANONICAL_BACKEND_IMAGE}
ELEMBRA_CHAT_OBSERVER_IMAGE=${OBSERVER_IMAGE}
EOF
if [[ -n "${QUALIFICATION_RUN_ID}" ]]; then
	cat >>"${BUNDLE_DIR}/RELEASE-MANIFEST.env" <<EOF
QUALIFICATION_RUN_ID=${QUALIFICATION_RUN_ID}
QUALIFICATION_ATTEMPT=${QUALIFICATION_ATTEMPT}
SOURCE_TREE=${SOURCE_TREE}
QUALIFICATION_ONLY=true
BACKEND_IMAGE_DIGEST=${BACKEND_IMAGE##*@}
OBSERVER_IMAGE_DIGEST=${OBSERVER_IMAGE##*@}
EOF
fi
if [[ -n "${PUBLIC_BACKEND_IMAGE}" ]]; then
	cat >>"${BUNDLE_DIR}/RELEASE-MANIFEST.env" <<EOF
RUSTSHARE_BACKEND_QUALIFICATION_IMAGE=${BACKEND_IMAGE}
RUSTSHARE_BUNDLE_PUBLIC_IMAGE_REFERENCE=true
EOF
fi

if [[ -n "${PUBLIC_BACKEND_IMAGE}" ]]; then
	if [[ "${BACKEND_IMAGE}" == "${CANONICAL_BACKEND_IMAGE}" ]]; then
		QUALIFICATION_GUIDANCE="\`container-images.qualification.txt\` records the same canonical references used by the qualification runner."
	else
		QUALIFICATION_GUIDANCE="\`container-images.qualification.txt\` records the exact staging references used by the qualification runner and must not be used on a clean host."
	fi
	IMAGE_REFERENCE_GUIDANCE="The canonical public image references are in \`container-images.txt\`.
${QUALIFICATION_GUIDANCE}"
else
	IMAGE_REFERENCE_GUIDANCE="The immutable image references are in \`container-images.txt\`."
fi

cat >"${BUNDLE_DIR}/INSTALL-RELEASE.md" <<EOF
# RustShare deployment bundle v${VERSION}

Source commit: \`${SOURCE_COMMIT}\`.

Verify the bundle contents before installation:

\`\`\`sh
sha256sum -c SHA256SUMS
\`\`\`

${IMAGE_REFERENCE_GUIDANCE} From this
directory, initialize the deployment and start it. For a private registry, first
authenticate Docker using approved operator credentials (\`docker login REGISTRY\`):

\`\`\`sh
export RUSTSHARE_BACKEND_IMAGE="\$(sed -n '1p' container-images.txt)"
export ELEMBRA_CHAT_OBSERVER_IMAGE="\$(sed -n '2p' container-images.txt)"
./scripts/elembra.sh init ${INIT_FLAGS}
./scripts/elembra.sh up
./scripts/elembra.sh status
\`\`\`

Core-only bundle: \`${CORE_ONLY}\`. Chat is excluded when this is true.

The release Compose profile uses digest-pinned images and binds nginx to
\`127.0.0.1:8080\`. Configure a same-host TLS reverse proxy before inviting
users. Read \`docs/runbooks/customer-alpha.md\` for administrator setup,
monitoring, support, and known limitations; use \`docs/runbooks/backup-restore.md\`
and \`docs/upgrading.md\` for recovery and upgrade procedures. The GitHub
release page contains the release notes and image provenance. The archive's
GitHub build-provenance attestation is separate from the registry-bound OCI
image attestations.
EOF
if [[ "${CORE_ONLY}" == true ]]; then
	sed -i '/^export ELEMBRA_CHAT_OBSERVER_IMAGE=/d' "${BUNDLE_DIR}/INSTALL-RELEASE.md"
fi

(
	cd "${BUNDLE_DIR}"
	find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum >SHA256SUMS
)

ARCHIVE="${OUT_DIR}/${BUNDLE_NAME}.tar.gz"
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -czf "${ARCHIVE}" -C "${STAGING_DIR}" "${BUNDLE_NAME}"
(
	cd "${OUT_DIR}"
	sha256sum "${BUNDLE_NAME}.tar.gz" >"${BUNDLE_NAME}.tar.gz.sha256"
)
printf '%s\n' "${ARCHIVE}"
