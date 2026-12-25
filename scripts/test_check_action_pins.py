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
    def check_workflow(self, text):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            workflows = root / ".github" / "workflows"
            workflows.mkdir(parents=True)
            (workflows / "workflow.yml").write_text(text)
            return guard.check_root(root)

    def check_fixture(self, step_body):
        return self.check_workflow(workflow(step_body))

    def check_flow(self, mapping):
        return self.check_workflow(
            "name: test\n"
            "on: push\n"
            "jobs:\n"
            "  test:\n"
            f"    steps: [{{{mapping}}}]\n"
        )

    def test_shared_guard_cases_match_in_process_results(self):
        for name, body, expected_code, expected_error in guard.guard_cases():
            with self.subTest(name=name):
                errors = self.check_workflow(guard.WORKFLOW_PREFIX + body)
                self.assertEqual(bool(errors), bool(expected_code), errors)
                if expected_error:
                    self.assertTrue(
                        any(expected_error in error for error in errors), errors
                    )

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

        errors = self.check_fixture(
            f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
            "      - id: next\n"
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

    def test_job_level_reusable_workflows_are_checked_exactly_once(self):
        errors = self.check_workflow(
            "name: test\n"
            "on: push\n"
            "jobs:\n"
            "  call:\n"
            "    uses: owner/repo/.github/workflows/test.yml@main\n"
        )
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("non-SHA uses: owner/repo/.github/workflows/test.yml@main", errors[0])

        for value in (
            f"owner/repo/.github/workflows/test.yml@{SHA}",
            f'"owner/repo/.github/workflows/test.yml@{SHA}" # pinned',
            "./.github/workflows/test.yml",
        ):
            with self.subTest(value=value):
                errors = self.check_workflow(
                    "name: test\n"
                    "on: push\n"
                    "jobs:\n"
                    "  call:\n"
                    f"    uses: {value}\n"
                )
                self.assertEqual(errors, [])

    def test_flow_step_uses_are_checked_exactly_once(self):
        for mapping in (
            "uses: actions/checkout@v7",
            '"uses": "actions/checkout@v7"',
        ):
            with self.subTest(mapping=mapping):
                errors = self.check_flow(mapping)
                self.assertEqual(len(errors), 1, errors)
                self.assertIn("non-SHA uses: actions/checkout@v7", errors[0])

        for mapping in (
            f"uses: actions/checkout@{SHA}",
            f'"uses": "actions/checkout@{SHA}"',
            "uses: ./local-action",
            "uses: docker://alpine:3.22",
        ):
            with self.subTest(mapping=mapping):
                self.assertEqual(self.check_flow(mapping), [])

    def test_flow_steps_require_action_inputs(self):
        for mapping in (
            f"uses: dtolnay/rust-toolchain@{SHA}",
            f"uses: dtolnay/rust-toolchain@{SHA}, with: {{toolchain: ''}}",
            f'"uses": "dtolnay/rust-toolchain@{SHA}", "with": {{"toolchain": ""}}',
            f"uses: taiki-e/install-action@{SHA}",
            f"uses: taiki-e/install-action@{SHA}, with: {{tool: ''}}",
        ):
            with self.subTest(mapping=mapping):
                errors = self.check_flow(mapping)
                self.assertEqual(len(errors), 1, errors)
                self.assertIn("requires with.", errors[0])

        for mapping in (
            f'uses: dtolnay/rust-toolchain@{SHA}, with: {{toolchain: "1.97.1"}}',
            f'uses: taiki-e/install-action@{SHA}, with: {{tool: "cargo-llvm-cov"}}',
        ):
            with self.subTest(mapping=mapping):
                self.assertEqual(self.check_flow(mapping), [])

    def test_run_scripts_and_comments_do_not_create_flow_action_uses(self):
        errors = self.check_fixture(
            "      - run: echo '{uses: foo@v7}'\n"
            '      - run: echo "{uses: bar@v8}"\n'
            "      # {uses: commented@v9}\n"
            "      - name: Literal script\n"
            "        run: |\n"
            "          uses: fake@tag\n"
            "          echo '{uses: also-fake@v10}'\n"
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

    def test_multiline_flow_steps_ignore_decoy_inputs(self):
        for action, key, value in (
            ("dtolnay/rust-toolchain", "toolchain", "1.97.1"),
            ("taiki-e/install-action", "tool", "cargo-llvm-cov"),
        ):
            for decoy in (
                f'name: "{{{key}: {value}}}"',
                f"env: {{{key}: {value}}}",
            ):
                with self.subTest(action=action, decoy=decoy):
                    errors = self.check_flow(
                        f"\n      uses: {action}@{SHA},\n      {decoy}\n    "
                    )
                    self.assertEqual(len(errors), 1, errors)
                    self.assertIn(f"requires with.{key}", errors[0])
                    self.assertRegex(errors[0], r"workflow\.yml:5 ")

    def test_bare_dash_steps_require_and_find_inputs(self):
        errors = self.check_fixture(
            f"      -\n        uses: dtolnay/rust-toolchain@{SHA}\n"
        )
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("requires with.toolchain", errors[0])

        errors = self.check_fixture(
            f"      -\n        uses: dtolnay/rust-toolchain@{SHA}\n"
            "        with:\n          toolchain: 1.97.1\n"
        )
        self.assertEqual(errors, [])

    def test_block_steps_support_flow_with_mappings(self):
        for action, key, value in (
            ("dtolnay/rust-toolchain", "toolchain", "1.97.1"),
            ("taiki-e/install-action", "tool", "cargo-llvm-cov"),
        ):
            with self.subTest(action=action, case="valid"):
                errors = self.check_fixture(
                    f"      - uses: {action}@{SHA}\n"
                    f"        with: {{{key}: {value}}}\n"
                )
                self.assertEqual(errors, [])
            with self.subTest(action=action, case="empty"):
                errors = self.check_fixture(
                    f"      - uses: {action}@{SHA}\n"
                    f'        with: {{{key}: ""}}\n'
                )
                self.assertEqual(len(errors), 1, errors)
                self.assertIn(f"requires with.{key}", errors[0])

    def test_quoted_and_commented_scalars_do_not_create_flow_uses(self):
        pinned_checkout = f"      - uses: actions/checkout@{SHA}\n"
        for body in (
            '      - name: "example {uses: fake/action@v1}"\n'
            "        run: echo ok\n",
            "      - name: example # {uses: fake/action@v1}\n"
            "        run: echo ok\n",
            '      - "run": \'echo "{uses: fake/action@v1}"\'\n',
            '      - run: \'echo "{uses: fake/action@v1}"\'\n',
        ):
            with self.subTest(body=body):
                self.assertEqual(self.check_fixture(body + pinned_checkout), [])

        text = workflow(pinned_checkout).replace(
            "name: test", 'name: "example, uses: fake/action@v1"', 1
        )
        self.assertEqual(self.check_workflow(text), [])

    def test_flow_string_decoys_do_not_duplicate_or_hide_real_uses(self):
        decoy = 'name: "example, uses: fake/action@v1"'
        errors = self.check_flow(f'{decoy}, uses: "actions/checkout@{SHA}"')
        self.assertEqual(errors, [])

        errors = self.check_flow(f"{decoy}, uses: actions/checkout@v7")
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("non-SHA uses: actions/checkout@v7", errors[0])

    def test_multiline_flow_steps_accept_direct_required_inputs(self):
        for mapping in (
            f'uses: dtolnay/rust-toolchain@{SHA}, with: {{toolchain: "1.97.1"}}',
            f"\n      uses: dtolnay/rust-toolchain@{SHA},\n"
            '      with: {\n        toolchain: "1.97.1"\n      }\n    ',
        ):
            with self.subTest(mapping=mapping):
                self.assertEqual(self.check_flow(mapping), [])

    def test_flow_with_and_required_inputs_must_have_mapping_scalar_types(self):
        for mapping in (
            f'uses: dtolnay/rust-toolchain@{SHA}, with: "{{toolchain: 1.97.1}}"',
            f"uses: dtolnay/rust-toolchain@{SHA}, "
            "with: {toolchain: {version: 1.97.1}}",
            f"uses: dtolnay/rust-toolchain@{SHA}, with: {{toolchain: [1.97.1]}}",
            f"uses: taiki-e/install-action@{SHA}, with: {{tool: {{name: cargo-llvm-cov}}}}",
        ):
            with self.subTest(mapping=mapping):
                errors = self.check_flow(mapping)
                self.assertEqual(len(errors), 1, errors)
                self.assertIn("requires with.", errors[0])

        errors = self.check_fixture(
            f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
            '        with: "{toolchain: 1.97.1}"\n'
        )
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("requires with.toolchain", errors[0])

        errors = self.check_flow(
            f'uses: dtolnay/rust-toolchain@{SHA}, with: {{toolchain: "{{1.97.1}}"}}'
        )
        self.assertEqual(errors, [])

    def test_block_action_scalars_strip_comments_and_unquote(self):
        errors = self.check_fixture(
            f'      - "uses": "dtolnay/rust-toolchain@{SHA}" # pinned\n'
            '        "with": {toolchain: "1.97.1"} # required\n'
        )
        self.assertEqual(errors, [])

    def test_nested_flow_jobs_find_step_uses_exactly_once(self):
        for job in (
            "jobs:\n  test: {runs-on: ubuntu-latest, steps: [{uses: actions/checkout@v7}]}\n",
            "jobs: {test: {runs-on: ubuntu-latest, steps: [{uses: actions/checkout@v7}]}}\n",
        ):
            with self.subTest(job=job):
                text = "name: test\non: push\n" + job
                uses = list(guard.iter_uses(text))
                self.assertEqual(len(uses), 1, uses)
                self.assertEqual(uses[0][1], "actions/checkout@v7")
                errors = self.check_workflow(text)
                self.assertEqual(len(errors), 1, errors)
                self.assertIn("non-SHA uses: actions/checkout@v7", errors[0])

        text = (
            "name: test\non: push\n"
            f"jobs: {{test: {{runs-on: ubuntu-latest, steps: [{{uses: dtolnay/rust-toolchain@{SHA}}}]}}}}\n"
        )
        self.assertEqual(len(list(guard.iter_uses(text))), 1)
        errors = self.check_workflow(text)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("requires with.toolchain", errors[0])

        text = (
            "name: test\non: push\n"
            f"jobs: {{test: {{runs-on: ubuntu-latest, steps: [{{uses: dtolnay/rust-toolchain@{SHA}, "
            "with: {toolchain: 1.97.1}}}]}}}\n"
        )
        self.assertEqual(len(list(guard.iter_uses(text))), 1)
        self.assertEqual(self.check_workflow(text), [])

    def test_quoted_steps_key_preserves_step_input_association(self):
        missing = workflow(f"      - uses: dtolnay/rust-toolchain@{SHA}\n").replace(
            "    steps:", '    "steps":', 1
        )
        errors = self.check_workflow(missing)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("requires with.toolchain", errors[0])

        valid = workflow(
            f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
            "        with:\n          toolchain: 1.97.1\n"
        ).replace("    steps:", '    "steps":', 1)
        self.assertEqual(self.check_workflow(valid), [])
        match = guard.STEPS_RE.match('    "steps":')
        self.assertIsNotNone(match)
        self.assertEqual(match.group(1), "    ")

    def test_quoted_with_child_keys_and_capture_groups(self):
        for version in ("1.97.1", "1.98.0"):
            with self.subTest(version=version):
                errors = self.check_fixture(
                    f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
                    "        with:\n"
                    f'          "toolchain": "{version}"\n'
                )
                self.assertEqual(errors, [])

        errors = self.check_fixture(
            f"      - uses: dtolnay/rust-toolchain@{SHA}\n"
            "        with:\n"
            '          "toolchain": ""\n'
        )
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("requires with.toolchain", errors[0])

        match = guard.KEY_RE.match('          "toolchain": "1.97.1"')
        self.assertIsNotNone(match)
        self.assertEqual(match.group(1), "          ")
        self.assertEqual(match.group(2), "toolchain")
        self.assertEqual(match.group(3), '"1.97.1"')

    def test_quoted_block_scalar_keys_mask_bodies_and_keep_captures(self):
        for header in ('"run": |', "'run': |-", '"run": |2', "'run': >-"):
            with self.subTest(header=header):
                body = (
                    f"      - {header}\n"
                    "          uses: fake/action@v1\n"
                    "          - name: fake\n"
                    f"      - uses: actions/checkout@{SHA}\n"
                )
                self.assertEqual(self.check_fixture(body), [])
                self.assertEqual(len(guard.split_steps(workflow(body))), 2)

        match = guard.BLOCK_SCALAR_RE.match('      - "run": |-2')
        self.assertIsNotNone(match)
        self.assertEqual(match.group(1), "      ")
        self.assertEqual(match.group(2), "run")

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

    @unittest.skipIf(yaml is None, "PyYAML is unavailable")
    def test_all_workflow_uses_match_pyyaml_recursive_walk(self):
        workflows = sorted((ROOT / ".github" / "workflows").glob("*.y*ml"))
        self.assertEqual(len(workflows), 17)
        expected = []
        actual = []

        def collect_uses(node):
            if isinstance(node, dict):
                for key, value in node.items():
                    if key == "uses" and isinstance(value, str):
                        expected.append(value)
                    else:
                        collect_uses(value)
            elif isinstance(node, list):
                for value in node:
                    collect_uses(value)

        for path in workflows:
            text = path.read_text()
            collect_uses(yaml.safe_load(text))
            actual.extend(
                value
                for _, value, _ in guard.iter_uses(text)
                if not value.startswith(("./", "docker://"))
            )
        self.assertEqual(actual, expected)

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
