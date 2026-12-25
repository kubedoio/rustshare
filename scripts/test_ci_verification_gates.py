#!/usr/bin/env python3

import os
import re
import unittest
from pathlib import Path

ROOT = Path(os.environ.get("CI_GATE_ROOT") or Path(__file__).resolve().parents[1])
PINNED_POSTGRES = (
    "pgvector/pgvector@sha256:"
    "ccc6e83d6e35e931dc7c5def2022729d5a6c370318d099181995567ff1fb4d6b"
)


def job_allows_pull_request(condition: str | None) -> bool:
    return condition is None or condition.strip() in ("", "true")


class CiVerificationGates(unittest.TestCase):
    def workflow_text(self, name: str) -> str:
        return (ROOT / ".github/workflows" / name).read_text()

    def job_text(self, name: str, job_name: str) -> str:
        text = self.workflow_text(name)
        marker = f"  {job_name}:\n"
        self.assertEqual(text.count(marker), 1, marker)
        start = text.index(marker)
        next_job = re.search(r"(?m)^  [A-Za-z0-9_-]+:\s*$", text[start + len(marker) :])
        end = start + len(marker) + next_job.start() if next_job else len(text)
        return text[start:end]

    def step_text(self, job_text: str, step_name: str) -> str:
        marker = f"      - name: {step_name}\n"
        self.assertEqual(job_text.count(marker), 1, marker)
        start = job_text.index(marker)
        next_step = re.search(r"(?m)^      - (?:name|uses):", job_text[start + len(marker) :])
        end = start + len(marker) + next_step.start() if next_step else len(job_text)
        return job_text[start:end]

    def named_step(self, job_name: str, step_name: str) -> str:
        return self.step_text(self.job_text("integration-tests.yml", job_name), step_name)

    def test_all_sqlx_cli_installs_match_locked_sqlx_version(self):
        lock = (ROOT / "Cargo.lock").read_text()
        match = re.search(
            r'(?ms)^\[\[package\]\]\s*name = "sqlx"\s*version = "([^"]+)"',
            lock,
        )
        self.assertIsNotNone(match)
        expected = match.group(1)
        versions = []
        for workflow in sorted((ROOT / ".github/workflows").glob("*.yml")):
            versions.extend(
                re.findall(r"sqlx-cli --version ([0-9][0-9.]*)", workflow.read_text())
            )
        self.assertGreaterEqual(len(versions), 5)
        self.assertEqual(set(versions), {expected})

    def test_ci_postgres_services_are_digest_pinned_and_sqlx_uses_services(self):
        text = self.workflow_text("ci.yml")
        self.assertNotIn("pgvector/pgvector:pg16", text)
        images = re.findall(r"(?m)^\s*image:\s*(pgvector/\S+)", text)
        self.assertTrue(images)
        for image in images:
            self.assertIn("@sha256:", image)

        job_text = self.job_text("ci.yml", "sqlx-check")
        self.assertIn("    services:\n      postgres:\n", job_text)
        self.assertIn(PINNED_POSTGRES, job_text)
        self.assertNotIn("docker run", job_text)
        self.assertNotIn("sleep 5", job_text)

    def test_job_allows_pull_request(self):
        conditions = (
            (None, True),
            ("", True),
            ("true", True),
            ("github.event_name == 'push'", False),
            ("github.event_name != 'pull_request'", False),
        )
        for condition, expected in conditions:
            with self.subTest(condition=condition):
                self.assertEqual(job_allows_pull_request(condition), expected)

    def test_test_and_sqlx_prepare_jobs_run_on_pull_requests(self):
        for job_name in ("test", "sqlx-check"):
            job_text = self.job_text("ci.yml", job_name)
            match = re.search(r"(?m)^    if:\s*(.*)$", job_text)
            condition = match.group(1) if match else None
            self.assertTrue(job_allows_pull_request(condition), job_name)

    def test_integration_runs_non_ignored_and_isolated_sole_admin_steps(self):
        self.assertIn(
            "sudo apt-get install -y -qq zsh",
            self.named_step("integration-tests", "Install zsh for shell hook tests"),
        )
        ordinary_run = self.named_step(
            "integration-tests", "Run ordinary non-ignored workspace tests"
        )
        isolated_run = self.named_step(
            "integration-tests", "Run sole-admin recovery on an isolated database"
        )
        all_integration_run = self.named_step(
            "integration-tests", "Run all integration tests"
        )
        self.assertRegex(ordinary_run, r'(?m)^\s+SQLX_OFFLINE: (?:"true"|true)\s*$')

        for expected in (
            "cargo test --workspace --all-features",
            "--lib",
            "--bins",
            "--tests",
        ):
            self.assertIn(expected, ordinary_run)
        self.assertNotIn("--ignored", ordinary_run)

        for expected in (
            "rustshare_test_sole_admin_recovery",
            "sqlx migrate run --source backend/migrations",
            "cargo test -p rustshare-storage --lib metadata::tests::admin_recovery_increments_credential_version",
            "--ignored",
            "--exact",
            "isolated_url",
        ):
            self.assertIn(expected, isolated_run)

        self.assertIn("-- --ignored", all_integration_run)
        self.assertIn("--skip admin_recovery_increments_credential_version", all_integration_run)

    def test_guarded_ci_jobs_run_on_pull_request_and_merge_group(self):
        guarded_jobs = (
            ("ci.yml", "production-compose-contract"),
            ("ci.yml", "fmt"),
            ("ci.yml", "clippy"),
            ("ci.yml", "cargo-deny"),
            ("ci.yml", "test"),
            ("ci.yml", "sqlx-check"),
            ("integration-tests.yml", "integration-tests"),
            ("integration-tests.yml", "buzz-conformance"),
            ("integration-tests.yml", "chat-product-acceptance"),
            ("dco.yml", "dco-check"),
            ("vault-sync-compliance.yml", "terminology-scan"),
            ("vault-sync-compliance.yml", "plugin-tests"),
            ("frontend-ci.yml", "frontend"),
            ("integration-tests.yml", "buzz-identity-replacement-e2e"),
        )
        for workflow_name, job_name in guarded_jobs:
            with self.subTest(workflow=workflow_name, job=job_name):
                on_block = self.workflow_text(workflow_name).split("\njobs:", 1)[0]
                for trigger in ("pull_request", "merge_group"):
                    self.assertRegex(
                        on_block,
                        rf"(?m)^  {trigger}:",
                        f"{workflow_name} missing {trigger} trigger",
                    )
                block = self.job_text(workflow_name, job_name)
                match = re.search(r"(?m)^    if:\s*(.*)$", block)
                condition = match.group(1) if match else None
                self.assertTrue(job_allows_pull_request(condition), block[:200])

    def test_format_job_runs_new_guards(self):
        run_text = self.job_text("ci.yml", "fmt")
        commands = (
            "python3 scripts/check_rust_toolchain.py",
            "python3 -m unittest discover -s scripts -p 'test_check_rust_toolchain.py'",
            "python3 scripts/check_registered_tests.py",
            "python3 scripts/check_registered_tests.py --self-test",
            "python3 -m unittest discover -s scripts -p 'test_ci_verification_gates.py'",
            "python3 scripts/check_action_pins.py",
            "python3 scripts/check_action_pins.py --self-test",
            "python3 -m unittest discover -s scripts -p 'test_check_action_pins.py'",
        )
        for cmd in commands:
            with self.subTest(command=cmd):
                self.assertIsNotNone(
                    re.search(rf"(?m)^[ \t]*{re.escape(cmd)}[ \t]*$", run_text),
                    cmd,
                )


if __name__ == "__main__":
    unittest.main()
