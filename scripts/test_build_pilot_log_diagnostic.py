from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from build_pilot_log_diagnostic import EVIDENCE_OPERATIONS, build_report as make_report, validate_report
from pilot_log_scan_gate import SERVICES


SHA = "a" * 40
PHASE = "compose-evidence-collection"


def rows(category: str = "no_match", count: int = 0, redaction: str = "no_match") -> list[dict[str, object]]:
    return [
        {"service": service, "phase": PHASE, "category": category, "count": count, "redaction_result": redaction}
        for service in SERVICES
    ]


def jsonl(entries: list[dict[str, object]]) -> str:
    return "".join(json.dumps(entry) + "\n" for entry in entries)


def clean_evidence_jsonl() -> str:
    operations = [
        {"operation": operation, "outcome": "CLEAN", "exit_status": 0}
        for operation in sorted(EVIDENCE_OPERATIONS - {"per_service_log_gate"})
    ] + [
        {
            "operation": "per_service_log_gate", "service": service, "outcome": "CLEAN",
            "exit_status": 0, "producer_exit_status": 0, "redactor_exit_status": 0,
        }
        for service in SERVICES
    ]
    return jsonl(operations)


def build_report(source_sha: str, run_id: str, attempt: str, status: str, combined: str, rows_jsonl: str):
    operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
    if combined == "failed":
        next(row for row in operations if row["operation"] == "combined_log_producer").update(
            outcome="FAILURE", exit_status=2
        )
        next(row for row in operations if row["operation"] == "combined_log_redactor").update(
            outcome="FAILURE", exit_status=2
        )
    elif combined == "sensitive_match":
        next(row for row in operations if row["operation"] == "combined_log_redactor").update(
            outcome="SENSITIVE_MATCH", exit_status=10
        )
    for match in (json.loads(line) for line in rows_jsonl.splitlines()):
        if match.get("category") not in (None, "no_match"):
            next(row for row in operations if row.get("service") == match["service"]).update(
                outcome="SENSITIVE_MATCH", exit_status=10, redactor_exit_status=10
            )
    if combined != "no_match" or any(row["outcome"] != "CLEAN" for row in operations):
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
    return make_report(
        source_sha, run_id, attempt, status, combined, rows_jsonl,
        jsonl(operations), '{"outcome":"CLEAN","matches":[]}',
    )


def complete_match_rows() -> list[dict[str, object]]:
    result = rows()
    result[0] = {
        "service": SERVICES[0], "phase": PHASE, "category": "JWT_SECRET",
        "count": 1, "redaction_result": "redacted",
    }
    return result


