#!/usr/bin/env python3
"""Fixture checks for the explicit two-bundle upgrade harness."""

import hashlib
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RUNNER = ROOT / "scripts/run-two-version-upgrade-acceptance.sh"
ATTESTATION_VERIFIER = ROOT / "scripts/verify_pilot_attestation.py"


class TwoVersionUpgradeContractTest(unittest.TestCase):
    def verify_current_gh_attestation(
        self,
        signer: str,
        workflow_repository: str = "kubedoio/rustshare",
        workflow_ref: str = "refs/heads/main",
    ) -> subprocess.CompletedProcess[str]:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "attestation.json"
            invocation = "https://github.com/kubedoio/rustshare/actions/runs/123/attempts/1"
            path.write_text(
                json.dumps(
                    [
                        {
                            "verificationResult": {
                                "signature": {
                                    "certificate": {
                                        "runInvocationURI": invocation,
                                        "subjectAlternativeName": (
                                            "https://github.com/kubedoio/rustshare/"
                                            f".github/workflows/{signer}@refs/heads/main"
                                        ),
                                        "githubWorkflowRepository": workflow_repository,
                                        "githubWorkflowName": "Release",
                                        "githubWorkflowRef": workflow_ref,
                                    }
                                },
                                "statement": {
                                    "predicate": {
                                        "runDetails": {"metadata": {"invocationId": invocation}}
                                    },
                                    "subject": [{"digest": {"sha256": "a" * 64}}],
                                },
                            }
                        }
                    ]
                )
            )
            return subprocess.run(
                [
                    sys.executable,
                    str(ATTESTATION_VERIFIER),
                    "--attestation-json",
                    str(path),
                    "--repository",
                    "kubedoio/rustshare",
                    "--run-id",
                    "123",
                    "--run-attempt",
                    "1",
                    "--subject-sha256",
                    "a" * 64,
                    "--signer-workflow-ref",
                    "kubedoio/rustshare/.github/workflows/release.yml@refs/heads/main",
                ],
                capture_output=True,
                text=True,
            )

    def test_accepts_current_github_cli_attestation_certificate_fields(self):
        result = self.verify_current_gh_attestation("release.yml")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_rejects_current_github_cli_attestation_from_other_workflow(self):
        result = self.verify_current_gh_attestation("unrelated.yml")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not match producer run", result.stderr)

    def test_rejects_current_github_cli_attestation_from_other_repository(self):
        result = self.verify_current_gh_attestation(
            "release.yml", workflow_repository="attacker/rustshare"
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not match producer run", result.stderr)

    def test_rejects_current_github_cli_attestation_from_other_ref(self):
        result = self.verify_current_gh_attestation(
            "release.yml", workflow_ref="refs/heads/attacker"
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not match producer run", result.stderr)

    def make_bundle(self, base: Path, label: str, version: str, revision: str, image_digest: str) -> Path:
        root = base / label
        (root / "scripts").mkdir(parents=True)
        image = f"ghcr.io/kubedoio/rustshare-backend@sha256:{image_digest}"
        observer = "ghcr.io/kubedoio/rustshare-chat-observer@sha256:" + "2" * 64
        (root / "RELEASE-MANIFEST.env").write_text(
            f"VERSION={version}\nSOURCE_COMMIT={revision}\nRUSTSHARE_BACKEND_IMAGE={image}\nELEMBRA_CHAT_OBSERVER_IMAGE={observer}\n"
        )
        verifier = root / "scripts/verify-installed-release-bundle.sh"
        verifier.write_text("#!/bin/sh\necho INSTALLED_BUNDLE_VERIFIED=true\n")
        verifier.chmod(0o755)
        archive = base / f"{label}.tar.gz"
        with tarfile.open(archive, "w:gz") as output:
            output.add(root, arcname=label)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        archive.with_suffix(archive.suffix + ".sha256").write_text(f"{digest}  {archive.name}\n")
        (root / "RELEASE-MANIFEST.env").write_text(
            f"VERSION={version}\nSOURCE_COMMIT={revision}\nRUSTSHARE_BACKEND_IMAGE={image}\nELEMBRA_CHAT_OBSERVER_IMAGE={observer}\n"
        )
        manifest = {
            "version": version,
            "source": {"commit": revision, "tree": "c" * 40},
            "qualification": {"run_id": 123, "attempt": 1},
            "images": {
                "backend": {"reference": image, "digest": "sha256:" + image_digest},
                "observer": {"reference": observer, "digest": "sha256:" + "2" * 64},
            },
            "bundle_sha256": digest,
            "qualification_only": True,
        }
        Path(str(archive) + ".qualification.json").write_text(json.dumps(manifest))
        invocation = "https://github.com/kubedoio/rustshare/actions/runs/123/attempts/1"
        attestation = [{"verificationResult": {
            "signature": {"certificate": {
                "runInvocationUri": invocation,
                "extensions": {
                    "sourceRepository": "kubedoio/rustshare",
                    "sourceRepositoryWorkflow": ".github/workflows/release.yml",
                    "sourceRepositoryRef": "refs/heads/main",
                },
            }},
            "statement": {
                "predicate": {"runDetails": {"metadata": {"invocationId": invocation}}},
                "subject": [{"digest": {"sha256": digest}}],
            },
        }}]
        Path(str(archive) + ".attestation.json").write_text(json.dumps(attestation))
        Path(str(archive) + ".producer.env").write_text("ATTESTATION_RUN_ID=123\nATTESTATION_ATTEMPT=1\n")
        return archive

    def test_rejects_invalid_attestation_before_docker(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = self.make_bundle(root, "previous", "0.8.0-alpha.8", "a" * 40, "1" * 64)
            candidate = self.make_bundle(root, "candidate", "0.8.0-alpha.8", "b" * 40, "3" * 64)
            Path(str(candidate) + ".attestation.json").write_text("[]")
            bindir = root / "bin"
            bindir.mkdir()
            docker_calls = root / "docker-calls"
            docker = bindir / "docker"
            docker.write_text(f"#!/bin/sh\necho called >>'{docker_calls}'\nexit 99\n")
            docker.chmod(0o755)
            gh = bindir / "gh"
            gh.write_text("#!/bin/sh\necho cccccccccccccccccccccccccccccccccccccccc\n")
            gh.chmod(0o755)
            result = subprocess.run(
                [str(RUNNER), str(previous), str(candidate), str(root / "evidence")],
                env=os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}"},
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("provenance does not match", result.stderr)
            self.assertFalse(docker_calls.exists(), "invalid candidate identity must fail before deployment")

    def test_rejects_missing_attestation_before_docker(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = self.make_bundle(root, "previous", "0.8.0-alpha.8", "a" * 40, "1" * 64)
            candidate = self.make_bundle(root, "candidate", "0.8.0-alpha.9", "b" * 40, "3" * 64)
            Path(str(candidate) + ".attestation.json").unlink()
            bindir = root / "bin"
            bindir.mkdir()
            docker_calls = root / "docker-calls"
            docker = bindir / "docker"
            docker.write_text(f"#!/bin/sh\necho called >>'{docker_calls}'\nexit 99\n")
            docker.chmod(0o755)
            gh = bindir / "gh"
            gh.write_text("#!/bin/sh\necho cccccccccccccccccccccccccccccccccccccccc\n")
            gh.chmod(0o755)
            result = subprocess.run(
                [str(RUNNER), str(previous), str(candidate), str(root / "evidence")],
                env=os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}"},
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("trusted bundle evidence is missing", result.stderr)
            self.assertFalse(docker_calls.exists())

    def test_harness_orders_upgrade_and_fresh_volume_recovery_without_downgrade(self):
        script = RUNNER.read_text()
        phases = (
            "upgrade-previous",
            "pre-upgrade-backup-verification.txt",
            "upgrade-candidate",
            "candidate-permissions.env",
            "# Recovery starts the previous version on fresh volumes",
            "restore-stack.sh --with-chat",
            "PILOT_MODE=restore-verify",
            "BETA_SMOKE_PERSISTENCE_STATE_VERIFIED=passed",
            "recovery-permissions.env",
        )
        positions = [script.index(phase) for phase in phases]
        self.assertEqual(positions, sorted(positions))
        restore = script.index("restore-stack.sh --with-chat")
        identity_check = script.index(
            'verify_running_identity "$previous" "$previous_image" "$previous_sha" "$previous_version"',
            restore,
        )
        self.assertLess(restore, identity_check)
        self.assertLess(identity_check, script.index("PILOT_MODE=restore-verify", identity_check))
        self.assertIn("<previous-bundle.tar.gz> <candidate-bundle.tar.gz>", script)
        self.assertIn("no downgrade is attempted", script)
        self.assertNotIn("docker build", script)
        self.assertIn("PREVIOUS_BUNDLE_SHA256", script)
        self.assertIn("CANDIDATE_BUNDLE_SHA256", script)


if __name__ == "__main__":
    unittest.main()
