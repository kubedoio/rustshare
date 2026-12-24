#!/usr/bin/env python3
"""Offline contract tests for Pilot policy Trivy SARIF publication."""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


class PilotPolicySarifTest(unittest.TestCase):
    def setUp(self):
        self.workflow_text = (ROOT / ".github/workflows/pilot-release.yml").read_text()
        self.job = self.workflow_text.split("  pilot-compose-smoke:", 1)[1].split(
            "\n  validate-qualified-pilot:", 1
        )[0]
        self.policy_step = self.job.split("      - name: Enforce exact-image vulnerability policy", 1)[1].split(
            "\n      - name:", 1
        )[0]

    def test_pilot_compose_smoke_has_security_events_write_permission(self):
        permissions = self.job.split("    permissions:", 1)[1].split("    steps:", 1)[0]
        self.assertIn("security-events: write", permissions)

    def test_policy_scan_still_enforces_critical_high_and_unfixed(self):
        self.assertIn("--ignore-unfixed=false", self.policy_step)
        self.assertIn("--exit-code 1", self.policy_step)
        self.assertIn("--severity CRITICAL,HIGH", self.policy_step)

    def test_sarif_generated_before_policy_exit_and_outside_evidence_dir(self):
        self.assertIn("sarif_ready=true", self.policy_step)
        policy_exit = self.policy_step.index('exit "${policy_status}"')
        sarif_generation = self.policy_step.index("sarif_ready=true")
        self.assertLess(sarif_generation, policy_exit)
        self.assertIn("SARIF_OUTPUT: ${{ runner.temp }}/trivy-policy.sarif", self.policy_step)
        self.assertIn("${RUNNER_TEMP}", self.policy_step)
        self.assertNotIn("/tmp/rustshare-pilot-evidence/trivy-policy.sarif", self.policy_step)

    def test_upload_step_runs_on_failure_with_matching_gate(self):
        upload_marker = "      - name: Upload pilot policy Trivy SARIF"
        self.assertIn(upload_marker, self.job)
        upload_step = self.job.split(upload_marker, 1)[1].split("\n      - name:", 1)[0]
        self.assertIn("if: always() && steps.scan-policy.outputs.sarif_ready == 'true'", upload_step)
        self.assertIn("upload-sarif@", upload_step)
        self.assertIn("sarif_file: ${{ runner.temp }}/trivy-policy.sarif", upload_step)
        self.assertIn("category: pilot-policy", upload_step)

    def test_workflow_yaml_contains_permission_and_upload_step(self):
        try:
            import yaml
        except ImportError:
            self.skipTest("PyYAML is not installed")

        workflow = yaml.safe_load(self.workflow_text)
        job = workflow["jobs"]["pilot-compose-smoke"]
        self.assertEqual(job["permissions"].get("security-events"), "write")
        self.assertIn("Upload pilot policy Trivy SARIF", [step.get("name") for step in job["steps"]])


if __name__ == "__main__":
    unittest.main()