class PilotLogDiagnosticTests(unittest.TestCase):
    def test_complete_report_requires_every_service_and_valid_no_match_rows(self) -> None:
        report = build_report(SHA, "46385280498", "1", "complete", "no_match", jsonl(rows()))
        self.assertEqual(len(report["matches"]), len(SERVICES))
        self.assertEqual(report["diagnostic_collection_status"], "complete")
        validate_report(report)

    def test_rejects_complete_report_with_missing_service(self) -> None:
        with self.assertRaises(ValueError):
            build_report(SHA, "12", "1", "complete", "no_match", jsonl(rows()[:-1]))
        complete = build_report(SHA, "12", "1", "complete", "no_match", jsonl(rows()))
        complete["matches"].pop()
        with self.assertRaises(ValueError):
            validate_report(complete)

    def test_rejects_duplicate_category_and_no_match_contradiction(self) -> None:
        duplicate = rows()[1:] + [
            {"service": SERVICES[0], "phase": PHASE, "category": "JWT_SECRET", "count": 1, "redaction_result": "redacted"},
            {"service": SERVICES[0], "phase": PHASE, "category": "JWT_SECRET", "count": 2, "redaction_result": "redacted"},
        ]
        contradictory = rows()[1:] + [
            {"service": SERVICES[0], "phase": PHASE, "category": "no_match", "count": 0, "redaction_result": "no_match"},
            {"service": SERVICES[0], "phase": PHASE, "category": "JWT_SECRET", "count": 1, "redaction_result": "redacted"},
        ]
        for invalid_rows in (duplicate, contradictory):
            with self.subTest(invalid_rows=invalid_rows), self.assertRaises(ValueError):
                build_report(SHA, "12", "1", "incomplete", "no_match", jsonl(invalid_rows))
        for invalid_rows in (duplicate, contradictory):
            valid = build_report(SHA, "12", "1", "incomplete", "no_match", jsonl(rows()))
            valid["matches"] = [
                dict(entry, diagnostic_collection_status="incomplete")
                for entry in invalid_rows
            ]
            with self.subTest(invalid_report=invalid_rows), self.assertRaises(ValueError):
                validate_report(valid)

    def test_rejects_each_invalid_count_and_redaction_combination_in_builder_and_validator(self) -> None:
        invalid_values = (
            ("JWT_SECRET", 0, "redacted"),
            ("JWT_SECRET", 1, "no_match"),
            ("JWT_SECRET", 0, "no_match"),
            ("no_match", 1, "no_match"),
            ("no_match", 1, "redacted"),
            ("no_match", 0, "redacted"),
        )
        for category, count, redaction in invalid_values:
            with self.subTest(category=category, count=count, redaction=redaction):
                invalid_rows = rows()
                invalid_rows[0] = {
                    "service": SERVICES[0], "phase": PHASE, "category": category,
                    "count": count, "redaction_result": redaction,
                }
                with self.assertRaises(ValueError):
                    build_report(SHA, "12", "1", "incomplete", "no_match", jsonl(invalid_rows))

                valid = build_report(SHA, "12", "1", "complete", "no_match", jsonl(rows()))
                bad_report_row = next(row for row in valid["matches"] if row["service"] == SERVICES[0])
                bad_report_row.update(category=category, count=count, redaction_result=redaction)
                with self.assertRaises(ValueError):
                    validate_report(valid)

    def test_sensitive_service_row_with_clean_combined_scan_is_unresolved(self) -> None:
        report = build_report(SHA, "12", "1", "incomplete", "no_match", jsonl(complete_match_rows()))
        self.assertEqual(report["diagnostic_collection_status"], "unresolved")
        validate_report(report)

        mislabeled = build_report(SHA, "12", "1", "incomplete", "no_match", jsonl(rows()))
        match_row = next(row for row in mislabeled["matches"] if row["service"] == SERVICES[0])
        match_row.update(category="JWT_SECRET", count=1, redaction_result="redacted")
        with self.assertRaises(ValueError):
            validate_report(mislabeled)

    def test_combined_match_without_service_match_stays_unresolved(self) -> None:
        report = build_report(SHA, "12", "1", "unresolved", "sensitive_match", jsonl(rows()))
        self.assertEqual(report["combined_log_scan_result"], "sensitive_match")
        self.assertEqual(report["diagnostic_collection_status"], "unresolved")
        validate_report(report)

    def test_failed_diagnostic_can_be_retained_without_rows(self) -> None:
        report = build_report(SHA, "12", "1", "failed", "failed", "")
        self.assertEqual(report["matches"], [])
        self.assertEqual(report["diagnostic_collection_status"], "failed")

    def test_failed_combined_producer_with_clean_redactor_remains_retrievable(self) -> None:
        operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        next(row for row in operations if row["operation"] == "combined_log_producer").update(
            outcome="FAILURE", exit_status=1
        )
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        report = make_report(
            SHA, "12", "1", "failed", "failed", "", jsonl(operations),
            '{"outcome":"CLEAN","matches":[]}',
        )
        validate_report(report)
        redactor = next(
            row for row in report["evidence_collection"]["operations"]
            if row["operation"] == "combined_log_redactor"
        )
        self.assertEqual(redactor["outcome"], "CLEAN")

        contradictory = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        next(row for row in contradictory if row["operation"] == "combined_log_producer").update(
            outcome="FAILURE", exit_status=1
        )
        next(row for row in contradictory if row["operation"] == "combined_log_redactor").update(
            outcome="SENSITIVE_MATCH", exit_status=10
        )
        next(row for row in contradictory if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        with self.assertRaises(ValueError):
            make_report(
                SHA, "12", "1", "failed", "failed", "", jsonl(contradictory),
                '{"outcome":"CLEAN","matches":[]}',
            )

    def test_combined_redactor_failure_marks_redacted_log_write_failed(self) -> None:
        operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        next(row for row in operations if row["operation"] == "combined_log_redactor").update(
            outcome="FAILURE", exit_status=2
        )
        next(row for row in operations if row["operation"] == "redacted_log_write").update(
            outcome="FAILURE", exit_status=1
        )
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        report = make_report(
            SHA, "12", "1", "failed", "failed", jsonl(rows()), jsonl(operations),
            '{"outcome":"CLEAN","matches":[]}',
        )
        validate_report(report)

    def test_exit_10_is_not_a_sensitive_match_for_non_scanner_operations(self) -> None:
        for operation, combined in (("health_collection", "no_match"), ("combined_log_producer", "failed")):
            operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
            next(row for row in operations if row["operation"] == operation).update(
                outcome="FAILURE", exit_status=10
            )
            next(row for row in operations if row["operation"] == "final_evidence_admission").update(
                outcome="FAILURE", exit_status=1
            )
            if combined == "failed":
                next(row for row in operations if row["operation"] == "combined_log_redactor").update(
                    outcome="FAILURE", exit_status=2
                )
            report = make_report(
                SHA, "12", "1", "incomplete" if combined == "failed" else "complete",
                combined, jsonl(rows()), jsonl(operations),
                '{"outcome":"CLEAN","matches":[]}',
            )
            validate_report(report)
            self.assertEqual(
                next(row for row in report["evidence_collection"]["operations"] if row["operation"] == operation)["outcome"],
                "FAILURE",
            )

    def test_rejects_unknown_fields_values_and_free_form_strings(self) -> None:
        malicious = rows()
        malicious[0]["request_body"] = "password=synthetic-secret"
        malicious[1]["service"] = "untrusted-service"
        malicious[2]["category"] = "synthetic-secret"
        for invalid_rows in (malicious[:1], [malicious[1]], [malicious[2]]):
            with self.subTest(invalid_rows=invalid_rows), self.assertRaises((ValueError, TypeError)):
                build_report(SHA, "12", "1", "incomplete", "no_match", jsonl(invalid_rows))

    def test_rejects_invalid_identity_and_duplicate_json_fields(self) -> None:
        with self.assertRaises(ValueError):
            build_report("not-sha", "12", "1", "complete", "no_match", jsonl(rows()))
        with self.assertRaises(ValueError):
            build_report(SHA, "12", "1", "complete", "no_match", '{"service":"backend","service":"nginx"}')

    def test_versioned_evidence_section_identifies_safe_operation_and_tree_results(self) -> None:
        operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        next(row for row in operations if row["operation"] == "health_collection").update(
            outcome="FAILURE", exit_status=7
        )
        tree = {
            "outcome": "SENSITIVE_MATCH",
            "matches": [{"file_id": "frontend_audit", "category": "jwt", "count": 1}],
        }
        next(row for row in operations if row["operation"] == "evidence_tree_scanner").update(
            outcome="SENSITIVE_MATCH", exit_status=10
        )
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        report = make_report(
            SHA, "12", "1", "complete", "no_match", jsonl(rows()),
            jsonl(operations), json.dumps(tree),
        )
        self.assertEqual(report["schema_version"], 2)
        self.assertEqual(report["evidence_collection"]["tree_scan"], tree)
        validate_report(report)

    def test_evidence_section_rejects_incomplete_unknown_and_sensitive_input(self) -> None:
        clean_ops = clean_evidence_jsonl().splitlines()
        invalid_ops = (
            clean_ops[:-1],
            clean_ops + [clean_ops[0]],
            [line.replace('"source_metadata"', '"attacker-controlled-path"') for line in clean_ops],
            [line.replace('"exit_status": 0', '"exit_status": -1', 1) for line in clean_ops],
            [line.replace('"exit_status": 0', '"exit_status": 256', 1) for line in clean_ops],
            [line.replace('"outcome": "CLEAN"', '"outcome": "SENSITIVE_MATCH"', 1) for line in clean_ops],
            [line[:-1] + ',"raw":"synthetic-secret"}' if '"compose_status"' in line else line for line in clean_ops],
        )
        for lines in invalid_ops:
            with self.subTest(lines=lines), self.assertRaises((ValueError, TypeError)):
                make_report(SHA, "12", "1", "complete", "no_match", jsonl(rows()), "\n".join(lines), '{"outcome":"CLEAN","matches":[]}')

        invalid_trees = (
            {"outcome": "SENSITIVE_MATCH", "matches": []},
            {"outcome": "CLEAN", "matches": [{"file_id": "unknown/path", "category": "jwt", "count": 1}]},
            {"outcome": "SENSITIVE_MATCH", "matches": [{"file_id": "frontend_audit", "category": "jwt", "count": 0}]},
            {"outcome": "OTHER_FAILURE", "matches": [], "message": "synthetic-secret"},
        )
        for tree in invalid_trees:
            with self.subTest(tree=tree), self.assertRaises((ValueError, TypeError)):
                make_report(SHA, "12", "1", "complete", "no_match", jsonl(rows()), clean_evidence_jsonl(), json.dumps(tree))

    def test_collection_failures_are_named_and_cannot_claim_final_admission(self) -> None:
        for operation in (
            "evidence_directory_creation", "redacted_log_write", "health_collection",
            "readiness_collection", "compose_checksum", "evidence_metadata_writes",
            "combined_log_nonempty", "workflow_output_writes",
        ):
            operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
            next(row for row in operations if row["operation"] == operation).update(
                outcome="FAILURE", exit_status=2
            )
            next(row for row in operations if row["operation"] == "final_evidence_admission").update(
                outcome="FAILURE", exit_status=1
            )
            with self.subTest(operation=operation):
                report = make_report(
                    SHA, "12", "1", "complete", "no_match", jsonl(rows()),
                    jsonl(operations), '{"outcome":"CLEAN","matches":[]}',
                )
                validate_report(report)
                operation_index = next(
                    i for i, row in enumerate(report["evidence_collection"]["operations"])
                    if row["operation"] == operation
                )
                self.assertEqual(report["evidence_collection"]["operations"][operation_index]["outcome"], "FAILURE")

        operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        with self.assertRaises(ValueError):
            make_report(
                SHA, "12", "1", "complete", "no_match", jsonl(rows()), jsonl(operations),
                '{"outcome":"CLEAN","matches":[]}',
            )

    def test_per_service_producer_and_redactor_statuses_remain_distinct(self) -> None:
        operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        service = next(row for row in operations if row.get("service") == "postgres")
        service.update(outcome="FAILURE", exit_status=7, producer_exit_status=7)
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        report = make_report(
            SHA, "12", "1", "incomplete", "no_match", jsonl(rows()), jsonl(operations),
            '{"outcome":"CLEAN","matches":[]}',
        )
        validate_report(report)
        self.assertEqual(service["producer_exit_status"], 7)
        self.assertEqual(service["redactor_exit_status"], 0)

        operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        service = next(row for row in operations if row.get("service") == "postgres")
        service.update(outcome="FAILURE", exit_status=10, producer_exit_status=10)
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        producer_ten = make_report(
            SHA, "12", "1", "incomplete", "no_match", jsonl(rows()), jsonl(operations),
            '{"outcome":"CLEAN","matches":[]}',
        )
        validate_report(producer_ten)
        self.assertEqual(service["outcome"], "FAILURE")

        bad_operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        bad_service = next(row for row in bad_operations if row.get("service") == "postgres")
        bad_service.update(outcome="SENSITIVE_MATCH", exit_status=10, producer_exit_status=10)
        next(row for row in bad_operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        with self.assertRaises(ValueError):
            make_report(
                SHA, "12", "1", "incomplete", "no_match", jsonl(rows()),
                jsonl(bad_operations), '{"outcome":"CLEAN","matches":[]}',
            )

        rows_with_match = complete_match_rows()
        operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
        service = next(row for row in operations if row.get("service") == SERVICES[0])
        service.update(
            outcome="FAILURE", exit_status=7, producer_exit_status=7,
            redactor_exit_status=10,
        )
        next(row for row in operations if row["operation"] == "final_evidence_admission").update(
            outcome="FAILURE", exit_status=1
        )
        report = make_report(
            SHA, "12", "1", "incomplete", "no_match", jsonl(rows_with_match),
            jsonl(operations), '{"outcome":"CLEAN","matches":[]}',
        )
        validate_report(report)

    def test_disagreement_between_gate_and_second_log_read_is_unresolved(self) -> None:
        cases = (
            ("sensitive_match", complete_match_rows(), False),
            ("no_match", rows(), True),
        )
        for combined, attribution_rows, gate_match in cases:
            operations = [json.loads(line) for line in clean_evidence_jsonl().splitlines()]
            if combined == "sensitive_match":
                next(row for row in operations if row["operation"] == "combined_log_redactor").update(
                    outcome="SENSITIVE_MATCH", exit_status=10
                )
            if gate_match:
                service = next(row for row in operations if row.get("service") == SERVICES[0])
                service.update(
                    outcome="SENSITIVE_MATCH", exit_status=10, redactor_exit_status=10
                )
            next(row for row in operations if row["operation"] == "final_evidence_admission").update(
                outcome="FAILURE", exit_status=1
            )
            report = make_report(
                SHA, "12", "1", "complete", combined, jsonl(attribution_rows),
                jsonl(operations), '{"outcome":"CLEAN","matches":[]}',
            )
            self.assertEqual(report["diagnostic_collection_status"], "unresolved")
            validate_report(report)


if __name__ == "__main__":
    unittest.main()
