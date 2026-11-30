from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from build_pilot_log_diagnostic import build_report, validate_report


SHA = "a" * 40
ROW = {"service": "backend", "phase": "compose-evidence-collection", "category": "JWT_SECRET", "count": 1, "redaction_result": "redacted"}


class PilotLogDiagnosticTests(unittest.TestCase):
    def test_builds_strict_report_without_values(self) -> None:
        report = build_report(SHA, "46385280498", "1", "complete", "sensitive_match", json.dumps(ROW) + "\n")
        encoded = json.dumps(report)
        self.assertEqual(report["matches"][0]["diagnostic_collection_status"], "complete")
        self.assertEqual(report["combined_log_scan_result"], "sensitive_match")
        self.assertNotIn("synthetic-secret", encoded)
        validate_report(report)

    def test_rejects_unknown_fields_values_and_free_form_strings(self) -> None:
        malicious = dict(ROW, request_body="password=synthetic-secret")
        for row in (malicious, dict(ROW, service="unknown"), dict(ROW, category="synthetic-secret"), dict(ROW, count=True)):
            with self.subTest(row=row), self.assertRaises(ValueError):
                build_report(SHA, "12", "1", "complete", "no_match", json.dumps(row))

    def test_rejects_invalid_identity_or_status(self) -> None:
        for args in (("not-sha", "12", "1", "complete"), (SHA, "12", "0", "complete"), (SHA, "12", "1", "unknown")):
            with self.subTest(args=args), self.assertRaises(ValueError):
                build_report(*args, "no_match", json.dumps(ROW))

    def test_rejects_unvalidated_report_fields(self) -> None:
        report = build_report(SHA, "12", "1", "failed", "sensitive_match", json.dumps(ROW))
        report["matches"][0]["secret"] = "synthetic-secret"
        with self.assertRaises(ValueError):
            validate_report(report)

    def test_rejects_duplicate_json_fields(self) -> None:
        with self.assertRaises(ValueError):
            build_report(SHA, "12", "1", "complete", "no_match", '{"service":"backend","service":"nginx"}')

    def test_failed_diagnostic_can_be_retrieved_without_attribution_rows(self) -> None:
        report = build_report(SHA, "12", "1", "failed", "failed", "")
        self.assertEqual(report["matches"], [])
        self.assertEqual(report["diagnostic_collection_status"], "failed")

    def test_missing_per_service_match_does_not_clear_combined_match(self) -> None:
        row = {"service": "postgres", "phase": "compose-evidence-collection", "category": "no_match", "count": 0, "redaction_result": "no_match"}
        report = build_report(SHA, "12", "1", "complete", "sensitive_match", json.dumps(row))
        self.assertEqual(report["diagnostic_collection_status"], "unresolved")
        self.assertEqual(report["combined_log_scan_result"], "sensitive_match")

    def test_no_match_is_explicit_and_numeric(self) -> None:
        row = {"service": "postgres", "phase": "compose-evidence-collection", "category": "no_match", "count": 0, "redaction_result": "no_match"}
        self.assertEqual(build_report(SHA, "12", "1", "complete", "no_match", json.dumps(row))["matches"][0]["count"], 0)


if __name__ == "__main__":
    unittest.main()
