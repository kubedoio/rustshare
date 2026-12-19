#!/usr/bin/env python3
"""Offline contract tests for qualification and release image promotion."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
BACKEND = "ghcr.io/kubedoio/rustshare-backend"
OBSERVER = "ghcr.io/kubedoio/rustshare-chat-observer"
BACKEND_DIGEST = "sha256:" + "1" * 64
OBSERVER_DIGEST = "sha256:" + "2" * 64
COMMIT = "0123456789abcdef0123456789abcdef01234567"


class ImagePromotionTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        bin_dir = Path(self.tmp.name)
        docker = bin_dir / "docker"
        docker.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args=sys.argv[1:]\n"
            "with open(os.environ['DOCKER_CALLS'], 'a') as f: f.write(json.dumps(args)+'\\n')\n"
            "state=json.load(open(os.environ['DOCKER_STATE']))\n"
            "if args[0:3] == ['buildx','imagetools','inspect']:\n"
            " ref=args[3]\n"
            " if os.environ.get('COLLISION') == ref: print('Digest: '+state['collision']); sys.exit(0)\n"
            " if ref in state['tags']: print('Digest: '+state['tags'][ref]); sys.exit(0)\n"
            " print('manifest unknown', file=sys.stderr); sys.exit(1)\n"
            "if args[0:3] == ['buildx','imagetools','create']:\n"
            " source=args[-1]\n"
            " image, digest=source.rsplit('@',1)\n"
            " for i,arg in enumerate(args[:-1]):\n"
            "  if arg == '--tag': state['tags'][args[i+1]]=digest\n"
            " json.dump(state,open(os.environ['DOCKER_STATE'],'w'))\n"
            " sys.exit(0)\n"
            "sys.exit(90)\n"
        )
        docker.chmod(0o755)
        state = bin_dir / "docker-state.json"
        state.write_text(json.dumps({"tags": {}, "collision": OBSERVER_DIGEST}))
        self.calls = bin_dir / "docker-calls.jsonl"
        self.summary = bin_dir / "summary.md"
        self.env = os.environ | {
            "PATH": f"{bin_dir}:{os.environ['PATH']}",
            "DOCKER_STATE": str(state),
            "DOCKER_CALLS": str(self.calls),
            "GITHUB_STEP_SUMMARY": str(self.summary),
            "GITHUB_SHA": COMMIT,
            "IMAGE_NAME": BACKEND,
            "OBSERVER_IMAGE_NAME": OBSERVER,
            "IMAGE_DIGEST": BACKEND_DIGEST,
            "OBSERVER_IMAGE_DIGEST": OBSERVER_DIGEST,
            "RELEASE_COMMIT": COMMIT,
            "RELEASE_TAGS": "type=raw,value=0.8.0-alpha.9",
        }

    def run_promotion(self, qualification, collision=""):
        return subprocess.run(
            [str(ROOT / "scripts/promote-release-images.sh")],
            env=self.env | {"QUALIFICATION_ONLY": str(qualification).lower(), "COLLISION": collision},
            capture_output=True,
            text=True,
        )

    def call_log(self):
        if not self.calls.exists():
            return []
        return [json.loads(line) for line in self.calls.read_text().splitlines()]

    def test_qualification_readback_precedes_summary(self):
        result = self.run_promotion(True)
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.call_log()
        creates = [call for call in calls if call[0:3] == ["buildx", "imagetools", "create"]]
        self.assertEqual(len(creates), 2)
        inspect_indices = [i for i, call in enumerate(calls) if call[2] == "inspect"]
        self.assertGreater(inspect_indices[-1], calls.index(creates[-1]))
        self.assertIn(f"{BACKEND}:qualified-{COMMIT}", self.summary.read_text())

    def test_release_preflights_every_image_before_publishing_and_verifies_all_tags(self):
        result = self.run_promotion(False)
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.call_log()
        create_indices = [i for i, call in enumerate(calls) if call[0:3] == ["buildx", "imagetools", "create"]]
        inspect_indices = [i for i, call in enumerate(calls) if call[0:3] == ["buildx", "imagetools", "inspect"]]
        self.assertEqual(len(create_indices), 2)
        self.assertTrue(all(i < create_indices[0] for i in inspect_indices[:4]))
        self.assertEqual(len(inspect_indices), 8)  # Four absence checks, then four digest read-backs.

    def test_observer_collision_fails_before_any_publish(self):
        collision_ref = f"{OBSERVER}:0.8.0-alpha.9"
        result = self.run_promotion(False, collision_ref)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(any(call[0:3] == ["buildx", "imagetools", "create"] for call in self.call_log()))

    def test_invalid_digest_fails_before_registry_access(self):
        result = subprocess.run(
            [str(ROOT / "scripts/promote-release-images.sh")],
            env=self.env | {"QUALIFICATION_ONLY": "true", "IMAGE_DIGEST": "invalid", "COLLISION": ""},
            capture_output=True,
            text=True,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.call_log(), [])

    def test_workflow_checks_out_validated_commit_before_running_helper(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text()
        job = workflow.split("  promote-verified-images:", 1)[1].split("\n  create-release:", 1)[0]
        checkout = job.index("actions/checkout@v7")
        source_ref = job.index("ref: ${{ needs.validate-tag.outputs.commit }}")
        helper = job.index("scripts/promote-release-images.sh")
        self.assertLess(checkout, source_ref)
        self.assertLess(source_ref, helper)

    def test_release_smoke_checks_use_the_digests_that_are_scanned_and_promoted(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text()
        for marker in (
            "Smoke test observer candidate",
            "Inspect backend runtime dependencies",
            "Boot smoke test (exec bit + dynamic linker)",
        ):
            step = workflow.split(f"- name: {marker}", 1)[1].split("\n      - name:", 1)[0]
            self.assertIn("steps.qualified.outputs", step)
            self.assertNotIn("qualified-${RELEASE_COMMIT}", step)
            self.assertNotIn("candidate-${GITHUB_RUN_ID}", step)


if __name__ == "__main__":
    unittest.main()
