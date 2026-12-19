#!/usr/bin/env python3
"""Offline contract tests for the installed release bundle preflight."""

import hashlib
import os
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = "a" * 40
BACKEND = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "1" * 64
OBSERVER = "ghcr.io/kubedoio/rustshare-chat-observer@sha256:" + "2" * 64


class InstalledReleaseBundleTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.bundle = root / "bundle"
        self.bin = root / "bin"
        self.bundle.mkdir()
        self.bin.mkdir()
        self.version = "0.8.1"
        self.images = [BACKEND, OBSERVER]
        self.revisions = {BACKEND: SOURCE, OBSERVER: SOURCE}
        self.versions = {BACKEND: self.version, OBSERVER: self.version}
        self.repo_digests = {BACKEND: BACKEND, OBSERVER: OBSERVER}
        self.write_fixture()
        docker = self.bin / "docker"
        docker.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args=sys.argv[1:]\n"
            "if args[0] == 'pull': sys.exit(0)\n"
            "if args[:2] == ['image','inspect']:\n"
            " image=args[2]; template=args[4]\n"
            " if '.Id' in template: print('sha256:' + '9'*64)\n"
            " elif 'RepoDigests' in template: print(json.loads(os.environ['REPO_DIGESTS']).get(image, ''))\n"
            " elif 'revision' in template: print(json.loads(os.environ['REVISIONS']).get(image, ''))\n"
            " elif 'version' in template: print(json.loads(os.environ['VERSIONS']).get(image, ''))\n"
            " else: sys.exit(9)\n"
            " sys.exit(0)\n"
            "sys.exit(90)\n"
        )
        docker.chmod(0o755)

    def write_fixture(self):
        (self.bundle / "container-images.txt").write_text("\n".join(self.images) + "\n")
        (self.bundle / "RELEASE-MANIFEST.env").write_text(
            f"VERSION={self.version}\nSOURCE_COMMIT={SOURCE}\n"
            f"RUSTSHARE_BACKEND_IMAGE={self.images[0]}\n"
            f"ELEMBRA_CHAT_OBSERVER_IMAGE={self.images[1]}\n"
        )
        checksums = []
        for name in ("container-images.txt", "RELEASE-MANIFEST.env"):
            digest = hashlib.sha256((self.bundle / name).read_bytes()).hexdigest()
            checksums.append(f"{digest}  {name}")
        (self.bundle / "SHA256SUMS").write_text("\n".join(checksums) + "\n")

    def run_gate(self):
        env = os.environ | {
            "PATH": f"{self.bin}:{os.environ['PATH']}",
            "REPO_DIGESTS": __import__("json").dumps(self.repo_digests),
            "REVISIONS": __import__("json").dumps(self.revisions),
            "VERSIONS": __import__("json").dumps(self.versions),
        }
        return subprocess.run(
            [str(ROOT / "scripts/verify-installed-release-bundle.sh"), str(self.bundle)],
            env=env,
            capture_output=True,
            text=True,
        )

    def test_accepts_exact_digests_and_matching_image_labels(self):
        result = self.run_gate()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("INSTALLED_BUNDLE_VERIFIED=true", result.stdout)

    def test_rejects_missing_image_digest(self):
        self.repo_digests[BACKEND] = ""
        self.assertNotEqual(self.run_gate().returncode, 0)

    def test_rejects_mismatched_image_digest(self):
        self.repo_digests[BACKEND] = BACKEND.rsplit(":", 1)[0] + ":" + "3" * 64
        self.assertNotEqual(self.run_gate().returncode, 0)

    def test_rejects_mismatched_version_and_source_revision(self):
        self.versions[OBSERVER] = "0.8.0"
        self.assertNotEqual(self.run_gate().returncode, 0)
        self.versions[OBSERVER] = self.version
        self.revisions[BACKEND] = "b" * 40
        self.assertNotEqual(self.run_gate().returncode, 0)

    def test_rejects_malformed_inventory_digest(self):
        self.images[0] = "ghcr.io/kubedoio/rustshare-backend:latest"
        self.write_fixture()
        self.assertNotEqual(self.run_gate().returncode, 0)


if __name__ == "__main__":
    unittest.main()
