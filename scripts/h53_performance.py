#!/usr/bin/env python3
"""Synthetic, run-scoped Files/Notes performance acceptance for disposable RustShare deployments.

This records measurements only; it has no performance pass/fail thresholds.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import http.cookiejar
import json
import os
import platform
import re
import resource
import statistics
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

PROFILES = {
    "A": {"users": 15, "workers": 5, "suggested_vcpu": 4, "suggested_gib": 16},
    "B": {"users": 50, "workers": 15, "suggested_vcpu": 8, "suggested_gib": 32},
    "C": {"users": 100, "workers": 30, "suggested_vcpu": 16, "suggested_gib": 64},
}
EMAIL_PREFIX = "h53-perf-"
SYNTHETIC_DOMAIN = ".test"
ID_RE = re.compile(r"^[0-9a-f]{32}$")
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
DIGEST_RE = re.compile(r"^sha256:[0-9a-f]{64}$")


class RejectRedirectHandler(urllib.request.HTTPRedirectHandler):
    """Keep requests inside the explicitly approved origin."""

    def redirect_request(self, req, fp, code, msg, headers, new_url):
        return None


def require_disposable_environment(environ: dict[str, str] | None = None) -> None:
    env = os.environ if environ is None else environ
    if env.get("H53_DISPOSABLE_ENVIRONMENT") != "true":
        raise ValueError("set H53_DISPOSABLE_ENVIRONMENT=true only for an isolated disposable deployment")


def load_users(path: Path, expected_count: int) -> list[dict[str, str]]:
    mode = path.stat().st_mode
    if mode & 0o077:
        raise ValueError("synthetic credential file must not be readable by group or others")
    if path.stat().st_size > 64 * 1024:
        raise ValueError("synthetic credential file exceeds 64 KiB")
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or set(data) != {"users"} or not isinstance(data["users"], list):
        raise ValueError("credential file must contain only a users array")
    users = data["users"]
    if len(users) != expected_count:
        raise ValueError(f"profile requires exactly {expected_count} pre-provisioned synthetic users")
    emails: set[str] = set()
    for user in users:
        if not isinstance(user, dict) or set(user) != {"email", "password", "tenant_id"}:
            raise ValueError("each synthetic user must contain email, password, and tenant_id only")
        email, password, tenant_id = (user["email"], user["password"], user["tenant_id"])
        if not all(isinstance(value, str) and value for value in (email, password, tenant_id)):
            raise ValueError("synthetic user fields must be non-empty strings")
        local, _, domain = email.partition("@")
        if not local.startswith(EMAIL_PREFIX) or not domain.endswith(SYNTHETIC_DOMAIN):
            raise ValueError("users must use h53-perf-* synthetic addresses in the .test domain")
        if email in emails:
            raise ValueError("duplicate synthetic user email")
        emails.add(email)
        try:
            uuid.UUID(tenant_id)
        except ValueError as error:
            raise ValueError("tenant_id must be a UUID") from error
    return users


def validate_target(base_url: str, approved_hosts: list[str]) -> str:
    if not approved_hosts:
        raise ValueError("supply at least one exact --approved-host")
    approved = {host.lower() for host in approved_hosts}
    if any(not host or host != host.strip() or "://" in host or "/" in host or "@" in host for host in approved):
        raise ValueError("approved hosts must be bare hostnames or IP addresses")
    try:
        parsed = urllib.parse.urlsplit(base_url)
        host = parsed.hostname or ""
        port = parsed.port
    except ValueError as error:
        raise ValueError("target URL has an invalid host or port") from error
    if (
        parsed.scheme not in {"http", "https"}
        or not parsed.netloc
        or parsed.netloc.endswith(":")
        or not host
        or parsed.username is not None
        or parsed.password is not None
        or parsed.query
        or parsed.fragment
        or "?" in base_url
        or "#" in base_url
        or parsed.path not in {"", "/"}
        or host.endswith(".")
    ):
        raise ValueError("target must be a bare absolute HTTP(S) origin without credentials, path, query, or fragment")
    host = host.lower()
    if host not in approved:
        raise ValueError("target host is not in the exact approved-host list")
    loopback = host in {"localhost", "127.0.0.1", "::1"}
    if parsed.scheme != "https" and not loopback:
        raise ValueError("non-loopback targets must use HTTPS")
    if parsed.scheme == "https" and port not in {None, 443}:
        raise ValueError("HTTPS targets must use the default port 443")
    return base_url.rstrip("/")


class Measurements:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.durations: dict[str, list[float]] = defaultdict(list)
        self.errors: Counter[str] = Counter()
        self.timeouts: Counter[str] = Counter()
        self.counts: Counter[str] = Counter()
        self.generated_bytes = 0
        self.cleanup_failures = 0

    def record(self, name: str, started: float, *, ok: bool, error: str | None = None) -> None:
        elapsed = time.perf_counter() - started
        with self.lock:
            self.durations[name].append(elapsed)
            self.counts[name] += 1
            if not ok:
                self.errors[name] += 1
                if error == "timeout":
                    self.timeouts[name] += 1

    def summary(self, duration_seconds: float) -> dict[str, Any]:
        with self.lock:
            durations = {name: list(values) for name, values in self.durations.items()}
            errors = dict(self.errors)
            timeouts = dict(self.timeouts)
            counts = dict(self.counts)
            generated_bytes = self.generated_bytes
            cleanup_failures = self.cleanup_failures
        operations = {}
        for name, values in sorted(durations.items()):
            ordered = sorted(values)
            operations[name] = {
                "count": len(ordered),
                "errors": errors.get(name, 0),
                "timeouts": timeouts.get(name, 0),
                "p50_ms": percentile(ordered, 0.50) * 1000,
                "p95_ms": percentile(ordered, 0.95) * 1000,
                "p99_ms": percentile(ordered, 0.99) * 1000,
                "mean_ms": statistics.fmean(ordered) * 1000,
            }
        total = sum(
            count for name, count in counts.items()
            if not name.startswith("auth_") and not name.startswith("cleanup_")
        )
        return {
            "duration_seconds": duration_seconds,
            "throughput_ops_per_second": total / duration_seconds if duration_seconds else 0,
            "total_operations": total,
            "total_errors": sum(errors.values()),
            "total_timeouts": sum(timeouts.values()),
            "cleanup_failures": cleanup_failures,
            "synthetic_payload_bytes_sent": generated_bytes,
            "operations": operations,
        }


def percentile(values: list[float], fraction: float) -> float:
    if not values:
        return 0.0
    return values[min(len(values) - 1, max(0, int((len(values) - 1) * fraction + 0.5)))]


class ApiUser:
    def __init__(
        self,
        base_url: str,
        credentials: dict[str, str],
        prefix: str,
        measurements: Measurements,
        timeout: float,
    ) -> None:
        self.base_url = base_url
        self.credentials = credentials
        self.prefix = prefix
        self.measurements = measurements
        self.timeout = timeout
        self.cookies = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(
            RejectRedirectHandler(), urllib.request.HTTPCookieProcessor(self.cookies)
        )
        self.user_id = ""
        self.csrf = ""
        self.created_resources: dict[str, set[str]] = {"notes": set(), "files": set()}
        self.ambiguous_creation = False

    def mark_creation_ambiguous(self) -> None:
        if not self.ambiguous_creation:
            self.ambiguous_creation = True
            with self.measurements.lock:
                self.measurements.cleanup_failures += 1

    def remember_created(self, kind: str, resource_id: Any) -> bool:
        if kind not in self.created_resources or not isinstance(resource_id, str) or not resource_id:
            return False
        self.created_resources[kind].add(resource_id)
        return True

    def forget_deleted(self, kind: str, resource_id: str, deleted: bool) -> None:
        if deleted:
            self.created_resources[kind].discard(resource_id)

    def request(
        self,
        name: str,
        method: str,
        path: str,
        *,
        body: bytes | None = None,
        content_type: str | None = None,
        expected: tuple[int, ...] = (200,),
        measured: bool = True,
    ) -> tuple[bool, bytes]:
        started = time.perf_counter()
        headers = {"User-Agent": "rustshare-h53-performance/1"}
        if content_type:
            headers["Content-Type"] = content_type
        if method not in {"GET", "HEAD", "OPTIONS"} and self.csrf:
            headers["X-Rustshare-Csrf"] = self.csrf
        req = urllib.request.Request(self.base_url + path, data=body, headers=headers, method=method)
        status = 0
        failure = None
        transport_failed = False
        response_body = b""
        try:
            with self.opener.open(req, timeout=self.timeout) as response:
                status = response.status
                response_body = response.read()
        except urllib.error.HTTPError as error:
            status = error.code
            response_body = error.read()
        except (TimeoutError, urllib.error.URLError) as error:
            reason = getattr(error, "reason", error)
            failure = "timeout" if isinstance(reason, TimeoutError) else type(reason).__name__
            transport_failed = True
        except Exception as error:  # output intentionally records only exception class
            failure = type(error).__name__
            transport_failed = True
        ok = failure is None and status in expected
        if name in {"notes_create", "files_upload"} and (transport_failed or status >= 500):
            self.mark_creation_ambiguous()
        if measured:
            self.measurements.record(name, started, ok=ok, error=failure)
        return ok, response_body

    def login(self, measured: bool = True) -> bool:
        payload = json.dumps(
            {
                "email": self.credentials["email"],
                "password": self.credentials["password"],
                "tenant_id": self.credentials["tenant_id"],
            }
        ).encode()
        ok, body = self.request(
            "auth_login", "POST", "/api/v1/auth/login", body=payload,
            content_type="application/json", expected=(200,), measured=measured,
        )
        if not ok:
            return False
        try:
            user = json.loads(body)["user"]
            self.user_id = str(user["id"])
        except (ValueError, KeyError, TypeError):
            if measured:
                with self.measurements.lock:
                    self.measurements.errors["auth_login"] += 1
            return False
        self.csrf = next((urllib.parse.unquote(c.value) for c in self.cookies if c.name == "rustshare_csrf_token"), "")
        authenticated = self.user_id != "" and self.csrf != ""
        if not authenticated and measured:
            with self.measurements.lock:
                self.measurements.errors["auth_login"] += 1
        return authenticated

    def json_request(self, name: str, method: str, path: str, value: dict[str, Any] | None = None,
                     expected: tuple[int, ...] = (200,), measured: bool = True) -> tuple[bool, Any]:
        body = json.dumps(value).encode() if value is not None else None
        ok, response = self.request(name, method, path, body=body,
                                    content_type="application/json" if body is not None else None,
                                    expected=expected, measured=measured)
        if not ok:
            return False, None
        try:
            return True, json.loads(response) if response else None
        except (ValueError, TypeError):
            if measured:
                with self.measurements.lock:
                    self.measurements.errors[name] += 1
            if name in {"notes_create", "files_upload"}:
                self.mark_creation_ambiguous()
            return False, None

    def list_and_cleanup_owned(self, measured: bool = False) -> bool:
        clean = True
        listed: dict[str, dict[str, dict[str, Any]]] = {"notes": {}, "files": {}}
        for kind in listed:
            offset = 0
            while True:
                ok, rows = self.json_request(
                    f"cleanup_list_{kind}", "GET",
                    f"/api/v1/{kind}?limit=100&offset={offset}",
                    expected=(200,), measured=measured,
                )
                if not ok or not isinstance(rows, list):
                    clean = False
                    break
                listed[kind].update(
                    (str(row["id"]), row) for row in rows
                    if isinstance(row, dict) and row.get("id") is not None
                )
                if len(rows) < 100:
                    break
                offset += len(rows)
        # Discovery is used only to revalidate exact IDs created by this invocation.
        # A run prefix alone is never authorization to delete an existing resource.
        for kind, ids in self.created_resources.items():
            for resource_id in list(ids):
                row = listed[kind].get(resource_id)
                if row is None:
                    # The resource may already have been deleted after an ambiguous response.
                    ids.discard(resource_id)
                    continue
                name = str(row.get("name", row.get("title", "")))
                if row.get("owner_id") != self.user_id or not name.startswith(self.prefix):
                    clean = False
                    continue
                deleted, _ = self.request(
                    f"cleanup_delete_{kind[:-1]}", "DELETE",
                    f"/api/v1/{kind}/{urllib.parse.quote(resource_id)}",
                    expected=(204,), measured=measured,
                )
                self.forget_deleted(kind, resource_id, deleted)
                clean = clean and deleted
        if not clean:
            with self.measurements.lock:
                self.measurements.cleanup_failures += 1
        return clean

    def logout(self) -> None:
        if self.cookies:
            self.request("auth_logout", "POST", "/api/v1/auth/logout", expected=(204,), measured=True)


def multipart_upload(name: str, content: bytes) -> tuple[bytes, str]:
    boundary = "----rustshare-h53-" + uuid.uuid4().hex
    body = (
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n"
        "Content-Type: text/plain\r\n\r\n"
    ).encode() + content + (
        f"\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\n{name}"
        f"\r\n--{boundary}--\r\n"
    ).encode()
    return body, f"multipart/form-data; boundary={boundary}"


def run_cycle(api: ApiUser, run_prefix: str, sequence: int, file_content: bytes, note_content: str,
              measured: bool) -> None:
    api.request("files_list", "GET", "/api/v1/files?limit=50&offset=0", expected=(200,), measured=measured)
    api.request("notes_list", "GET", "/api/v1/notes?limit=50&offset=0", expected=(200,), measured=measured)

    title = f"{run_prefix}note-{sequence}"
    ok, note = api.json_request("notes_create", "POST", "/api/v1/notes",
                                {"title": title, "content": note_content}, expected=(201,), measured=measured)
    if ok and isinstance(note, dict) and note.get("id"):
        raw_note_id = str(note["id"])
        if not api.remember_created("notes", raw_note_id):
            with api.measurements.lock:
                api.measurements.cleanup_failures += 1
            return
        note_id = urllib.parse.quote(raw_note_id)
        api.request("notes_get", "GET", f"/api/v1/notes/{note_id}", expected=(200,), measured=measured)
        api.json_request("notes_update", "PUT", f"/api/v1/notes/{note_id}",
                         {"content": note_content + "\nupdated"}, expected=(200,), measured=measured)
        deleted, _ = api.request("notes_delete", "DELETE", f"/api/v1/notes/{note_id}",
                                 expected=(204,), measured=measured)
        api.forget_deleted("notes", raw_note_id, deleted)
        if not deleted:
            with api.measurements.lock:
                api.measurements.cleanup_failures += 1
    elif ok:
        api.mark_creation_ambiguous()

    file_name = f"{run_prefix}file-{sequence}.txt"
    body, content_type = multipart_upload(file_name, file_content)
    ok, response = api.request("files_upload", "POST", "/api/v1/files/upload", body=body,
                               content_type=content_type, expected=(200,), measured=measured)
    if measured:
        with api.measurements.lock:
            api.measurements.generated_bytes += len(file_content) + len(note_content.encode())
    if ok:
        try:
            file_record = json.loads(response)
            if not isinstance(file_record, dict) or not isinstance(file_record.get("id"), str) or not file_record["id"]:
                raise ValueError("missing created file ID")
            raw_file_id = file_record["id"]
        except (ValueError, KeyError, TypeError):
            api.mark_creation_ambiguous()
            return
        if not api.remember_created("files", raw_file_id):
            with api.measurements.lock:
                api.measurements.cleanup_failures += 1
            return
        file_id = urllib.parse.quote(raw_file_id)
        api.request("files_download", "GET", f"/api/v1/files/{file_id}/content", expected=(200,), measured=measured)
        deleted, _ = api.request("files_delete", "DELETE", f"/api/v1/files/{file_id}",
                                 expected=(204,), measured=measured)
        api.forget_deleted("files", raw_file_id, deleted)
        if not deleted:
            with api.measurements.lock:
                api.measurements.cleanup_failures += 1


def _worker(api: ApiUser, index: int, run_prefix: str, barrier: threading.Barrier,
            warmup_seconds: float, duration_seconds: float, file_content: bytes,
            note_content: str) -> None:
    try:
        logged_in = api.login()
        barrier.wait()
        if not logged_in:
            return
        started = time.monotonic()
        warmup_end = started + warmup_seconds
        end = warmup_end + duration_seconds
        sequence = 0
        while time.monotonic() < end and api.user_id:
            sequence += 1
            measured = time.monotonic() >= warmup_end
            run_cycle(api, run_prefix, index * 1_000_000 + sequence,
                      file_content, note_content, measured)
    except Exception:
        with api.measurements.lock:
            api.measurements.errors["worker"] += 1
    finally:
        if api.user_id:
            api.list_and_cleanup_owned()
            api.logout()


def host_snapshot() -> dict[str, Any]:
    result: dict[str, Any] = {
        "scope": "load_generator_process_host_only",
        "os": platform.platform(),
        "architecture": platform.machine(),
        "cpu_count": os.cpu_count(),
        "load_average": None,
        "memory_total_bytes": None,
        "memory_available_bytes": None,
        "process_max_rss_bytes": None,
    }
    try:
        result["load_average"] = list(os.getloadavg())
    except (AttributeError, OSError):
        pass
    try:
        values = {}
        for line in Path("/proc/meminfo").read_text().splitlines():
            key, raw = line.split(":", 1)
            if key in {"MemTotal", "MemAvailable"}:
                values[key] = int(raw.strip().split()[0]) * 1024
        result["memory_total_bytes"] = values.get("MemTotal")
        result["memory_available_bytes"] = values.get("MemAvailable")
    except (OSError, ValueError, IndexError):
        pass
    try:
        result["process_max_rss_bytes"] = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024
    except (AttributeError, OSError):
        pass
    return result


class ProcessSampler:
    def __init__(self) -> None:
        self.samples: list[dict[str, Any]] = []
        self.stopped = threading.Event()
        self.thread = threading.Thread(target=self._sample, daemon=True)

    def start(self) -> None:
        self.thread.start()

    def stop(self) -> dict[str, Any]:
        self.stopped.set()
        self.thread.join(timeout=2)
        cpu = [sample["process_cpu_percent"] for sample in self.samples
               if sample.get("process_cpu_percent") is not None]
        available = [sample["memory_available_bytes"] for sample in self.samples
                     if sample.get("memory_available_bytes") is not None]
        return {
            "scope": "load_generator_process_host_only",
            "samples": len(self.samples),
            "process_cpu_percent_avg": statistics.fmean(cpu) if cpu else None,
            "process_cpu_percent_max": max(cpu) if cpu else None,
            "memory_available_bytes_min": min(available) if available else None,
            "process_max_rss_bytes": max(
                (sample["process_max_rss_bytes"] for sample in self.samples
                 if sample.get("process_max_rss_bytes") is not None),
                default=None,
            ),
        }

    def _sample(self) -> None:
        last_wall = time.monotonic()
        last_cpu = time.process_time()
        while not self.stopped.wait(1):
            now_wall = time.monotonic()
            now_cpu = time.process_time()
            snapshot = host_snapshot()
            snapshot["process_cpu_percent"] = max(0.0, (now_cpu - last_cpu) / (now_wall - last_wall) * 100)
            self.samples.append(snapshot)
            last_wall, last_cpu = now_wall, now_cpu


def prometheus_snapshot(base_url: str | None, token: str | None) -> dict[str, Any]:
    if not base_url:
        return {"status": "NOT_CONFIGURED"}
    queries = {
        "prometheus_head_series": "prometheus_tsdb_head_series",
        "backend_db_pool_active": "db_pool_active_connections",
        "backend_db_pool_idle": "db_pool_idle_connections",
        "memory_reconcile_lag_seconds": "memory_files_reconcile_lag_seconds",
        "outbox_oldest_pending_age_seconds": "outbox_oldest_pending_age_seconds",
        "backend_process_cpu_seconds_total": 'process_cpu_seconds_total{job="elembra-backend"}',
        "backend_process_resident_memory_bytes": 'process_resident_memory_bytes{job="elembra-backend"}',
    }
    output: dict[str, Any] = {"status": "PARTIAL", "samples": {}}
    for key, expression in queries.items():
        encoded = urllib.parse.urlencode({"query": expression})
        headers = {"Authorization": f"Bearer {token}"} if token else {}
        req = urllib.request.Request(base_url.rstrip("/") + "/api/v1/query?" + encoded, headers=headers)
        try:
            opener = urllib.request.build_opener(RejectRedirectHandler())
            with opener.open(req, timeout=5) as response:
                payload = json.loads(response.read())
            samples = payload.get("data", {}).get("result", [])
            values = [float(sample["value"][1]) for sample in samples]
            output["samples"][key] = {"series": len(values), "sum": sum(values) if values else None}
        except Exception as error:
            output["samples"][key] = {"status": "NOT_AVAILABLE", "error_type": type(error).__name__}
    output["status"] = "AVAILABLE" if all(
        entry.get("sum") is not None for entry in output["samples"].values()
    ) else "PARTIAL"
    output["uncovered"] = ["PostgreSQL storage", "object-store capacity"]
    return output


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", default=os.environ.get("H53_BACKEND_URL", ""))
    parser.add_argument(
        "--approved-host",
        action="append",
        default=[host for host in os.environ.get("H53_APPROVED_TARGET_HOSTS", "").split(",") if host],
        help="exact target hostname/IP approved for this disposable run; repeat for multiple hosts",
    )
    parser.add_argument("--users-file", type=Path, default=Path(os.environ.get("H53_PERF_USERS_FILE", "")))
    parser.add_argument("--profile", choices=tuple(PROFILES), default="A")
    parser.add_argument("--duration-seconds", type=int, default=60)
    parser.add_argument("--warmup-seconds", type=int, default=10)
    parser.add_argument("--file-bytes", type=int, default=4096)
    parser.add_argument("--note-bytes", type=int, default=1024)
    parser.add_argument("--timeout-seconds", type=float, default=10)
    parser.add_argument("--run-id", default=uuid.uuid4().hex)
    parser.add_argument("--source-sha", default=os.environ.get("H53_CANDIDATE_SHA", ""))
    parser.add_argument("--image-digest", default=os.environ.get("H53_IMAGE_DIGEST", ""))
    parser.add_argument("--workflow-run-id", default=os.environ.get("H53_CANDIDATE_RUN_ID", ""))
    parser.add_argument("--workflow-attempt", type=int, default=int(os.environ.get("H53_CANDIDATE_ATTEMPT", "0")))
    parser.add_argument("--prometheus-url", default=os.environ.get("H53_PROMETHEUS_URL"))
    args = parser.parse_args()

    try:
        require_disposable_environment()
        target = validate_target(args.target, args.approved_host)
        prometheus_url = (
            validate_target(args.prometheus_url, args.approved_host)
            if args.prometheus_url
            else None
        )
        if not args.users_file.is_file():
            raise ValueError("set --users-file or H53_PERF_USERS_FILE to a mode-0600 synthetic credential file")
        profile = PROFILES[args.profile]
        users = load_users(args.users_file, profile["users"])
        if not ID_RE.fullmatch(args.run_id):
            raise ValueError("run-id must be 32 lowercase hexadecimal characters")
        if (not SHA_RE.fullmatch(args.source_sha) or not DIGEST_RE.fullmatch(args.image_digest)
                or not args.workflow_run_id.isdigit() or args.workflow_attempt < 1):
            raise ValueError("candidate source SHA, image digest, workflow run ID, and attempt are required")
        if not 1 <= args.duration_seconds <= 3600 or not 0 <= args.warmup_seconds <= 600:
            raise ValueError("duration must be 1..3600 seconds and warmup 0..600 seconds")
        if not 0 <= args.file_bytes <= 1024 * 1024 or not 0 <= args.note_bytes <= 1024 * 1024:
            raise ValueError("synthetic file and note payload sizes must be at most 1 MiB")
        if not 0.1 <= args.timeout_seconds <= 120:
            raise ValueError("request timeout must be between 0.1 and 120 seconds")
    except (OSError, ValueError, json.JSONDecodeError) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        return 2

    measurements = Measurements()
    prefix = f"h53-perf-{args.run_id}-"
    file_content = (f"synthetic-{args.run_id}-".encode() * ((args.file_bytes // 48) + 1))[:args.file_bytes]
    note_content = (f"synthetic-{args.run_id}-" * ((args.note_bytes // 48) + 1))[:args.note_bytes]
    users_api = [ApiUser(target, user, prefix, measurements, args.timeout_seconds) for user in users[:profile["workers"]]]
    barrier = threading.Barrier(profile["workers"] + 1)
    before_host = host_snapshot()
    sampler = ProcessSampler()
    sampler.start()
    before_prom = prometheus_snapshot(prometheus_url, os.environ.get("H53_PROMETHEUS_TOKEN"))
    args_start = time.monotonic()

    with concurrent.futures.ThreadPoolExecutor(max_workers=profile["workers"]) as pool:
        futures = [pool.submit(_worker, api, index, prefix, barrier, args.warmup_seconds,
                               args.duration_seconds, file_content, note_content)
                   for index, api in enumerate(users_api)]
        barrier.wait()
        try:
            for future in concurrent.futures.as_completed(futures, timeout=args.warmup_seconds + args.duration_seconds + 180):
                future.result()
        except concurrent.futures.TimeoutError:
            for future in futures:
                future.cancel()
            measurements.cleanup_failures += 1

    elapsed = time.monotonic() - args_start
    process_samples = sampler.stop()
    after_host = host_snapshot()
    after_prom = prometheus_snapshot(prometheus_url, os.environ.get("H53_PROMETHEUS_TOKEN"))
    result = {
        "measurement_status": "COMPLETED" if measurements.cleanup_failures == 0 else "INCOMPLETE",
        "acceptance_thresholds": "NOT_SET; measurements only",
        "candidate": {"source_sha": args.source_sha, "image_digest": args.image_digest,
                      "workflow_run_id": args.workflow_run_id, "workflow_attempt": args.workflow_attempt},
        "run_id": args.run_id,
        "profile": {"name": args.profile, **profile, "actual_workers": len(users_api)},
        "deployment": {
            "target_scheme": urllib.parse.urlparse(target).scheme,
            "topology": os.environ.get("H53_TEST_TOPOLOGY", "unspecified"),
            "load_generator": {"python": platform.python_version(), "before": before_host,
                               "after": after_host, "samples": process_samples},
        },
        "workload": {
            "warmup_seconds": args.warmup_seconds, "measured_seconds": args.duration_seconds,
            "file_payload_bytes": args.file_bytes, "note_payload_bytes": args.note_bytes,
            "synthetic_data_only": True, "account_count": len(users),
            "session_renewal": "not measured; no supported refresh endpoint found",
        },
        "measurements": measurements.summary(args.duration_seconds),
        "prometheus": {"before": before_prom, "after": after_prom},
        "elapsed_wall_seconds": elapsed,
    }
    print(json.dumps(result, sort_keys=True))
    return 0 if result["measurement_status"] == "COMPLETED" else 1


if __name__ == "__main__":
    raise SystemExit(main())
