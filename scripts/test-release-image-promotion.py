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
STABLE_TAGS = "\n".join(f"type=raw,value={tag}" for tag in ("0.8.0", "0.8", "0", "latest"))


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
        self.env.pop("ALLOW_ROLLING_ALIAS_UPDATES", None)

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

    def run_stable(self, allow_rolling=None, preexisting_tags=()):
        state_path = Path(self.env["DOCKER_STATE"])
        state = json.loads(state_path.read_text())
        old_digest = "sha256:" + "3" * 64
        state["tags"].update({ref: old_digest for ref in preexisting_tags})
        state_path.write_text(json.dumps(state))
        self.env["RELEASE_TAGS"] = STABLE_TAGS
        self.env.pop("ALLOW_ROLLING_ALIAS_UPDATES", None)
        if allow_rolling is not None:
            self.env["ALLOW_ROLLING_ALIAS_UPDATES"] = allow_rolling
        return self.run_promotion(False)

    @staticmethod
    def created_refs(call):
        return [call[index + 1] for index, arg in enumerate(call[:-1]) if arg == "--tag"]

    def assert_stable_tags_have_new_digests(self):
        state = json.loads(Path(self.env["DOCKER_STATE"]).read_text())
        for repo, digest in ((BACKEND, BACKEND_DIGEST), (OBSERVER, OBSERVER_DIGEST)):
            for tag in ("0.8.0", "sha-0123456", "0.8", "0", "latest"):
                self.assertEqual(state["tags"][f"{repo}:{tag}"], digest)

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

    def test_stable_release_updates_existing_rolling_aliases_after_immutable_verify(self):
        immutable_refs = {
            f"{repo}:{tag}"
            for repo in (BACKEND, OBSERVER)
            for tag in ("0.8.0", "sha-0123456")
        }
        rolling_refs = {
            f"{repo}:{tag}" for repo in (BACKEND, OBSERVER) for tag in ("0.8", "0", "latest")
        }

        result = self.run_stable(allow_rolling="true", preexisting_tags=rolling_refs)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_stable_tags_have_new_digests()
        calls = self.call_log()
        creates = [call for call in calls if call[0:3] == ["buildx", "imagetools", "create"]]
        create_indices = [calls.index(call) for call in creates]
        first_create = create_indices[0]
        absence_inspects = [
            index
            for index, call in enumerate(calls[:first_create])
            if call[0:3] == ["buildx", "imagetools", "inspect"]
        ]
        self.assertEqual({calls[index][3] for index in absence_inspects}, immutable_refs)

        immutable_creates = [
            index
            for index, call in enumerate(calls)
            if call[0:3] == ["buildx", "imagetools", "create"]
            and any(ref in immutable_refs for ref in self.created_refs(call))
        ]
        rolling_creates = [
            index
            for index, call in enumerate(calls)
            if call[0:3] == ["buildx", "imagetools", "create"]
            and any(ref in rolling_refs for ref in self.created_refs(call))
        ]
        self.assertEqual(len(immutable_creates), 2)
        self.assertEqual(len(rolling_creates), 2)
        self.assertLess(max(immutable_creates), min(rolling_creates))

        immutable_readbacks = [
            index
            for index, call in enumerate(calls)
            if call[0:3] == ["buildx", "imagetools", "inspect"] and call[3] in immutable_refs
        ]
        self.assertEqual(len(immutable_readbacks), len(immutable_refs) * 2)
        verified_immutable = [index for index in immutable_readbacks if index > max(immutable_creates)]
        self.assertEqual(len(verified_immutable), len(immutable_refs))
        self.assertTrue(all(index < min(rolling_creates) for index in verified_immutable))
        for ref in rolling_refs:
            readback = next(
                index
                for index, call in enumerate(calls)
                if call[0:3] == ["buildx", "imagetools", "inspect"] and call[3] == ref and index > max(rolling_creates)
            )
            self.assertGreater(readback, max(rolling_creates))

    def test_stable_release_creates_absent_rolling_aliases_in_strict_mode(self):
        result = self.run_stable()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_stable_tags_have_new_digests()

    def test_immutable_collision_blocks_even_when_rolling_updates_allowed(self):
        rolling_refs = [
            f"{repo}:{tag}" for repo in (BACKEND, OBSERVER) for tag in ("0.8", "0", "latest")
        ]

        result = self.run_stable(
            allow_rolling="true", preexisting_tags=[*rolling_refs, f"{BACKEND}:0.8.0"]
        )

        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(any(call[0:3] == ["buildx", "imagetools", "create"] for call in self.call_log()))

    def test_rolling_aliases_stay_strict_absent_by_default(self):
        result = self.run_stable(preexisting_tags=[f"{BACKEND}:0.8"])

        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(any(call[0:3] == ["buildx", "imagetools", "create"] for call in self.call_log()))

    def test_unknown_tags_are_treated_as_immutable(self):
        state_path = Path(self.env["DOCKER_STATE"])
        state = json.loads(state_path.read_text())
        state["tags"][f"{BACKEND}:edge"] = "sha256:" + "3" * 64
        state_path.write_text(json.dumps(state))
        self.env["RELEASE_TAGS"] = "type=raw,value=0.8.0\ntype=raw,value=edge"
        self.env["ALLOW_ROLLING_ALIAS_UPDATES"] = "true"

        result = self.run_promotion(False)

        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(any(call[0:3] == ["buildx", "imagetools", "create"] for call in self.call_log()))

    def test_invalid_rolling_alias_flag_rejected_before_registry_access(self):
        result = self.run_stable(allow_rolling="yes")

        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.call_log(), [])

    def test_workflow_enables_rolling_updates_only_for_release_publication(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text()
        step = workflow.split("- name: Publish verified image references", 1)[1].split("\n      - name:", 1)[0]
        self.assertIn(
            "ALLOW_ROLLING_ALIAS_UPDATES: ${{ needs.validate-tag.outputs.qualification_only != 'true' }}",
            step,
        )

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
        checkout = job.index("uses: actions/checkout@")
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
