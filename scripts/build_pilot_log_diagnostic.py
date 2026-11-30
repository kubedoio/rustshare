#!/usr/bin/env python3
"""Build and validate a value-free Pilot log attribution report."""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
from typing import Any

from pilot_log_scan_gate import SERVICES

SERVICES = set(SERVICES)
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
SENSITIVE_CATEGORIES = CATEGORIES - {"no_match"}


def reject_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON key")
        result[key] = value
    return result


def validate_rows(rows: list[dict[str, Any]], *, require_complete: bool) -> None:
    groups: dict[tuple[str, str], list[str]] = {}
    seen: set[tuple[str, str, str]] = set()
    for row in rows:
        if not isinstance(row, dict) or set(row) != ROW_FIELDS:
            raise ValueError("invalid attribution row")
        if (
            not isinstance(row["service"], str)
            or row["service"] not in SERVICES
            or not isinstance(row["phase"], str)
            or row["phase"] not in PHASES
        ):
            raise ValueError("unknown attribution service or phase")
        category = row["category"]
        if not isinstance(category, str) or category not in CATEGORIES:
            raise ValueError("unknown attribution category")
        if type(row["count"]) is not int or row["count"] < 0:
            raise ValueError("invalid match count")
        if not isinstance(row["redaction_result"], str):
            raise ValueError("invalid redaction result")
        if category == "no_match":
            if row["count"] != 0 or row["redaction_result"] != "no_match":
                raise ValueError("inconsistent no-match result")
        elif category in SENSITIVE_CATEGORIES:
            if row["count"] <= 0 or row["redaction_result"] != "redacted":
                raise ValueError("inconsistent sensitive-match result")
        else:
            raise ValueError("unknown attribution category")
        key = (row["service"], row["phase"], category)
        if key in seen:
            raise ValueError("duplicate attribution category")
        seen.add(key)
        groups.setdefault(key[:2], []).append(category)

    for categories in groups.values():
        if "no_match" in categories and len(categories) != 1:
            raise ValueError("contradictory attribution rows")

    if require_complete:
        expected = {(service, phase) for service in SERVICES for phase in PHASES}
        if set(groups) != expected:
            raise ValueError("incomplete service coverage")


def build_report(
    source_sha: str, run_id: str, attempt: str, status: str,
    combined_result: str, jsonl: str,
) -> dict[str, Any]:
    if not re.fullmatch(r"[0-9a-f]{40}", source_sha):
        raise ValueError("invalid source SHA")
    if not re.fullmatch(r"[1-9][0-9]*", run_id) or not re.fullmatch(r"[1-9][0-9]*", attempt):
        raise ValueError("invalid run identity")
    if not isinstance(status, str) or status not in {"complete", "incomplete", "failed", "unresolved"}:
        raise ValueError("invalid diagnostic status")
    if not isinstance(combined_result, str) or combined_result not in {"no_match", "sensitive_match", "failed"}:
        raise ValueError("invalid combined scan result")
    rows: list[dict[str, Any]] = []
    for line in jsonl.splitlines():
        row = json.loads(line, object_pairs_hook=reject_duplicate_keys)
        rows.append(row)
    validate_rows(rows, require_complete=status == "complete")
    if not rows and status == "complete":
        raise ValueError("missing attribution rows")
    service_match = any(row["category"] != "no_match" for row in rows)
    if combined_result == "failed" and status == "complete":
        raise ValueError("combined scan failed")
    if combined_result != "failed" and ((combined_result == "sensitive_match") != service_match):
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
    if not isinstance(report["combined_log_scan_result"], str) or report["combined_log_scan_result"] not in {"no_match", "sensitive_match", "failed"}:
        raise ValueError("invalid combined scan result")
    if not isinstance(report["diagnostic_collection_status"], str) or report["diagnostic_collection_status"] not in {"complete", "incomplete", "failed", "unresolved"}:
        raise ValueError("invalid diagnostic status")
    if not isinstance(report["matches"], list):
        raise ValueError("invalid attribution rows")
    rows = []
    for row in report["matches"]:
        if not isinstance(row, dict) or set(row) != ROW_FIELDS | {"diagnostic_collection_status"}:
            raise ValueError("invalid attribution fields")
        if row["diagnostic_collection_status"] != report["diagnostic_collection_status"]:
            raise ValueError("inconsistent diagnostic status")
        rows.append({key: value for key, value in row.items() if key != "diagnostic_collection_status"})
    status = report["diagnostic_collection_status"]
    validate_rows(rows, require_complete=status == "complete")
    if status == "complete" and report["combined_log_scan_result"] == "failed":
        raise ValueError("combined scan failed")
    service_match = any(row["category"] != "no_match" for row in rows)
    if (
        report["combined_log_scan_result"] != "failed"
        and ((report["combined_log_scan_result"] == "sensitive_match") != service_match)
        and status != "unresolved"
    ):
        raise ValueError("contradictory scan results must be unresolved")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-sha", required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--attempt", required=True)
    parser.add_argument("--status", choices=("complete", "incomplete", "failed", "unresolved"), required=True)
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
