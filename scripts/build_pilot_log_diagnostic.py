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
EVIDENCE_OPERATIONS = {
    "evidence_directory_creation", "source_metadata", "compose_status", "combined_log_producer",
    "combined_log_redactor", "per_service_log_gate", "log_scan_gate", "health_collection",
    "readiness_collection", "compose_checksum", "evidence_metadata_writes",
    "redacted_log_write", "combined_log_nonempty", "evidence_tree_scanner",
    "workflow_output_writes", "final_evidence_admission",
}
EVIDENCE_OUTCOMES = {"CLEAN", "SENSITIVE_MATCH", "FAILURE"}
TREE_OUTCOMES = {
    "CLEAN", "SENSITIVE_MATCH", "MISSING_REQUIRED_CONFIGURATION",
    "MISSING_DIRECTORY", "UNSAFE_FILE_TYPE", "SYMBOLIC_LINK", "READ_ERROR",
    "VALIDATION_ERROR", "OTHER_FAILURE",
}
EVIDENCE_FILE_IDS = {
    "archive_image_identity", "buildkit_metadata", "runtime_sbom",
    "trivy_all_report", "trivy_policy_report", "trivy_version",
    "frontend_sbom", "frontend_audit", "frontend_lock_input",
    "cargo_deny_report", "cargo_deny_version", "compose_logs", "compose_status",
    "pilot_identity", "source_metadata", "security_metadata", "security_sanity",
    "evidence_collection_metadata", "health_live", "readiness_final",
    "compose_checksum", "canonical_acceptance", "backup_restore",
    "browser_acceptance", "runtime_database", "upgrade_rollback", "unknown_file",
}
REPORT_FIELDS = {
    "source_sha", "run_id", "attempt", "combined_log_scan_result", "matches",
    "diagnostic_collection_status", "schema_version", "evidence_collection",
}
SENSITIVE_CATEGORIES = CATEGORIES - {"no_match"}


