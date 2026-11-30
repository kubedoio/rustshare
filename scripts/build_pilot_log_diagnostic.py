#!/usr/bin/env python3
"""Build and validate a value-free Pilot log attribution report."""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
from typing import Any

SERVICES = {"postgres", "rustfs", "backend", "nginx", "chat-observer", "chat-bootstrap"}
PHASES = {"compose-evidence-collection"}
CATEGORIES = {
    "JWT_SECRET", "RUSTSHARE_SECRET_ENCRYPTION_KEY", "RUSTSHARE_CHAT_WEBHOOK_SECRET",
    "RUSTSHARE_ADMIN_PASSWORD", "RUSTSHARE_DEMO_VIEWER_PASSWORD", "POSTGRES_PASSWORD",
    "DATABASE_URL", "RUSTFS_ROOT_USER", "RUSTFS_ROOT_PASSWORD", "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY", "PILOT_RUNTIME_DB_PASSWORD", "authorization_header",
    "cookie_header", "jwt", "no_match",
}
ROW_FIELDS = {"service", "phase", "category", "count", "redaction_result"}
REPORT_FIELDS = {
    "source_sha", "run_id", "attempt", "combined_log_scan_result", "matches",
    "diagnostic_collection_status",
}


def reject_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON key")
        result[key] = value
    return result


def build_report(
    source_sha: str, run_id: str, attempt: str, status: str,
    combined_result: str, jsonl: str,
) -> dict[str, Any]:
    if not re.fullmatch(r"[0-9a-f]{40}", source_sha):
        raise ValueError("invalid source SHA")
    if not re.fullmatch(r"[1-9][0-9]*", run_id) or not re.fullmatch(r"[1-9][0-9]*", attempt):
        raise ValueError("invalid run identity")
    if status not in {"complete", "failed", "unresolved"}:
        raise ValueError("invalid diagnostic status")
    if combined_result not in {"no_match", "sensitive_match", "failed"}:
        raise ValueError("invalid combined scan result")
    rows = []
    for line in jsonl.splitlines():
        row = json.loads(line, object_pairs_hook=reject_duplicate_keys)
        if not isinstance(row, dict) or set(row) != ROW_FIELDS:
            raise ValueError("invalid attribution row")
        if row["service"] not in SERVICES or row["phase"] not in PHASES or row["category"] not in CATEGORIES:
            raise ValueError("unknown attribution value")
        if type(row["count"]) is not int or row["count"] < 0:
            raise ValueError("invalid match count")
        if row["redaction_result"] not in {"redacted", "no_match"}:
            raise ValueError("invalid redaction result")
        if (row["category"] == "no_match") != (row["count"] == 0 and row["redaction_result"] == "no_match"):
            raise ValueError("inconsistent match result")
        rows.append(row)
    if not rows and status == "complete":
        raise ValueError("missing attribution rows")
    if (
        status == "complete"
        and combined_result == "sensitive_match"
        and not any(row["category"] != "no_match" for row in rows)
    ):
        status = "unresolved"
    report = {
        "source_sha": source_sha,
        "run_id": int(run_id),
        "attempt": int(attempt),
        "combined_log_scan_result": combined_result,
        "matches": [dict(row, diagnostic_collection_status=status) for row in rows],
        "diagnostic_collection_status": status,
    }
    validate_report(report)
    return report


def validate_report(report: Any) -> None:
    if not isinstance(report, dict) or set(report) != REPORT_FIELDS:
        raise ValueError("invalid report fields")
    if not isinstance(report["source_sha"], str) or not re.fullmatch(r"[0-9a-f]{40}", report["source_sha"]):
        raise ValueError("invalid source SHA")
    if type(report["run_id"]) is not int or report["run_id"] < 1 or type(report["attempt"]) is not int or report["attempt"] < 1:
        raise ValueError("invalid run identity")
    if report["combined_log_scan_result"] not in {"no_match", "sensitive_match", "failed"}:
        raise ValueError("invalid combined scan result")
    if report["diagnostic_collection_status"] not in {"complete", "failed", "unresolved"}:
        raise ValueError("invalid diagnostic status")
    if not isinstance(report["matches"], list) or (
        not report["matches"] and report["diagnostic_collection_status"] == "complete"
    ):
        raise ValueError("missing attribution rows")
    for row in report["matches"]:
        if not isinstance(row, dict) or set(row) != ROW_FIELDS | {"diagnostic_collection_status"}:
            raise ValueError("invalid attribution fields")
        if row["service"] not in SERVICES or row["phase"] not in PHASES or row["category"] not in CATEGORIES:
            raise ValueError("unknown attribution value")
        if type(row["count"]) is not int or row["count"] < 0:
            raise ValueError("invalid match count")
        if row["redaction_result"] not in {"redacted", "no_match"}:
            raise ValueError("invalid redaction result")
        if (row["category"] == "no_match") != (row["count"] == 0 and row["redaction_result"] == "no_match"):
            raise ValueError("inconsistent match result")
        if row["diagnostic_collection_status"] != report["diagnostic_collection_status"]:
            raise ValueError("inconsistent diagnostic status")
    if (
        report["diagnostic_collection_status"] == "complete"
        and report["combined_log_scan_result"] == "sensitive_match"
        and not any(row["category"] != "no_match" for row in report["matches"])
    ):
        raise ValueError("combined match attribution is unresolved")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-sha", required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--attempt", required=True)
    parser.add_argument("--status", choices=("complete", "failed"), required=True)
    parser.add_argument("--combined-scan-result", choices=("no_match", "sensitive_match", "failed"), required=True)
    parser.add_argument("--rows", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = build_report(
            args.source_sha, args.run_id, args.attempt, args.status,
            args.combined_scan_result, args.rows.read_text(encoding="utf-8"),
        )
        args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    except Exception:
        print("Safe pilot log diagnostic validation failed.")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
