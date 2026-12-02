#!/usr/bin/env bash
# scripts/run-chat-e2e.sh
# Real Buzz relay probe for the Chat v1 publish path: signs an event (kind-9
# stream message scoped by ["h", <channel-uuid>] when BUZZ_CHANNEL_ID is a
# channel UUID, else the legacy kind-1 note) and publishes it over NIP-42
# against an operator-supplied disposable relay (ADR-0034 recipe), plus a
# MANUAL revocation checklist — the 9030/9031 relay orchestration needs the
# relay's own admin CLI, so revocation is not automated here (the Elembra-side
# read-gate half is automated in backend/tests/chat_app_read_test.rs).
# Required env:
#   BUZZ_RELAY_IMAGE   pinned Buzz relay image; use config/buzz-compatibility.env
#   BUZZ_RELAY_WS      wss:// or ws:// URL of the started relay
#   BUZZ_SERVICE_SK    hex service/bridge key with relay admin authority
# Optional:
#   BUZZ_RELAY_PORT    host port mapped to the relay's 7447 (default 7447)
#   BUZZ_CHANNEL_ID    publish a kind-9 stream message scoped to this channel
#                      UUID (default: legacy kind-1 note, for relays with no
#                      channel or name-based channels)
#   ELEMBRA_API        Elembra API base (default http://localhost:8080/api/v1)
#   ADMIN_EMAIL / ADMIN_PASSWORD   for the Elembra-side binding steps
set -euo pipefail

# Run from anywhere: the probe lives under frontend/ relative to the repo root.
cd "$(dirname "$0")/.."

: "${BUZZ_RELAY_IMAGE:?set BUZZ_RELAY_IMAGE to the Buzz relay docker image}"
: "${BUZZ_RELAY_WS:?set BUZZ_RELAY_WS to the relay websocket URL}"
: "${BUZZ_SERVICE_SK:?set BUZZ_SERVICE_SK to a relay admin service secret key}"
ELEMBRA_API="${ELEMBRA_API:-http://localhost:8080/api/v1}"

echo "== 1. start disposable relay =="
RELAY_CONTAINER_NAME="rustshare-buzz-proof-${BASHPID}"
RELAY_CONTAINER_ID=""
cleanup_relay() {
  if [[ -z "${RELAY_CONTAINER_ID}" ]]; then
    return 0
  fi
  docker inspect --format '{{.Id}} {{index .Config.Labels "org.rustshare.owner"}}' "${RELAY_CONTAINER_ID}" |
    grep -Fx "${RELAY_CONTAINER_ID} rustshare-chat-e2e" >/dev/null || {
      echo "Refusing to stop relay container without matching identity and owner label: ${RELAY_CONTAINER_ID}" >&2
      return 1
    }
  docker stop "${RELAY_CONTAINER_ID}" >/dev/null
}
trap cleanup_relay EXIT
RELAY_CONTAINER_ID="$(docker run -d --rm --name "${RELAY_CONTAINER_NAME}" \
  --label org.rustshare.owner=rustshare-chat-e2e \
  --label org.rustshare.run-id="${BASHPID}" \
  -e BUZZ_REQUIRE_RELAY_MEMBERSHIP=true \
  -p "${BUZZ_RELAY_PORT:-7447}:7447" \
  "$BUZZ_RELAY_IMAGE")"

echo "== 2. publish a signed event (kind 9 with a UUID BUZZ_CHANNEL_ID, else kind 1) =="
# Retry while the relay is still booting: the probe exits 1 on any failure,
# and step 2 expects success.
for attempt in $(seq 1 15); do
  if node frontend/scripts/chat-relay-probe.mjs "$BUZZ_RELAY_WS" "$BUZZ_SERVICE_SK" "chat-e2e hello $(date +%s)"; then
    break
  fi
  echo "relay not ready (attempt $attempt/15), retrying in 2s…"
  sleep 2
  if [ "$attempt" = 15 ]; then
    echo "probe failed after 15 attempts; is the relay up at $BUZZ_RELAY_WS?" >&2
    exit 1
  fi
done

echo "== 3. revocation denial (relay-side) — MANUAL =="
echo "Publish accepted above; after the relay revokes the member (kind 9031),"
echo "re-run the probe with the same key — it must exit 1. Orchestrate the"
echo "9030/9031 admission/revocation with the relay's own admin CLI; Elembra's"
echo "bridge already emits these commands (backend/crates/server/src/buzz_bridge.rs)."
echo "This step is a manual checklist, not an automated assertion."

echo "== 4. Elembra-side read gate after revocation =="
echo "Covered by backend/tests/chat_app_read_test.rs (revoked_binding_denies_reads);"
echo "run it with DATABASE_URL set. See docs/superpowers/specs/2026-08-12-elembra-chat-app-v1-design.md §8."

echo "publish probe complete (revocation steps 3-4 are manual)"
