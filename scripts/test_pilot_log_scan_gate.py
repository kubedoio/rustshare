from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from pilot_log_scan_gate import SERVICES, evaluate_scan_gate


def results(redactor_statuses: dict[str, int] | None = None, producer_statuses: dict[str, int] | None = None):
    redactor_statuses = redactor_statuses or {}
    producer_statuses = producer_statuses or {}
    return [
        (service, producer_statuses.get(service, 0), redactor_statuses.get(service, 0))
        for service in SERVICES
    ]


class PilotLogScanGateTests(unittest.TestCase):
    def test_combined_clean_and_all_services_clean_qualifies(self) -> None:
        decision = evaluate_scan_gate(0, 0, results())
        self.assertTrue(decision["qualification_safe"])
        self.assertFalse(decision["sensitive_match"])
        self.assertEqual(decision["diagnostic_collection_status"], "complete")

    def test_combined_sensitive_with_all_service_reads_clean_is_unresolved(self) -> None:
        decision = evaluate_scan_gate(0, 10, results())
        self.assertFalse(decision["qualification_safe"])
        self.assertTrue(decision["sensitive_match"])
        self.assertEqual(decision["diagnostic_collection_status"], "unresolved")

    def test_one_service_sensitive_after_clean_combined_scan_blocks(self) -> None:
        decision = evaluate_scan_gate(0, 0, results({"backend": 10}))
        self.assertFalse(decision["qualification_safe"])
        self.assertTrue(decision["sensitive_match"])
        self.assertEqual(decision["diagnostic_collection_status"], "unresolved")

    def test_combined_and_service_sensitive_match_blocks_with_attribution(self) -> None:
        decision = evaluate_scan_gate(0, 10, results({"backend": 10}))
        self.assertFalse(decision["qualification_safe"])
        self.assertTrue(decision["sensitive_match"])
        self.assertEqual(decision["diagnostic_collection_status"], "complete")

    def test_combined_scan_failure_blocks_and_is_not_clean(self) -> None:
        decision = evaluate_scan_gate(1, 0, results())
        self.assertFalse(decision["qualification_safe"])
        self.assertEqual(decision["combined_log_scan_result"], "failed")
        self.assertEqual(decision["diagnostic_collection_status"], "failed")

    def test_failed_per_service_log_producer_blocks_clean_redactor_result(self) -> None:
        decision = evaluate_scan_gate(0, 0, results(producer_statuses={"rustfs": 1}))
        self.assertFalse(decision["qualification_safe"])
        self.assertEqual(decision["diagnostic_collection_status"], "incomplete")

    def test_sensitive_partial_service_output_keeps_contradiction_unresolved(self) -> None:
        decision = evaluate_scan_gate(
            0, 0,
            results({"rustfs": 10}, {"rustfs": 1}),
        )
        self.assertFalse(decision["qualification_safe"])
        self.assertTrue(decision["sensitive_match"])
        self.assertEqual(decision["diagnostic_collection_status"], "unresolved")

    def test_failed_per_service_redactor_blocks(self) -> None:
        decision = evaluate_scan_gate(0, 0, results({"nginx": 2}))
        self.assertFalse(decision["qualification_safe"])
        self.assertEqual(decision["diagnostic_collection_status"], "incomplete")

    def test_missing_or_duplicate_service_result_blocks(self) -> None:
        missing = evaluate_scan_gate(0, 0, results()[:-1])
        self.assertFalse(missing["qualification_safe"])
        with self.assertRaises(ValueError):
            evaluate_scan_gate(0, 0, results() + [results()[0]])


if __name__ == "__main__":
    unittest.main()
