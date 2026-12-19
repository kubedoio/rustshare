#!/usr/bin/env python3
"""Offline contract tests for the qualified release image provenance gate."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE_SHA = "0123456789abcdef0123456789abcdef01234567"
BACKEND = "oci://ghcr.io/kubedoio/rustshare-backend@sha256:" + "1" * 64
OBSERVER = "oci://ghcr.io/kubedoio/rustshare-chat-observer@sha256:" + "2" * 64
RUN = "https://github.com/kubedoio/rustshare/actions/runs/12345/attempts/2"


class QualifiedImageGateTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        bin_dir = Path(self.tmp.name)
        mock = bin_dir / "gh"
        mock.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args = sys.argv[1:]\n"
            "with open(os.environ['GH_CALLS'], 'a') as f: f.write(json.dumps(args) + '\\n')\n"
            "if args[0:2] == ['attestation', 'verify']:\n"
            "  image = args[2]\n"
            "  run = 'https://github.com/kubedoio/rustshare/actions/runs/12345/attempts/2'\n"
            "  if os.environ.get('MODE') == 'split' and 'backend' in image: run = run.replace('12345', '11111')\n"
            "  if os.environ.get('MODE') == 'split' and 'observer' in image: run = run.replace('12345', '22222')\n"
            "  if os.environ.get('MODE') == 'attempt-split' and 'backend' in image: run = run.replace('/attempts/2', '/attempts/1')\n"
            "  if os.environ.get('MODE') == 'bad-url': run += '?unexpected=1'\n"
            "  print(json.dumps([{'verificationResult': {'statement': {'predicate': {'runDetails': {'metadata': {'invocationId': run}}}}}}]))\n"
            "elif args[0] == 'run' and args[1] == 'view':\n"
            "  conclusion = 'failure' if os.environ.get('MODE') == 'failed' else 'success'\n"
            "  event = 'push' if os.environ.get('MODE') == 'tag' else 'workflow_dispatch'\n"
            "  build_conclusion = 'skipped' if os.environ.get('MODE') == 'not-qualification' else 'success'\n"
            "  jobs = [\n"
            "    {'name': 'Build and push Docker image', 'status': 'completed', 'conclusion': 'success', 'steps': [{'name': 'Build and push candidate', 'status': 'completed', 'conclusion': build_conclusion}, {'name': 'Build and push observer candidate', 'status': 'completed', 'conclusion': build_conclusion}]},\n"
            "    {'name': 'Attest artifacts', 'status': 'completed', 'conclusion': 'success', 'steps': [{'name': 'Attest Docker image', 'status': 'completed', 'conclusion': 'success'}, {'name': 'Attest Chat observer image', 'status': 'completed', 'conclusion': 'success'}]},\n"
            "    {'name': 'Publish verified image references', 'status': 'completed', 'conclusion': 'success', 'steps': [{'name': 'Publish verified image references', 'status': 'completed', 'conclusion': 'success'}]}]\n"
            "  print(json.dumps({'databaseId': int(args[2]), 'attempt': int(args[4]), 'conclusion': conclusion, 'status': 'completed', 'event': event, 'headBranch': 'main', 'headSha': os.environ['SOURCE_SHA'], 'workflowName': 'Release', 'jobs': jobs}))\n"
            "else: sys.exit(90)\n"
        )
        mock.chmod(0o755)
        docker = bin_dir / "docker"
        docker.write_text(
            "#!/usr/bin/env python3\nimport json, os, sys\n"
            "if sys.argv[1] == 'pull': sys.exit(0)\n"
            "if sys.argv[1:3] == ['image', 'inspect']:\n"
            " mode=os.environ.get('MODE'); ref=sys.argv[3]\n"
            " version='' if mode == 'missing-version' else ('0.9.0-alpha.2' if mode == 'different-version' or (mode == 'image-version-mismatch' and 'observer' in ref) else '0.9.0-alpha.1')\n"
            " revision='f'*40 if mode == 'wrong-revision' else os.environ['SOURCE_SHA']\n"
            " print(json.dumps({'org.opencontainers.image.version': version, 'org.opencontainers.image.revision': revision}))\n"
            " sys.exit(0)\n"
            "sys.exit(90)\n"
        )
        docker.chmod(0o755)
        self.env = os.environ | {
            "PATH": f"{bin_dir}:{os.environ['PATH']}",
            "GH_CALLS": str(bin_dir / "calls.jsonl"),
            "SOURCE_SHA": SOURCE_SHA,
        }

    def run_gate(self, mode="success"):
        env = self.env | {"MODE": mode}
        return subprocess.run(
            [
                "python3",
                str(ROOT / "scripts/verify-qualified-release-images.py"),
                "--repo",
                "kubedoio/rustshare",
                "--source-sha",
                SOURCE_SHA,
                "--version",
                "0.9.0-alpha.1",
                "--github-output",
                os.environ.get("GITHUB_OUTPUT", str(Path(self.env["GH_CALLS"]).with_name("outputs"))),
                BACKEND,
                OBSERVER,
            ],
            env=env,
            capture_output=True,
            text=True,
        )

    def test_accepts_both_digests_from_one_successful_qualification_attempt(self):
        result = self.run_gate()
        self.assertEqual(result.returncode, 0, result.stderr)
        output = Path(self.env["GH_CALLS"]).with_name("outputs").read_text()
        self.assertIn("qualification_run_id=12345", output)
        self.assertIn("qualification_attempt=2", output)
        calls = [json.loads(line) for line in Path(self.env["GH_CALLS"]).read_text().splitlines()]
        attestations = [call for call in calls if call[:2] == ["attestation", "verify"]]
        self.assertEqual([call[2] for call in attestations], [BACKEND, OBSERVER])
        for call in attestations:
            self.assertIn("--repo", call)
            self.assertEqual(call[call.index("--repo") + 1], "kubedoio/rustshare")
            self.assertIn("--signer-workflow", call)
            self.assertEqual(
                call[call.index("--signer-workflow") + 1],
                "kubedoio/rustshare/.github/workflows/release.yml",
            )
            self.assertIn("--source-ref", call)
            self.assertEqual(call[call.index("--source-ref") + 1], "refs/heads/main")
            self.assertIn("--source-digest", call)
            self.assertEqual(call[call.index("--source-digest") + 1], SOURCE_SHA)
        run_views = [call for call in calls if call[:2] == ["run", "view"]]
        self.assertEqual(len(run_views), 1)
        self.assertEqual(run_views[0][2:5], ["12345", "--attempt", "2"])
        self.assertIn("jobs", run_views[0][run_views[0].index("--json") + 1].split(","))

    def test_rejects_images_from_different_attempts(self):
        self.assertNotEqual(self.run_gate("split").returncode, 0)
        self.assertNotEqual(self.run_gate("attempt-split").returncode, 0)

    def test_rejects_failed_or_tag_triggered_run(self):
        self.assertNotEqual(self.run_gate("failed").returncode, 0)
        Path(self.env["GH_CALLS"]).unlink()
        self.assertNotEqual(self.run_gate("tag").returncode, 0)

    def test_rejects_dispatch_without_successful_candidate_build_steps(self):
        self.assertNotEqual(self.run_gate("not-qualification").returncode, 0)

    def test_rejects_noncanonical_invocation_url(self):
        self.assertNotEqual(self.run_gate("bad-url").returncode, 0)

    def test_rejects_same_commit_images_qualified_for_another_version(self):
        self.assertNotEqual(self.run_gate("different-version").returncode, 0)

    def test_rejects_missing_image_version_evidence(self):
        self.assertNotEqual(self.run_gate("missing-version").returncode, 0)

    def test_rejects_mismatched_backend_and_observer_versions(self):
        self.assertNotEqual(self.run_gate("image-version-mismatch").returncode, 0)

    def test_rejects_wrong_oci_source_revision(self):
        self.assertNotEqual(self.run_gate("wrong-revision").returncode, 0)


if __name__ == "__main__":
    unittest.main()
