#!/usr/bin/env python3
"""Check a running disposable Elembra deployment and its Prometheus scrape.

Set H53_DISPOSABLE_ENVIRONMENT=true, H53_BACKEND_URL, H53_PROMETHEUS_URL,
and H53_METRICS_API_TOKEN in the isolated test environment. Use --checkpoint
before restarting its monitoring Compose services, then --verify-restart with
the saved checkpoint. The script never starts or restarts services.
"""

from __future__ import annotations

import datetime
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid


def get(url: str, token: str | None = None) -> tuple[int, bytes]:
    headers = {"Authorization": f"Bearer {token}"} if token is not None else {}
    request = urllib.request.Request(url, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def request_status(url: str, method: str) -> int:
    request = urllib.request.Request(url, method=method)
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code


def instant_query(prometheus_url: str, expression: str) -> float:
    query = urllib.parse.urlencode({"query": expression})
    status, body = get(f"{prometheus_url}/api/v1/query?{query}")
    if status != 200:
        raise RuntimeError(f"Prometheus query returned HTTP {status}")
    response = json.loads(body)
    if response.get("status") != "success" or not response.get("data", {}).get("result"):
        raise RuntimeError(f"Prometheus query has no result: {expression}")
    return float(response["data"]["result"][0]["value"][1])


def wait_for_healthy_query(prometheus_url: str, expression: str) -> float:
    deadline = time.monotonic() + 90
    last_error: Exception | None = None
    while time.monotonic() < deadline:
        try:
            value = instant_query(prometheus_url, expression)
            if value == 1:
                return value
            last_error = RuntimeError(f"query returned {value}: {expression}")
        except Exception as error:
            last_error = error
        time.sleep(2)
    raise RuntimeError(f"Prometheus target did not become healthy: {last_error}")


def verify_exposition(exposition: str, marker: str) -> None:
    if marker in exposition:
        raise RuntimeError("synthetic path or query marker appeared in exported metrics")
    if 'path="<spa_fallback>"' not in exposition:
        raise RuntimeError("SPA fallback traffic did not use its bounded path label")
    if 'path="/api/{*path}"' not in exposition and 'path="<unknown_api>"' not in exposition:
        raise RuntimeError("unknown API traffic did not use a bounded path label")
    if 'method="OTHER"' not in exposition:
        raise RuntimeError("extension method did not use the bounded OTHER label")


def prometheus_start_time(prometheus_url: str) -> float:
    status, body = get(f"{prometheus_url}/api/v1/status/runtimeinfo")
    if status != 200:
        raise RuntimeError(f"Prometheus runtime info returned HTTP {status}")
    start_time = json.loads(body).get("data", {}).get("startTime")
    if not start_time:
        raise RuntimeError("Prometheus runtime info omitted startTime")
    return datetime.datetime.fromisoformat(start_time.replace("Z", "+00:00")).timestamp()


def query_range(prometheus_url: str, expression: str, start: float, end: float) -> list[tuple[float, float]]:
    params = urllib.parse.urlencode(
        {"query": expression, "start": start, "end": end, "step": "2"}
    )
    status, body = get(f"{prometheus_url}/api/v1/query_range?{params}")
    if status != 200:
        raise RuntimeError(f"Prometheus range query returned HTTP {status}")
    response = json.loads(body)
    if response.get("status") != "success" or not response.get("data", {}).get("result"):
        raise RuntimeError(f"Prometheus range query has no result: {expression}")
    return [
        (float(timestamp), float(value))
        for timestamp, value in response["data"]["result"][0]["values"]
    ]


def verify_restart(prometheus_url: str, checkpoint_path: str) -> None:
    with open(checkpoint_path, encoding="utf-8") as checkpoint_file:
        checkpoint = json.load(checkpoint_file)
    old_start = float(checkpoint["prometheus_process_start_time"])
    checkpoint_time = float(checkpoint["checkpoint_time"])
    new_start = prometheus_start_time(prometheus_url)
    if new_start <= old_start or new_start < checkpoint_time:
        raise RuntimeError("Prometheus process start time did not advance after restart")

    samples = query_range(
        prometheus_url,
        'up{job="elembra-backend"}',
        checkpoint_time - 60,
        time.time(),
    )
    if not any(timestamp < new_start and value == 1 for timestamp, value in samples):
        raise RuntimeError("Prometheus did not retain a healthy pre-restart backend sample")
    if not any(timestamp >= new_start and value == 1 for timestamp, value in samples):
        raise RuntimeError("Prometheus did not record a healthy post-restart backend sample")

    status, body = get(f"{prometheus_url}/api/v1/rules")
    if status != 200:
        raise RuntimeError(f"Prometheus rules endpoint returned HTTP {status}")
    groups = json.loads(body).get("data", {}).get("groups", [])
    names = {rule.get("name") for group in groups for rule in group.get("rules", [])}
    if "ElembraBackendDown" not in names or "ElembraReadiness" not in names:
        raise RuntimeError("availability/readiness alert rules did not persist across restart")


def main() -> None:
    if os.environ.get("H53_DISPOSABLE_ENVIRONMENT") != "true":
        raise SystemExit("set H53_DISPOSABLE_ENVIRONMENT=true only on an isolated disposable host")

    backend_url = os.environ.get("H53_BACKEND_URL", "").rstrip("/")
    prometheus_url = os.environ.get("H53_PROMETHEUS_URL", "").rstrip("/")
    metrics_token = os.environ.get("H53_METRICS_API_TOKEN", "")
    if not backend_url or not prometheus_url or not metrics_token:
        raise SystemExit("H53_BACKEND_URL, H53_PROMETHEUS_URL, and H53_METRICS_API_TOKEN are required")
    if len(sys.argv) not in (1, 3) or (len(sys.argv) == 3 and sys.argv[1] not in ("--checkpoint", "--verify-restart")):
        raise SystemExit("usage: h53_monitoring_acceptance.py [--checkpoint FILE | --verify-restart FILE]")

    status, _ = get(f"{backend_url}/metrics")
    if status != 401:
        raise RuntimeError(f"unauthenticated /metrics returned HTTP {status}, expected 401")
    status, metrics = get(f"{backend_url}/metrics", metrics_token)
    if status != 200:
        raise RuntimeError(f"authenticated /metrics returned HTTP {status}, expected 200")

    marker = f"h53-synthetic-{uuid.uuid4().hex}"
    request_status(
        f"{backend_url}/unmatched/{marker}?query={marker}",
        "GET",
    )
    request_status(f"{backend_url}/api/unknown/{marker}?query={marker}", "GET")
    request_status(f"{backend_url}/unmatched-method/{marker}", "X-H53-EXTENSION")

    status, metrics = get(f"{backend_url}/metrics", metrics_token)
    if status != 200:
        raise RuntimeError(f"authenticated /metrics returned HTTP {status}, expected 200")
    exposition = metrics.decode("utf-8", errors="replace")
    verify_exposition(exposition, marker)

    backend_up = wait_for_healthy_query(prometheus_url, 'up{job="elembra-backend"}')
    readiness_up = wait_for_healthy_query(
        prometheus_url, 'probe_success{job="elembra-readiness"}'
    )
    nginx_up = wait_for_healthy_query(prometheus_url, 'probe_success{job="elembra-nginx"}')
    alertmanager_up = wait_for_healthy_query(
        prometheus_url, 'up{job="elembra-alertmanager"}'
    )

    restart_result = "not_requested"
    if len(sys.argv) == 3 and sys.argv[1] == "--checkpoint":
        checkpoint = {
            "prometheus_process_start_time": prometheus_start_time(prometheus_url),
            "checkpoint_time": time.time(),
        }
        with open(sys.argv[2], "x", encoding="utf-8") as checkpoint_file:
            json.dump(checkpoint, checkpoint_file)
        restart_result = "checkpoint_written"
    elif len(sys.argv) == 3:
        verify_restart(prometheus_url, sys.argv[2])
        restart_result = "pass"

    print(
        json.dumps(
            {
                "status": "pass",
                "metrics_authentication": "pass",
                "bounded_metric_labels": "pass",
                "backend_scrape": "pass",
                "readiness_probe": "pass",
                "nginx_target": "pass",
                "alertmanager_target": "pass",
                "monitoring_restart_persistence": restart_result,
                "backend_up": backend_up,
                "readiness_up": readiness_up,
                "nginx_up": nginx_up,
                "alertmanager_up": alertmanager_up,
            },
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(1) from error
