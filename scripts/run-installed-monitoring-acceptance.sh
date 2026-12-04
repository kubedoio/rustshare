#!/usr/bin/env bash
# Disposable GitHub runner only: exercise the installed monitoring route with a real outage.
set -euo pipefail
: "${GITHUB_ACTIONS:?This acceptance harness requires an isolated GitHub Actions runner}"
: "${COMPOSE_PROJECT_NAME:?Set the installed deployment project}"
: "${METRICS_API_TOKEN:?Set the installed backend metrics token}"
: "${REPORT_DIR:?Set the acceptance evidence directory}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}"
work="$(mktemp -d)"
monitor_project="${COMPOSE_PROJECT_NAME}-monitoring"
export ELEMBRA_COMPOSE_NETWORK="${COMPOSE_PROJECT_NAME}_default" GRAFANA_ADMIN_PASSWORD=unused-disposable-profile
export PROMETHEUS_HOST_PORT=19090 ALERTMANAGER_HOST_PORT=19093 BLACKBOX_EXPORTER_HOST_PORT=19115
backend="$(docker ps -q --filter "label=com.docker.compose.project=${COMPOSE_PROJECT_NAME}" --filter label=com.docker.compose.service=backend)"
[[ -n "${backend}" && "${backend}" != *$'\n'* ]]
receiver_pid=""
wait_ready() {
  for attempt in $(seq 1 60); do
    if curl -fsS "${BASE_URL:-http://127.0.0.1}/health/ready" >/dev/null; then return 0; fi
    sleep 2
  done
  echo "Backend readiness did not recover after the monitoring outage" >&2
  return 1
}
monitor() { docker compose -p "${monitor_project}" -f docker-compose.monitoring.yml -f "${work}/override.yml" "$@"; }
cleanup() {
  status=$?
  trap - EXIT
  if docker start "${backend}" >/dev/null; then wait_ready || status=1; else status=1; fi
  monitor down >/dev/null || status=1
  if [[ -n "${receiver_pid}" ]]; then kill "${receiver_pid}" 2>/dev/null || true; fi
  rm -rf "${work}"
  exit "${status}"
}
trap cleanup EXIT
cat > "${work}/alertmanager.yml" <<'CONFIG'
route:
  receiver: disposable-acceptance
  group_wait: 1s
  group_interval: 5s
  repeat_interval: 1h
receivers:
  - name: disposable-acceptance
    webhook_configs:
      - url: http://host.docker.internal:19094/alerts
CONFIG
cat > "${work}/override.yml" <<CONFIG
services:
  alertmanager:
    extra_hosts:
      - host.docker.internal:host-gateway
    volumes:
      - ${work}/alertmanager.yml:/etc/alertmanager/alertmanager.yml:ro
CONFIG
chmod 755 "${work}"
chmod 644 "${work}/alertmanager.yml"
python3 scripts/installed-alert-receiver.py --output "${REPORT_DIR}/installed-alert.json" &
receiver_pid=$!
monitor up -d prometheus alertmanager blackbox-exporter
for attempt in $(seq 1 60); do
  if curl -fsS http://127.0.0.1:19090/api/v1/targets > "${work}/targets.json" && python3 - "${work}/targets.json" <<'PY'
import json,sys
rows=json.load(open(sys.argv[1]))['data']['activeTargets']
required={'elembra-backend','elembra-nginx','elembra-alertmanager','elembra-readiness'}
assert required <= {r['labels']['job'] for r in rows if r['health']=='up'}
PY
  then
    curl -fsSG http://127.0.0.1:19090/api/v1/query \
      --data-urlencode 'query=probe_success{job=~"elembra-nginx|elembra-readiness"}' > "${work}/probes.json"
    if python3 - "${work}/probes.json" <<'PYPROBES'
import json,sys
rows=json.load(open(sys.argv[1]))['data']['result']
assert {r['metric']['job'] for r in rows if float(r['value'][1]) == 1} == {'elembra-nginx','elembra-readiness'}
PYPROBES
    then
      cp "${work}/targets.json" "${REPORT_DIR}/installed-monitoring-targets.json"
      cp "${work}/probes.json" "${REPORT_DIR}/installed-monitoring-probes.json"
      break
    fi
  fi
  [[ "${attempt}" != 60 ]] || exit 1
  sleep 2
done
docker stop "${backend}" >/dev/null
for attempt in $(seq 1 120); do
  if [[ -s "${REPORT_DIR}/installed-alert.json" ]]; then
    docker start "${backend}" >/dev/null
    wait_ready
    printf 'MONITORING_SCRAPE=passed\nACTIONABLE_ALERT_DELIVERY=passed\nMONITORING_OUTAGE_RECOVERY=passed\n' > "${REPORT_DIR}/installed-monitoring.env"
    exit 0
  fi
  sleep 2
done
echo 'Expected actionable backend outage alert was not delivered' >&2
exit 1