def validate_evidence_collection(value: Any) -> None:
    if not isinstance(value, dict) or set(value) != {"operations", "tree_scan"}:
        raise ValueError("invalid evidence collection fields")
    operations = value["operations"]
    if not isinstance(operations, list):
        raise ValueError("invalid evidence operations")
    seen: set[tuple[str, str | None]] = set()
    for row in operations:
        if not isinstance(row, dict):
            raise ValueError("invalid evidence operation fields")
        allowed_fields = (
            {"operation", "outcome", "exit_status", "service", "producer_exit_status", "redactor_exit_status"}
            if row.get("operation") == "per_service_log_gate"
            else {"operation", "outcome", "exit_status"}
        )
        if set(row) != allowed_fields:
            raise ValueError("invalid evidence operation fields")
        operation, outcome, status = row["operation"], row["outcome"], row["exit_status"]
        if (
            not isinstance(operation, str) or operation not in EVIDENCE_OPERATIONS
            or not isinstance(outcome, str) or outcome not in EVIDENCE_OUTCOMES
        ):
            raise ValueError("unknown evidence operation or outcome")
        if type(status) is not int or not 0 <= status <= 255:
            raise ValueError("invalid evidence operation status")
        service = row.get("service")
        if (operation == "per_service_log_gate") != (service is not None):
            raise ValueError("invalid evidence service attribution")
        if service is not None and (not isinstance(service, str) or service not in SERVICES):
            raise ValueError("unknown evidence service")
        if operation == "per_service_log_gate":
            producer_status = row["producer_exit_status"]
            redactor_status = row["redactor_exit_status"]
            if (
                type(producer_status) is not int or not 0 <= producer_status <= 255
                or type(redactor_status) is not int or not 0 <= redactor_status <= 255
            ):
                raise ValueError("invalid per-service producer/redactor status")
            expected_status = producer_status if producer_status != 0 else redactor_status
            if status != expected_status:
                raise ValueError("inconsistent per-service gate status")
            expected_outcome = (
                "FAILURE" if producer_status != 0
                else "CLEAN" if redactor_status == 0
                else "SENSITIVE_MATCH" if redactor_status == 10
                else "FAILURE"
            )
        else:
            expected_outcome = "CLEAN" if status == 0 else "FAILURE"
            if operation in {"combined_log_redactor", "evidence_tree_scanner"} and status == 10:
                expected_outcome = "SENSITIVE_MATCH"
        if outcome != expected_outcome:
            raise ValueError("inconsistent evidence outcome")
        key = (operation, service)
        if key in seen:
            raise ValueError("duplicate evidence operation")
        seen.add(key)
    expected = {(operation, None) for operation in EVIDENCE_OPERATIONS - {"per_service_log_gate"}}
    expected.update(("per_service_log_gate", service) for service in SERVICES)
    if seen != expected:
        raise ValueError("incomplete evidence operation coverage")

    tree = value["tree_scan"]
    if not isinstance(tree, dict) or set(tree) != {"outcome", "matches"}:
        raise ValueError("invalid tree scan fields")
    if not isinstance(tree["outcome"], str) or tree["outcome"] not in TREE_OUTCOMES or not isinstance(tree["matches"], list):
        raise ValueError("unknown tree scan result")
    seen_matches: set[tuple[str, str]] = set()
    for match in tree["matches"]:
        if not isinstance(match, dict) or set(match) != {"file_id", "category", "count"}:
            raise ValueError("invalid tree match fields")
        if (
            not isinstance(match["file_id"], str) or match["file_id"] not in EVIDENCE_FILE_IDS
            or not isinstance(match["category"], str) or match["category"] not in SENSITIVE_CATEGORIES
        ):
            raise ValueError("unknown tree match attribution")
        if type(match["count"]) is not int or match["count"] <= 0:
            raise ValueError("invalid tree match count")
        key = (match["file_id"], match["category"])
        if key in seen_matches:
            raise ValueError("duplicate tree match attribution")
        seen_matches.add(key)
    if (tree["outcome"] == "SENSITIVE_MATCH") != bool(tree["matches"]):
        raise ValueError("inconsistent tree scan match result")
    by_key = {(row["operation"], row.get("service")): row for row in operations}
    scanner = by_key[("evidence_tree_scanner", None)]
    if (
        (scanner["exit_status"] == 0 and tree["outcome"] != "CLEAN")
        or (scanner["exit_status"] == 10 and tree["outcome"] != "SENSITIVE_MATCH")
        or (scanner["exit_status"] not in (0, 10) and tree["outcome"] in {"CLEAN", "SENSITIVE_MATCH"})
    ):
        raise ValueError("inconsistent tree scanner outcome")
    admission = by_key[("final_evidence_admission", None)]
    prior_failures = any(
        row["outcome"] != "CLEAN"
        for row in operations
        if row["operation"] != "final_evidence_admission"
    ) or tree["outcome"] != "CLEAN"
    if (admission["outcome"] == "CLEAN") == prior_failures:
        raise ValueError("final evidence admission contradicts collection results")


def service_attribution_conflicts(rows: list[dict[str, Any]], operations: list[dict[str, Any]]) -> bool:
    operations_by_service = {
        row["service"]: row
        for row in operations
        if row["operation"] == "per_service_log_gate"
    }
    categories: dict[str, set[str]] = {}
    for row in rows:
        categories.setdefault(row["service"], set()).add(row["category"])
    for service, operation in operations_by_service.items():
        service_categories = categories.get(service, set())
        has_sensitive_row = any(category != "no_match" for category in service_categories)
        redactor_matched = operation["redactor_exit_status"] == 10
        if has_sensitive_row != redactor_matched and service_categories:
            return True
        if redactor_matched and not service_categories:
            return True
    return False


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
    combined_result: str, jsonl: str, evidence_jsonl: str, tree_json: str,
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
    evidence_operations = [
        json.loads(line, object_pairs_hook=reject_duplicate_keys)
        for line in evidence_jsonl.splitlines()
    ]
    evidence_collection = {
        "operations": evidence_operations,
        "tree_scan": json.loads(tree_json, object_pairs_hook=reject_duplicate_keys),
    }
    validate_evidence_collection(evidence_collection)
    if service_attribution_conflicts(rows, evidence_operations):
        status = "unresolved"
    report = {
        "schema_version": 2,
        "source_sha": source_sha,
        "run_id": int(run_id),
        "attempt": int(attempt),
        "combined_log_scan_result": combined_result,
        "matches": [dict(row, diagnostic_collection_status=status) for row in rows],
        "diagnostic_collection_status": status,
        "evidence_collection": evidence_collection,
    }
    validate_report(report)
    return report


