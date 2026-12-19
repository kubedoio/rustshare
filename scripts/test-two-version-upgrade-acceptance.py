#!/usr/bin/env python3
"""Fixture checks for the explicit two-bundle upgrade harness."""

import hashlib
import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RUNNER = ROOT / "scripts/run-two-version-upgrade-acceptance.sh"


class TwoVersionUpgradeContractTest(unittest.TestCase):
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
        return archive

    def test_requires_two_distinct_digest_pinned_qualified_identities_before_docker(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            previous = self.make_bundle(root, "previous", "0.8.0-alpha.8", "a" * 40, "1" * 64)
            candidate = self.make_bundle(root, "candidate", "0.8.0-alpha.8", "b" * 40, "3" * 64)
            bindir = root / "bin"
            bindir.mkdir()
            docker_calls = root / "docker-calls"
            docker = bindir / "docker"
            docker.write_text(f"#!/bin/sh\necho called >>'{docker_calls}'\nexit 99\n")
            docker.chmod(0o755)
            result = subprocess.run(
                [str(RUNNER), str(previous), str(candidate), str(root / "evidence")],
                env=os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}"},
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(docker_calls.exists(), "invalid candidate identity must fail before deployment")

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
        )
        positions = [script.index(phase) for phase in phases]
        self.assertEqual(positions, sorted(positions))
        self.assertIn("<previous-bundle.tar.gz> <candidate-bundle.tar.gz>", script)
        self.assertIn("no downgrade is attempted", script)
        self.assertNotIn("docker build", script)


if __name__ == "__main__":
    unittest.main()
