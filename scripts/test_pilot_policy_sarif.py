#!/usr/bin/env python3
"""Offline contract tests for Pilot policy Trivy SARIF publication."""

import json
import stat
import subprocess
import tempfile
import textwrap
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
        sarif_marker = "          if docker run --rm \\"
        guard_marker = '          [[ "${policy_status}" -eq 0 ]] || {'
        self.assertEqual(self.policy_step.count(sarif_marker), 1)
        self.assertEqual(self.policy_step.count(guard_marker), 1)
        sarif_start = self.policy_step.index(sarif_marker)
        guard_start = self.policy_step.index(guard_marker, sarif_start)
        guard_end = self.policy_step.index("\n          }", guard_start) + len("\n          }")
        self.sarif_snippet = textwrap.dedent(self.policy_step[sarif_start:guard_start])
        self.policy_guard = textwrap.dedent(self.policy_step[guard_start:guard_end])

    def run_sarif_block(self, policy_status, docker_mode, include_guard=False, snippet=None, guard=None):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        temp_dir = Path(temp.name)
        runner_temp = temp_dir / "runner-temp"
        runner_temp.mkdir()
        github_output = temp_dir / "github-output"
        sarif_output = runner_temp / "trivy-policy.sarif"
        bin_dir = temp_dir / "bin"
        bin_dir.mkdir()
        docker = bin_dir / "docker"
        docker.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args = sys.argv[1:]\n"
            "if 'convert' not in args or any(arg.endswith(':/work') for arg in args):\n"
            "    sys.exit(90)\n"
            "mode = os.environ['STUB_DOCKER_MODE']\n"
            "if mode == 'fail':\n"
            "    sys.stdout.write('partial')\n"
            "    sys.exit(42)\n"
            "if mode == 'invalid':\n"
            "    sys.stdout.write('not json')\n"
            "elif mode == 'valid':\n"
            "    report = {'version': '2.1.0', 'runs': [{'tool': {'driver': {'name': 'Trivy'}}, 'results': []}]}\n"
            "    sys.stdout.write(json.dumps(report))\n"
            "else:\n"
            "    sys.exit(91)\n"
        )
        docker.chmod(0o755)
        env = {
            "PATH": f"{bin_dir}:/usr/bin:/bin",
            "HOME": temp.name,
            "RUNNER_TEMP": str(runner_temp),
            "GITHUB_OUTPUT": str(github_output),
            "SARIF_OUTPUT": str(sarif_output),
            "TRIVY_IMAGE": "aquasec/trivy@test",
            "STUB_DOCKER_MODE": docker_mode,
            "policy_status": str(policy_status),
        }
        script = "set -euo pipefail\n" + (self.sarif_snippet if snippet is None else snippet)
        if include_guard:
            script += self.policy_guard if guard is None else guard
        result = subprocess.run(
            ["bash", "-c", script],
            cwd=temp.name,
            env=env,
            capture_output=True,
            text=True,
        )
        return result, runner_temp, github_output, sarif_output

    def assert_no_sarif_ready(self, github_output):
        output = github_output.read_text() if github_output.exists() else ""
        self.assertNotIn("sarif_ready=true", output)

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
        self.assertIn('> "${SARIF_OUTPUT}"', self.sarif_snippet)
        self.assertNotIn("/tmp/rustshare-pilot-evidence/trivy-policy.sarif", self.policy_step)

    def test_sarif_conversion_uses_stdout_without_temporary_work_dir(self):
        self.assertNotIn("mktemp -d", self.sarif_snippet)
        self.assertNotIn("sarif_status", self.sarif_snippet)
        self.assertNotIn("sarif_ready=false", self.sarif_snippet)
        self.assertIn("if docker run --rm", self.sarif_snippet)

    def test_offsite_backup_secret_file_list_is_initialized_once(self):
        script = (ROOT / "scripts/elembra-offsite-backup.sh").read_text()
        self.assertNotIn("required_files=(.env)", script)
        self.assertEqual(script.count("secret_files=(.env)"), 1)

    def test_upload_step_runs_on_failure_with_matching_gate(self):
        upload_marker = "      - name: Upload pilot policy Trivy SARIF"
        self.assertIn(upload_marker, self.job)
        upload_step = self.job.split(upload_marker, 1)[1].split("\n      - name:", 1)[0]
        self.assertIn("if: always() && steps.scan-policy.outputs.sarif_ready == 'true'", upload_step)
        self.assertIn("uses: github/codeql-action/upload-sarif@", upload_step)
        self.assertIn("# v4.39.5", upload_step)
        self.assertIn("sarif_file: ${{ runner.temp }}/trivy-policy.sarif", upload_step)
        self.assertIn("category: pilot-policy", upload_step)

    def test_core_only_runbook_uses_init_subcommand(self):
        runbook = (ROOT / "docs/runbooks/backup-restore.md").read_text()
        self.assertIn("elembra.sh init --core-only", runbook)
        self.assertNotIn("elembra.sh --core-only", runbook)

    def test_sarif_failure_after_passing_policy_exits_one(self):
        result, _, github_output, sarif_output = self.run_sarif_block(policy_status=0, docker_mode="fail")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(sarif_output.read_text(), "partial")
        self.assert_no_sarif_ready(github_output)

    def test_sarif_failure_preserves_original_policy_failure(self):
        result, _, github_output, _ = self.run_sarif_block(policy_status=7, docker_mode="fail")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("preserving the policy failure", result.stderr)
        self.assert_no_sarif_ready(github_output)

        guarded_result, _, guarded_output, _ = self.run_sarif_block(
            policy_status=7, docker_mode="fail", include_guard=True
        )
        self.assertEqual(guarded_result.returncode, 7, guarded_result.stderr)
        self.assert_no_sarif_ready(guarded_output)

    def test_invalid_sarif_after_passing_policy_is_rejected(self):
        result, _, github_output, sarif_output = self.run_sarif_block(
            policy_status=0, docker_mode="invalid"
        )

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assert_no_sarif_ready(github_output)
        self.assertEqual(sarif_output.read_text(), "not json")

    def test_valid_sarif_is_published_without_temp_artifacts(self):
        result, runner_temp, github_output, sarif_output = self.run_sarif_block(
            policy_status=0, docker_mode="valid"
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("sarif_ready=true", github_output.read_text())
        self.assertTrue(sarif_output.is_file())
        self.assertIsInstance(json.loads(sarif_output.read_text())["runs"], list)
        self.assertEqual(stat.S_IMODE(sarif_output.stat().st_mode) & 0o777, 0o644)
        self.assertEqual(list(runner_temp.glob("trivy-sarif.*")), [])
        self.assertEqual(list(runner_temp.glob("*.tmp")), [])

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
