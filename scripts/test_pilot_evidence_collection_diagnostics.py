from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from build_pilot_log_diagnostic import validate_report
from redact_pilot_logs import SECRET_ENV_VARS
from test_redact_pilot_logs import workflow_run


WORKFLOW_SCRIPT = workflow_run("Collect pilot evidence and diagnostics")
SHA = "a" * 40


class PilotEvidenceCollectionDiagnosticTests(unittest.TestCase):
    def run_collection(self, mode: str) -> tuple[subprocess.CompletedProcess[str], dict[str, object]]:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            script = WORKFLOW_SCRIPT
            replacements = {
                "/tmp/rustshare-pilot-safe-log-attribution-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}": "${PILOT_TEST_ROOT}/log-attribution",
                "/tmp/rustshare-pilot-compose-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}.raw.log": "${PILOT_TEST_ROOT}/raw.log",
                "/tmp/rustshare-pilot-safe-log-attribution": "${PILOT_TEST_ROOT}/safe-log-attribution",
                "/tmp/rustshare-pilot-evidence": "${PILOT_TEST_ROOT}/evidence",
                "/tmp/pilot-compose.yaml": "${PILOT_TEST_ROOT}/compose.yaml",
            }
            for old, new in replacements.items():
                script = script.replace(old, new)
            script_path = root / "collect.bash"
            script_path.write_text(script, encoding="utf-8")
            compose = root / "compose.yaml"
            compose.write_text("services: {}\n", encoding="utf-8")
            output_path = root / "GITHUB_OUTPUT"
            if mode == "github_output_failure":
                output_path.mkdir()
            else:
                output_path.write_text("", encoding="utf-8")
            (root / "GITHUB_ENV").write_text("", encoding="utf-8")
            (root / "summary.md").write_text("", encoding="utf-8")

            docker = bin_dir / "docker"
            docker.write_text(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "args=sys.argv[1:]\n"
                "if args[-1] == 'ps': print('compose status')\n"
                "elif 'logs' in args:\n"
                " service=args[-1] if args[-1] in {'postgres','rustfs','backend','nginx','chat-observer','chat-bootstrap'} else ''\n"
                " key='SERVICE' if service else 'COMBINED'\n"
                " sys.stdout.write(os.environ.get(key+'_LOG','clean log\\n') if service else os.environ.get(key+'_LOG','clean log\\n'))\n"
                " raise SystemExit(int(os.environ.get(key+'_STATUS','0')))\n"
                "else: raise SystemExit(0)\n",
                encoding="utf-8",
            )
            docker.chmod(0o755)
            curl = bin_dir / "curl"
            curl.write_text(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "url=sys.argv[-1]\n"
                "print('{\\\"status\\\":\\\"ok\\\"}')\n"
                "raise SystemExit(7 if os.environ.get('FAIL_HEALTH') == '1' and url.endswith('/health') else 0)\n",
                encoding="utf-8",
            )
            curl.chmod(0o755)
            sha = bin_dir / "sha256sum"
            real_sha = shutil.which("sha256sum")
            assert real_sha
            sha.write_text(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                f"os.execv({real_sha!r}, [{real_sha!r}, *sys.argv[1:]]) if os.environ.get('FAIL_CHECKSUM') != '1' else sys.exit(4)\n",
                encoding="utf-8",
            )
            sha.chmod(0o755)

            evidence = root / "evidence"
            if mode == "blocked_evidence_directory":
                evidence.write_text("not a directory", encoding="utf-8")
            env = os.environ.copy()
            env.update({name: f"synthetic-{name}" for name in SECRET_ENV_VARS})
            env.update({
                "PATH": f"{bin_dir}{os.pathsep}{env['PATH']}",
                "PILOT_TEST_ROOT": str(root),
                "GITHUB_SHA": SHA,
                "GITHUB_RUN_ID": "12345",
                "GITHUB_RUN_ATTEMPT": "1",
                "GITHUB_OUTPUT": str(output_path),
                "GITHUB_ENV": str(root / "GITHUB_ENV"),
                "GITHUB_STEP_SUMMARY": str(root / "summary.md"),
            })
            if mode == "health_failure":
                env["FAIL_HEALTH"] = "1"
            elif mode == "checksum_failure":
                env["FAIL_CHECKSUM"] = "1"
            elif mode == "empty_combined_log":
                env["COMBINED_LOG"] = ""
            elif mode == "combined_producer_failure":
                env["COMBINED_STATUS"] = "7"
            result = subprocess.run(
                ["bash", str(script_path)], cwd=Path(__file__).parents[1], env=env,
                capture_output=True, text=True, check=False,
            )
            report_path = root / "safe-log-attribution" / "report.json"
            self.assertTrue(report_path.is_file(), result.stderr)
            report = json.loads(report_path.read_text(encoding="utf-8"))
            validate_report(report)
            return result, report

    def test_health_checksum_empty_log_and_producer_failures_are_identified(self) -> None:
        expected = {
            "health_failure": "health_collection",
            "checksum_failure": "compose_checksum",
            "empty_combined_log": "combined_log_nonempty",
            "combined_producer_failure": "combined_log_producer",
        }
        for mode, operation in expected.items():
            with self.subTest(mode=mode):
                result, report = self.run_collection(mode)
                self.assertEqual(result.returncode, 1)
                entry = next(
                    row for row in report["evidence_collection"]["operations"]
                    if row["operation"] == operation
                )
                self.assertEqual(entry["outcome"], "FAILURE")
                self.assertEqual(
                    next(row for row in report["evidence_collection"]["operations"]
                         if row["operation"] == "final_evidence_admission")["outcome"],
                    "FAILURE",
                )

    def test_missing_evidence_directory_is_classified_without_exposing_paths(self) -> None:
        result, report = self.run_collection("blocked_evidence_directory")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(report["evidence_collection"]["tree_scan"]["outcome"], "MISSING_DIRECTORY")
        operations = report["evidence_collection"]["operations"]
        self.assertEqual(
            next(row for row in operations if row["operation"] == "evidence_directory_creation")["outcome"],
            "FAILURE",
        )
        self.assertEqual(
            next(row for row in operations if row["operation"] == "evidence_metadata_writes")["outcome"],
            "FAILURE",
        )
        self.assertNotIn("/tmp/", json.dumps(report))

    def test_diagnostic_report_survives_github_output_write_failure(self) -> None:
        result, report = self.run_collection("github_output_failure")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(
            next(row for row in report["evidence_collection"]["operations"]
                 if row["operation"] == "workflow_output_writes")["outcome"],
            "FAILURE",
        )
        self.assertEqual(
            next(row for row in report["evidence_collection"]["operations"]
                 if row["operation"] == "final_evidence_admission")["outcome"],
            "FAILURE",
        )


if __name__ == "__main__":
    unittest.main()