def validate_report(report: Any) -> None:
    if not isinstance(report, dict) or set(report) != REPORT_FIELDS:
        raise ValueError("invalid report fields")
    if not isinstance(report["source_sha"], str) or not re.fullmatch(r"[0-9a-f]{40}", report["source_sha"]):
        raise ValueError("invalid source SHA")
    if type(report["schema_version"]) is not int or report["schema_version"] != 2:
        raise ValueError("unsupported report schema")
    if type(report["run_id"]) is not int or report["run_id"] < 1 or type(report["attempt"]) is not int or report["attempt"] < 1:
        raise ValueError("invalid run identity")
    if not isinstance(report["combined_log_scan_result"], str) or report["combined_log_scan_result"] not in {"no_match", "sensitive_match", "failed"}:
        raise ValueError("invalid combined scan result")
    if not isinstance(report["diagnostic_collection_status"], str) or report["diagnostic_collection_status"] not in {"complete", "incomplete", "failed", "unresolved"}:
        raise ValueError("invalid diagnostic status")
    if not isinstance(report["matches"], list):
        raise ValueError("invalid attribution rows")
    validate_evidence_collection(report["evidence_collection"])
    rows = []
    for row in report["matches"]:
        if not isinstance(row, dict) or set(row) != ROW_FIELDS | {"diagnostic_collection_status"}:
            raise ValueError("invalid attribution fields")
        if row["diagnostic_collection_status"] != report["diagnostic_collection_status"]:
            raise ValueError("inconsistent diagnostic status")
        rows.append({key: value for key, value in row.items() if key != "diagnostic_collection_status"})
    status = report["diagnostic_collection_status"]
    validate_rows(rows, require_complete=status == "complete")
    operation_rows = report["evidence_collection"]["operations"]
    operation_map = {(row["operation"], row.get("service")): row for row in operation_rows}
    combined_redactor = operation_map[("combined_log_redactor", None)]["outcome"]
    combined_producer = operation_map[("combined_log_producer", None)]["outcome"]
    combined_result = report["combined_log_scan_result"]
    if (combined_result == "no_match" and (combined_producer != "CLEAN" or combined_redactor != "CLEAN")) or (
        combined_result == "sensitive_match" and combined_redactor != "SENSITIVE_MATCH"
    ) or (
        combined_result == "failed"
        and (combined_redactor == "SENSITIVE_MATCH" or (combined_producer == "CLEAN" and combined_redactor == "CLEAN"))
    ):
        raise ValueError("combined scan result contradicts operation evidence")
    for row in rows:
        if row["category"] != "no_match":
            operation = operation_map[("per_service_log_gate", row["service"])]
            if operation["redactor_exit_status"] != 10 and status != "unresolved":
                raise ValueError("per-service scan result contradicts redactor evidence")
        elif operation_map[("per_service_log_gate", row["service"])]["redactor_exit_status"] == 10:
            if report["diagnostic_collection_status"] != "unresolved":
                raise ValueError("per-service scan contradiction must remain unresolved")
    if status == "complete" and any(
        operation_map[("per_service_log_gate", service)]["outcome"] == "FAILURE"
        for service in SERVICES
    ):
        raise ValueError("complete scan has a failed service operation")
    if status == "complete" and (report["combined_log_scan_result"] == "failed" or combined_producer == "FAILURE"):
        raise ValueError("combined scan failed")
    if service_attribution_conflicts(rows, operation_rows) and status != "unresolved":
        raise ValueError("per-service scan contradiction must remain unresolved")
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
    parser.add_argument("--evidence-operations", type=Path, required=True)
    parser.add_argument("--tree-result", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = build_report(
            args.source_sha, args.run_id, args.attempt, args.status,
            args.combined_scan_result, args.rows.read_text(encoding="utf-8"),
            args.evidence_operations.read_text(encoding="utf-8"),
            args.tree_result.read_text(encoding="utf-8"),
        )
        args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    except Exception:
        print("Safe pilot log diagnostic validation failed.")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
