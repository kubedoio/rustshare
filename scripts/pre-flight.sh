#!/usr/bin/env bash
#
# pre-flight.sh
#
# Deployment pre-flight checker. Verifies that all required secrets exist
# in the local .env file, generates values that are missing, preserves existing
# values, and exports them for docker-compose. Invalid existing values fail closed.
#
# Usage:
#   source ./scripts/pre-flight.sh
#   docker compose up -d
#
#   # Or non-interactive:
#   . ./scripts/pre-flight.sh && docker compose up -d
#

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${REPO_ROOT}"

ENV_FILE="${REPO_ROOT}/.env"

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

require_command() {
	local command_name="$1"
	if ! command -v "${command_name}" >/dev/null 2>&1; then
		echo "Missing required command: ${command_name}" >&2
		exit 1
	fi
}

info() {
	printf "\033[1;34mℹ\033[0m %s\n" "$1"
}

ok() {
	printf "\033[1;32m✓\033[0m %s\n" "$1"
}

warn() {
	printf "\033[1;33m⚠\033[0m %s\n" "$1" >&2
}

error() {
	printf "\033[1;31m✗\033[0m %s\n" "$1" >&2
}

# Read a variable from .env (ignores comments, handles simple KEY=VAL lines,
# strips inline comments and surrounding quotes).
env_get() {
	local key="$1"
	local file="${2:-${ENV_FILE}}"
	if [[ ! -f "${file}" ]]; then
		return 1
	fi
	# Use grep to find the line, strip comments, extract value
	local line
	line="$(grep "^${key}=" "${file}" 2>/dev/null | tail -n 1 || true)"
	if [[ -z "${line}" ]]; then
		return 1
	fi
	local value
	value="${line#*=}"
	# Strip surrounding whitespace. A # inside a quoted value is data, not a comment.
	value="$(printf '%s' "${value}" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
	# Strip matching surrounding quotes.
	if [[ "${value}" == \"*\" ]]; then
		value="${value#\"}"
		value="${value%\"}"
	elif [[ "${value}" == \'*\' ]]; then
		value="${value#\'}"
		value="${value%\'}"
	else
		value="$(printf '%s' "${value}" | sed 's/[[:space:]]#.*//' | sed 's/[[:space:]]*$//')"
	fi
	printf '%s' "${value}"
}

# Update an existing key=value pair in .env, or append it if absent.
# Uses a temp file to avoid duplicate keys.
env_update_or_set() {
	local key="$1"
	local value="$2"
	ENV_UPDATE_KEY="${key}" ENV_UPDATE_VALUE="${value}" python3 - "${ENV_FILE}" <<'PY'
import os
import sys
from pathlib import Path

path = Path(sys.argv[1])
key, value = os.environ["ENV_UPDATE_KEY"], os.environ["ENV_UPDATE_VALUE"]
lines = path.read_text(encoding="utf-8").splitlines()
updated = []
found = False
for line in lines:
    if line.startswith(key + "="):
        if not found:
            updated.append(f"{key}={value}")
            found = True
    else:
        updated.append(line)
if not found:
    updated.append(f"{key}={value}")
temporary = path.with_name(path.name + ".tmp")
temporary.write_text("\n".join(updated) + "\n", encoding="utf-8")
temporary.chmod(0o600)
temporary.replace(path)
PY
}

# Rebuild a postgres(ql):// URL with a new password, preserving user, host,
# port, database, and query parameters. Prints the updated URL on stdout and
# returns 0 on success. If the URL cannot be parsed safely, prints nothing and
# returns 1.
rebuild_database_url_password() {
	local url="$1"
	local new_password="$2"

	# Prefer Python's urllib.parse for robust handling of special characters,
	# percent-encoding, query parameters, IPv6 hosts, and non-standard ports.
	if command -v python3 >/dev/null 2>&1; then
		REBUILD_DB_URL="$url" REBUILD_DB_PASSWORD="$new_password" python3 - <<'PY'
import os
import sys
from urllib.parse import urlparse, urlunparse
url, password = os.environ["REBUILD_DB_URL"], os.environ["REBUILD_DB_PASSWORD"]
parsed = urlparse(url)
if parsed.scheme not in ("postgres", "postgresql"):
    sys.exit(1)
user = parsed.username or ""
host = parsed.hostname or ""
port = f":{parsed.port}" if parsed.port is not None else ""
netloc = f"{user}:{password}@{host}{port}"
print(urlunparse((parsed.scheme, netloc, parsed.path, parsed.params, parsed.query, parsed.fragment)))
PY
		return 0
	fi

	# Bash fallback for the common case: postgres://user:password@host:port/db?params
	if [[ "${url}" =~ ^postgres(ql)?://([^:@]+):[^@]+@(.+)$ ]]; then
		printf 'postgres%s://%s:%s@%s' "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "${new_password}" "${BASH_REMATCH[3]}"
		return 0
	fi

	return 1
}

# Generate a strong secret (machine-only)
generate_secret() {
	openssl rand -base64 32
}

# Generate a strong password (URL-safe hex — avoids / and + that break DATABASE_URL)
generate_password() {
	openssl rand -hex 32
}

# Generate an S3-compatible access key (alphanumeric, <=20 chars)
generate_access_key() {
	openssl rand -base64 64 | tr -dc 'A-Za-z0-9' | head -c 20
}

# ---------------------------------------------------------------------------
# Secret definitions
# ---------------------------------------------------------------------------

# Each entry: VAR_NAME|TYPE|MIN_LENGTH|WEAK_DEFAULTS
# TYPE: secret (required machine key), optional_secret, password, or access_key
# WEAK_DEFAULTS: pipe-separated list of known-bad values
SECRET_SPECS=(
	"JWT_SECRET|secret|32|"
	"RUSTSHARE_SECRET_ENCRYPTION_KEY|secret|32|"
	"RUSTSHARE_CHAT_WEBHOOK_SECRET|secret|32|"
	"RUSTSHARE_SCIM_BEARER_TOKEN|optional_secret|32|"
	"METRICS_API_TOKEN|optional_secret|32|"
	"RUSTSHARE_MEMORY_WORKER_SECRET|optional_secret|32|"
	"RUSTSHARE_CHAT_BRIDGE_SECRET_KEY|optional_secret|32|"
	"BUZZ_SERVICE_SK|optional_secret|32|"
	"BUZZ_RELAY_PRIVATE_KEY|optional_secret|32|"
	"AWS_SECRET_ACCESS_KEY|optional_secret|32|"
	"OIDC_CLIENT_SECRET|optional_secret|32|"
	"OIDC_MOBILE_CLIENT_SECRET|optional_secret|32|"
	"RUSTSHARE_CALENDAR_GOOGLE_CLIENT_SECRET|optional_secret|32|"
	"RUSTSHARE_CALENDAR_MICROSOFT_CLIENT_SECRET|optional_secret|32|"
	"ELEMBRA_LLM_API_KEY|optional_secret|32|"
	"POSTGRES_PASSWORD|password|16|changeme"
	"RUSTFS_ROOT_USER|access_key|4|rustfsadmin"
	"RUSTFS_ROOT_PASSWORD|password|16|rustfsadmin"
	"RUSTSHARE_DEMO_VIEWER_PASSWORD|optional_password|12|"
	# Bundled Buzz Chat backing services (docker-compose.alpha.yml fails
	# closed when these are unset; elembra.sh init --with-chat provisions them).
	"BUZZ_POSTGRES_PASSWORD|optional_password|16|buzz_dev"
	"BUZZ_RUSTFS_ACCESS_KEY|optional_access_key|4|buzz_dev"
	"BUZZ_RUSTFS_SECRET_KEY|optional_password|16|buzz_dev|buzz_dev_secret"
)

# Variables that docker-compose requires but are not secrets (we just check presence)
REQUIRED_NON_SECRETS=(
	"DATABASE_URL"
	"VITE_API_URL"
	"VITE_WS_URL"
)

# ---------------------------------------------------------------------------
# Preflight checks
# ---------------------------------------------------------------------------

require_command openssl

# ---------------------------------------------------------------------------
# .env existence
# ---------------------------------------------------------------------------

if [[ ! -f "${ENV_FILE}" ]]; then
	if [[ -f "${REPO_ROOT}/.env.example" ]]; then
		warn ".env not found — copying from .env.example"
		cp "${REPO_ROOT}/.env.example" "${ENV_FILE}"
		chmod 600 "${ENV_FILE}"
	else
		error ".env not found and .env.example is missing. Cannot continue."
		exit 1
	fi
fi

# ---------------------------------------------------------------------------
# Backup .env before any modifications
# ---------------------------------------------------------------------------

require_command python3
SECRET_CHECKER="${REPO_ROOT}/scripts/check_secret_specs.py"
if ! python3 "${SECRET_CHECKER}" check --env-file "${ENV_FILE}" --allow-missing; then
	error "Configured machine secrets failed policy checks; no values were changed."
	exit 1
fi

BACKUP_FILE="${ENV_FILE}.backup.$(date +%Y%m%d%H%M%S)"
cp "${ENV_FILE}" "${BACKUP_FILE}"
chmod 600 "${BACKUP_FILE}"
info ".env backed up to ${BACKUP_FILE}"

# Remember the original POSTGRES_PASSWORD so a newly generated value can keep
# DATABASE_URL in sync.
ORIGINAL_POSTGRES_PASSWORD=""
if env_get "POSTGRES_PASSWORD" >/dev/null 2>&1; then
	ORIGINAL_POSTGRES_PASSWORD="$(env_get "POSTGRES_PASSWORD")"
fi

# ---------------------------------------------------------------------------
# Check / generate secrets
# ---------------------------------------------------------------------------

GENERATED_COUNT=0
DERIVED_COUNT=0
OK_COUNT=0
CHAT_PROFILE_ENABLED=false
if [[ "$(env_get "ELEMBRA_CORE_ONLY" 2>/dev/null || true)" == "false" ]]; then
	CHAT_PROFILE_ENABLED=true
fi

for spec in "${SECRET_SPECS[@]}"; do
	IFS='|' read -r var_name var_type min_len weak_defaults <<< "${spec}"

	current_value=""
	if env_get "${var_name}" >/dev/null 2>&1; then
		current_value="$(env_get "${var_name}")"
	fi
	if [[ "${var_type}" == "optional_secret" ]]; then
		if [[ -n "${current_value}" ]]; then
			ok "${var_name}"
			OK_COUNT=$((OK_COUNT + 1))
			export "${var_name}=${current_value}"
		fi
		continue
	fi

	# Check if missing
	is_missing=0
	is_weak=0

	if [[ -z "${current_value}" ]]; then
		is_missing=1
	elif [[ "${#current_value}" -lt "${min_len}" ]]; then
		is_weak=1
	else
		# Check against known weak defaults
		IFS='|' read -r -a weak_array <<< "${weak_defaults}"
		for weak in "${weak_array[@]}"; do
			if [[ -n "${weak}" && "${current_value}" == "${weak}" ]]; then
				is_weak=1
				break
			fi
		done
	fi

	if [[ "${is_missing}" -eq 1 ]]; then
		if [[ "${var_type}" == optional_* ]]; then
			if [[ "${CHAT_PROFILE_ENABLED}" != true || "${var_name}" != BUZZ_* ]]; then
				continue
			fi
			var_type="${var_type#optional_}"
		fi
		new_value=""
		if [[ "${var_type}" == "secret" ]]; then
			new_value="$(generate_secret)"
		elif [[ "${var_type}" == "access_key" ]]; then
			new_value="$(generate_access_key)"
		else
			new_value="$(generate_password)"
		fi
		env_update_or_set "${var_name}" "${new_value}"
		warn "${var_name} was missing — generated and added to .env"
		GENERATED_COUNT=$((GENERATED_COUNT + 1))
	elif [[ "${is_weak}" -eq 1 ]]; then
		error "${var_name} is weak; it was preserved. Replace it manually and rerun pre-flight."
		exit 1
	else
		ok "${var_name}"
		OK_COUNT=$((OK_COUNT + 1))
	fi

	# Export for docker-compose use
	export "${var_name}=$(env_get "${var_name}")"
done

# ---------------------------------------------------------------------------
# Derive AWS credentials from RustFS root credentials
# ---------------------------------------------------------------------------
# For the default RustFS deployment, AWS_ACCESS_KEY_ID / AWS_SECRET_ACCESS_KEY
# must match RustFS root credentials. If you are using real AWS S3, override
# these variables in .env instead of relying on this derivation.
#
# We only overwrite the derived variables when they are empty or still set to a
# known weak default ("rustfsadmin"). Any non-empty, non-default value is treated
# as user-supplied and is preserved so that real S3 credentials are not clobbered.
RUSTFS_ROOT_USER_VALUE="$(env_get "RUSTFS_ROOT_USER")"
RUSTFS_ROOT_PASSWORD_VALUE="$(env_get "RUSTFS_ROOT_PASSWORD")"

is_derived_weak_default() {
	local value="$1"
	[[ -z "${value}" || "${value}" == "rustfsadmin" ]]
}

if [[ -n "${RUSTFS_ROOT_USER_VALUE}" && -n "${RUSTFS_ROOT_PASSWORD_VALUE}" ]]; then
	for derived_var in AWS_ACCESS_KEY_ID; do
		current_derived=""
		if env_get "${derived_var}" >/dev/null 2>&1; then
			current_derived="$(env_get "${derived_var}")"
		fi
		if is_derived_weak_default "${current_derived}"; then
			env_update_or_set "${derived_var}" "${RUSTFS_ROOT_USER_VALUE}"
			warn "${derived_var} was empty/weak — derived from RUSTFS_ROOT_USER in .env"
			DERIVED_COUNT=$((DERIVED_COUNT + 1))
			export "${derived_var}=${RUSTFS_ROOT_USER_VALUE}"
		else
			export "${derived_var}=${current_derived}"
		fi
		ok "${derived_var}"
	done

	for derived_var in AWS_SECRET_ACCESS_KEY; do
		current_derived=""
		if env_get "${derived_var}" >/dev/null 2>&1; then
			current_derived="$(env_get "${derived_var}")"
		fi
		if is_derived_weak_default "${current_derived}"; then
			env_update_or_set "${derived_var}" "${RUSTFS_ROOT_PASSWORD_VALUE}"
			warn "${derived_var} was empty/weak — derived from RUSTFS_ROOT_PASSWORD in .env"
			DERIVED_COUNT=$((DERIVED_COUNT + 1))
			export "${derived_var}=${RUSTFS_ROOT_PASSWORD_VALUE}"
		else
			export "${derived_var}=${current_derived}"
		fi
		ok "${derived_var}"
	done
fi

# These feature-specific secrets are required only when their modes are active.
if [[ "$(env_get "RUSTSHARE_CHAT_AUTHORITY" 2>/dev/null || true)" == "buzz" ]] && [[ -z "$(env_get "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY" 2>/dev/null || true)" ]]; then
	env_update_or_set "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY" "$(openssl rand -hex 32)"
	warn "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY was missing for buzz authority — generated and added to .env"
	GENERATED_COUNT=$((GENERATED_COUNT + 1))
fi
if [[ "$(env_get "RUSTSHARE_MEMORY_EXECUTION_MODE" 2>/dev/null || true)" == "external" ]] && [[ -z "$(env_get "RUSTSHARE_MEMORY_WORKER_SECRET" 2>/dev/null || true)" ]]; then
	env_update_or_set "RUSTSHARE_MEMORY_WORKER_SECRET" "$(generate_secret)"
	warn "RUSTSHARE_MEMORY_WORKER_SECRET was missing for enabled memory worker — generated and added to .env"
	GENERATED_COUNT=$((GENERATED_COUNT + 1))
fi

if ! python3 "${SECRET_CHECKER}" check --env-file "${ENV_FILE}"; then
	error "Machine-secret policy checks failed; inspect the variable names above."
	exit 1
fi

# ---------------------------------------------------------------------------
# Auto-construct or sync DATABASE_URL
# ---------------------------------------------------------------------------

db_url=""
if env_get "DATABASE_URL" >/dev/null 2>&1; then
	db_url="$(env_get "DATABASE_URL")"
fi

if [[ -z "${db_url}" ]]; then
	env_update_or_set "DATABASE_URL" "postgres://rustshare:${POSTGRES_PASSWORD}@postgres:5432/rustshare"
	warn "DATABASE_URL was empty — auto-constructed from POSTGRES_PASSWORD"
elif [[ "${ORIGINAL_POSTGRES_PASSWORD}" != "${POSTGRES_PASSWORD}" ]]; then
	# POSTGRES_PASSWORD was generated; keep DATABASE_URL in sync while
	# preserving host, port, database, and query parameters.
	updated_url=""
	if updated_url="$(rebuild_database_url_password "${db_url}" "${POSTGRES_PASSWORD}")"; then
		if [[ "${updated_url}" != "${db_url}" ]]; then
			env_update_or_set "DATABASE_URL" "${updated_url}"
			warn "DATABASE_URL password updated to match generated POSTGRES_PASSWORD"
		fi
	else
		warn "POSTGRES_PASSWORD was generated but DATABASE_URL could not be parsed automatically"
		warn "Update DATABASE_URL manually to use the new POSTGRES_PASSWORD"
	fi
fi

# ---------------------------------------------------------------------------
# Check required non-secrets
# ---------------------------------------------------------------------------

for var_name in "${REQUIRED_NON_SECRETS[@]}"; do
	if env_get "${var_name}" >/dev/null 2>&1; then
		value="$(env_get "${var_name}")"
		if [[ -n "${value}" ]]; then
			ok "${var_name}"
			export "${var_name}=${value}"
		else
			warn "${var_name} is present but empty"
		fi
	else
		warn "${var_name} is missing from .env"
	fi
done

# Buzz identity consistency is validated by the containerized Chat bootstrap.
# Keeping this pre-flight shell-only is important: a clean operator must not
# install host Node/npm just to initialize the managed Chat runtime.

# ---------------------------------------------------------------------------
# Summary
# ---------------------------------------------------------------------------

TOTAL_ISSUES="${GENERATED_COUNT}"

echo
echo "─────────────────────────────────────────"
echo "Pre-flight Summary"
echo "─────────────────────────────────────────"
echo "Secrets OK:              ${OK_COUNT}"
echo "Secrets generated:       ${GENERATED_COUNT}"
echo "AWS credentials derived: ${DERIVED_COUNT}"
echo "Total issues:            ${TOTAL_ISSUES}"
echo

# ---------------------------------------------------------------------------
# Admin bootstrap warning
# ---------------------------------------------------------------------------

echo
warn "Admin password is NOT stored in .env"
echo "  On first boot, the backend generates a random admin password ONCE and"
echo "  writes it to a bootstrap file inside the container. The file lives in"
echo "  container-local storage and does NOT survive container recreation —"
echo "  record the password immediately after first start:"
echo "    scripts/read-bootstrap-password.sh \"\$(docker compose ps -q backend)\""
echo "  The path is configurable via RUSTSHARE_BOOTSTRAP_PASSWORD_FILE."
echo "  Durable alternative: set RUSTSHARE_ADMIN_PASSWORD in .env BEFORE first"
echo "  start (an empty value is treated as unset). Log in, then change the"
echo "  password immediately."
echo

if [[ "${TOTAL_ISSUES}" -gt 0 ]]; then
	info "New values have been appended to ${ENV_FILE}"
	info "A backup was saved to ${BACKUP_FILE}"
	info "Review the generated values, then run:"
	echo "    docker compose up -d"
else
	info "All required secrets are present and strong."
	info "You can now run:"
	echo "    docker compose up -d"
fi
