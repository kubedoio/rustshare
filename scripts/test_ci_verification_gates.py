#!/usr/bin/env python3

import os
import re
import unittest
from pathlib import Path

try:
    import yaml
except ImportError:
    yaml = None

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

    def jobs(self, name: str):
        text = self.workflow_text(name)
        if yaml is not None:
            return yaml.safe_load(text)["jobs"]
        return None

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

    def named_step(self, jobs, job_name: str, step_name: str):
        if jobs is not None:
            steps = jobs[job_name]["steps"]
            matches = [step for step in steps if step.get("name") == step_name]
            self.assertEqual(len(matches), 1, step_name)
            return matches[0]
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

        jobs = self.jobs("ci.yml")
        if jobs is not None:
            job = jobs["sqlx-check"]
            self.assertIn("services", job)
            self.assertIn("postgres", job["services"])
            self.assertIn(
                "pgvector/pgvector@sha256:",
                job["services"]["postgres"]["image"],
            )
            run_steps = [step.get("run", "") for step in job["steps"]]
            for run in run_steps:
                self.assertNotIn("docker run", run)
                self.assertNotIn("sleep 5", run)
        else:
            job_text = self.job_text("ci.yml", "sqlx-check")
            self.assertIn("    services:\n      postgres:\n", job_text)
            self.assertIn(PINNED_POSTGRES, job_text)
            self.assertNotIn("docker run", job_text)
            self.assertNotIn("sleep 5", job_text)

    def test_job_allows_pull_request_accepts_unconditional_jobs(self):
        for condition in (None, "", "true"):
            with self.subTest(condition=condition):
                self.assertTrue(job_allows_pull_request(condition))

    def test_job_allows_pull_request_rejects_event_exclusions(self):
        for condition in (
            "github.event_name == 'push'",
            "github.event_name != 'pull_request'",
        ):
            with self.subTest(condition=condition):
                self.assertFalse(job_allows_pull_request(condition))

    def test_test_and_sqlx_prepare_jobs_run_on_pull_requests(self):
        jobs = self.jobs("ci.yml")
        for job_name in ("test", "sqlx-check"):
            if jobs is not None:
                condition = jobs[job_name].get("if")
            else:
                job_text = self.job_text("ci.yml", job_name)
                match = re.search(r"(?m)^    if:\s*(.*)$", job_text)
                condition = match.group(1) if match else None
            self.assertTrue(job_allows_pull_request(condition), job_name)

    def test_integration_runs_non_ignored_and_isolated_sole_admin_steps(self):
        jobs = self.jobs("integration-tests.yml")
        ordinary = self.named_step(
            jobs, "integration-tests", "Run ordinary non-ignored workspace tests"
        )
        isolated = self.named_step(
            jobs, "integration-tests", "Run sole-admin recovery on an isolated database"
        )
        all_integration = self.named_step(
            jobs, "integration-tests", "Run all integration tests"
        )

        if jobs is not None:
            ordinary_run = ordinary["run"]
            ordinary_env = ordinary.get("env", {})
            isolated_run = isolated["run"]
            all_integration_run = all_integration["run"]
            self.assertIn("SQLX_OFFLINE", ordinary_env)
            self.assertEqual(str(ordinary_env["SQLX_OFFLINE"]).lower(), "true")
        else:
            ordinary_run = ordinary
            isolated_run = isolated
            all_integration_run = all_integration
            self.assertRegex(ordinary, r'(?m)^\s+SQLX_OFFLINE: (?:"true"|true)\s*$')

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

    def test_format_job_runs_new_guards(self):
        jobs = self.jobs("ci.yml")
        if jobs is not None:
            run_text = "\n".join(step.get("run", "") for step in jobs["fmt"]["steps"])
        else:
            run_text = self.job_text("ci.yml", "fmt")
        self.assertIn("python3 scripts/check_registered_tests.py", run_text)
        self.assertIn("--self-test", run_text)
        self.assertIn("test_ci_verification_gates.py", run_text)


if __name__ == "__main__":
    unittest.main()
