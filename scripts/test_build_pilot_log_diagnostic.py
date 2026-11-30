from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from build_pilot_log_diagnostic import build_report, validate_report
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


if __name__ == "__main__":
    unittest.main()
