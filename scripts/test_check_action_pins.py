import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import check_action_pins as guard

try:
    import yaml
except ImportError:
    yaml = None


ROOT = Path(__file__).resolve().parents[1]
SHA = "a" * 40


def workflow(step_body):
    return (
        "name: test\n"
        "on: push\n"
        "jobs:\n"
        "  test:\n"
        "    runs-on: ubuntu-latest\n"
        "    steps:\n"
        f"{step_body}"
    )


class ActionPinGuardTests(unittest.TestCase):
    def check_fixture(self, step_body):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            workflows = root / ".github" / "workflows"
            workflows.mkdir(parents=True)
            (workflows / "workflow.yml").write_text(workflow(step_body))
            return guard.check_root(root)

    def test_guard_self_test_passes(self):
        result = subprocess.run(
            [sys.executable, str(ROOT / "scripts" / "check_action_pins.py"), "--self-test"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("action-pin guard self-test passed", result.stdout)

    def test_rejects_tag_ref_and_missing_toolchain_and_step_bleed(self):
        errors = self.check_fixture("      - uses: actions/checkout@v7\n")
        self.assertTrue(any("non-SHA uses" in error for error in errors), errors)
        self.assertRegex(errors[0], r"workflow\.yml:7")

        errors = self.check_fixture(f"      - uses: dtolnay/rust-toolchain@{SHA}\n")
        self.assertTrue(any("toolchain" in error for error in errors), errors)

        errors = self.check_fixture(
            f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
            f"      - uses: actions/checkout@{SHA}\n"
            "        with:\n"
            "          toolchain: 1.97.1\n"
        )
        self.assertTrue(any("toolchain" in error for error in errors), errors)

        errors = self.check_fixture(f"      - uses: taiki-e/install-action@{SHA}\n")
        self.assertTrue(any("with.tool" in error for error in errors), errors)

        errors = self.check_fixture(
            f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
            "        with:\n"
            "          toolchain: 1.97.1\n"
            "      - uses: ./local-action\n"
            f"      - uses: taiki-e/install-action@{SHA}\n"
            "        with:\n"
            "          tool: cargo-llvm-cov\n"
        )
        self.assertEqual(errors, [])

    def test_block_scalars_do_not_create_action_uses(self):
        errors = self.check_fixture(
            "      - name: Literal script\n"
            "        run: |\n"
            "          echo x\n"
            "          uses: fake@tag\n"
            "      - name: Folded script\n"
            "        run: >\n"
            "          uses: also-fake@v1\n"
            f"      - uses: actions/checkout@{SHA}\n"
        )
        self.assertEqual(errors, [])

    def test_block_scalars_do_not_create_steps_or_required_inputs(self):
        text = workflow(
            "      - name: Script\n"
            "        run: |\n"
            "          - name: fake\n"
            f"            uses: dtolnay/rust-toolchain@{SHA}\n"
        )
        self.assertEqual(len(guard.split_steps(text)), 1)
        errors = self.check_fixture(
            "      - name: Script\n"
            "        run: |\n"
            "          - name: fake\n"
            f"            uses: dtolnay/rust-toolchain@{SHA}\n"
        )
        self.assertEqual(errors, [])

        for body in (
            "        run: |\n"
            "          toolchain: 1.97.1\n",
            "        run: |\n"
            "          with:\n"
            "            toolchain: 1.97.1\n",
            "        with:\n"
            "          script: |\n"
            "            toolchain: 1.97.1\n",
        ):
            with self.subTest(body=body):
                errors = self.check_fixture(
                    f"      - uses: dtolnay/rust-toolchain@{SHA}\n" + body
                )
                self.assertTrue(any("toolchain" in error for error in errors), errors)

    def test_full_block_scalar_header_grammar_matches_pyyaml(self):
        for header in ("|", ">-", "|2", "|-2", "|2-", ">2", ">+2", ">2+"):
            with self.subTest(header=header):
                body = (
                    f"      - run: {header}\n"
                    "          uses: fake/action@tag\n"
                    "          - name: fake\n"
                    f"      - uses: actions/checkout@{SHA}\n"
                )
                self.assertEqual(self.check_fixture(body), [])
                self.assertEqual(len(guard.split_steps(workflow(body))), 2)
                if yaml is not None:
                    steps = yaml.safe_load(workflow(body))["jobs"]["test"]["steps"]
                    self.assertEqual(len(steps), 2)
                    self.assertIsInstance(steps[0]["run"], str)
                    self.assertIn("uses: fake/action@tag", steps[0]["run"])
                    self.assertIn("- name: fake", steps[0]["run"])

    def test_block_header_boundaries_match_pyyaml(self):
        for header in ("|0", "|10"):
            with self.subTest(invalid_header=header):
                self.assertIsNone(guard.BLOCK_SCALAR_RE.match(f"        run: {header}"))
                if yaml is not None:
                    with self.assertRaises(yaml.YAMLError):
                        yaml.safe_load(workflow(f"      - run: {header}\n          echo hi\n"))

        for run_value in ('"echo hi"', "some | text"):
            with self.subTest(run_value=run_value):
                self.assertIsNone(
                    guard.BLOCK_SCALAR_RE.match(f"        run: {run_value}")
                )
                errors = self.check_fixture(
                    "      - name: Plain\n"
                    f"        run: {run_value}\n"
                    "        uses: fake/action@tag\n"
                )
                self.assertTrue(any("non-SHA uses" in error for error in errors), errors)

    def test_required_inputs_reject_quoted_empty_values(self):
        for key, action, value in (
            ("toolchain", "dtolnay/rust-toolchain", "''"),
            ("toolchain", "dtolnay/rust-toolchain", '""'),
            ("toolchain", "dtolnay/rust-toolchain", "'   '"),
            ("tool", "taiki-e/install-action", "''"),
            ("tool", "taiki-e/install-action", '""'),
        ):
            with self.subTest(key=key, value=value):
                errors = self.check_fixture(
                    f"      - uses: {action}@{SHA}\n"
                    "        with:\n"
                    f"          {key}: {value}\n"
                )
                self.assertTrue(any(key in error for error in errors), errors)

        for value in ("'1.97.1'", '"1.97.1"'):
            with self.subTest(value=value):
                errors = self.check_fixture(
                    f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
                    "        with:\n"
                    f"          toolchain: {value}\n"
                )
                self.assertEqual(errors, [])

    def test_step_splitter_fixture_ignores_nested_lists(self):
        text = workflow(
            "      - run: cargo test\n"
            "      - env:\n"
            "          FOO: bar\n"
            "        run: cargo build\n"
            f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
            "        with:\n"
            "          toolchain: 1.97.1\n"
            "          targets:\n"
            "            - x86_64-unknown-linux-gnu\n"
        )
        self.assertEqual(len(guard.split_steps(text)), 3)

    @unittest.skipIf(yaml is None, "PyYAML is unavailable")
    def test_workflow_step_splitter_matches_pyyaml_counts(self):
        for path in sorted((ROOT / ".github" / "workflows").glob("*.y*ml")):
            with self.subTest(workflow=path.name):
                text = path.read_text()
                data = yaml.safe_load(text)
                expected = sum(
                    len(job.get("steps") or [])
                    for job in (data.get("jobs") or {}).values()
                )
                self.assertEqual(len(guard.split_steps(text)), expected)

    def test_controller_scope_15_workflows_have_no_non_sha_uses(self):
        workflows = sorted(
            path
            for path in (ROOT / ".github" / "workflows").glob("*.y*ml")
            if path.name not in {"ci.yml", "integration-tests.yml"}
        )
        self.assertEqual(len(workflows), 15)
        errors = guard.check_files(workflows)
        self.assertFalse(
            errors,
            f"{len(errors)} action-pin errors\n" + "\n".join(errors[:5]),
        )


if __name__ == "__main__":
    unittest.main()
