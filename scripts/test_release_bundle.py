import hashlib
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/package-release-bundle.sh"
BACKEND = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "a" * 64
OBSERVER = "ghcr.io/kubedoio/rustshare-chat-observer@sha256:" + "b" * 64


class ReleaseBundleTest(unittest.TestCase):
    def test_bundle_is_checksummed_and_has_install_inputs(self):
        with tempfile.TemporaryDirectory() as output:
            subprocess.run(
                [str(SCRIPT), "0.8.0-alpha.8", "1" * 40, BACKEND, OBSERVER, output],
                check=True,
                capture_output=True,
                text=True,
            )
            archive = Path(output) / "rustshare-v0.8.0-alpha.8-deployment-bundle.tar.gz"
            checksum = archive.with_suffix(archive.suffix + ".sha256")
            self.assertEqual(checksum.read_text().split()[0], hashlib.sha256(archive.read_bytes()).hexdigest())

            with tarfile.open(archive, "r:gz") as bundle:
                files = {
                    member.name: bundle.extractfile(member).read()
                    for member in bundle.getmembers()
                    if member.isfile()
                }
            prefix = "rustshare-v0.8.0-alpha.8-deployment-bundle/"
            self.assertIn(prefix + "docker-compose.prod.yml", files)
            self.assertIn(prefix + "docker-compose.monitoring.yml", files)
            self.assertIn(prefix + "docker-compose.restore-drill.yml", files)
            for filename in (
                "docker-compose.conformance.yml",
                "docker-compose.dev.yml",
                "docker-compose.frontend.yml",
                "docker-compose.fws-candidate.yml",
            ):
                self.assertNotIn(prefix + filename, files)
            launcher = files[prefix + "scripts/elembra.sh"].decode()
            self.assertIn('files+=(-f docker-compose.prod.yml)', launcher)
            self.assertIn('ELEMBRA_DEPLOYMENT_PROFILE:-source', launcher)
            self.assertIn(b'"127.0.0.1:8080:80"', files[prefix + "docker-compose.prod.yml"])
            self.assertIn(prefix + "LICENSE", files)
            self.assertIn(prefix + "scripts/elembra.sh", files)
            self.assertIn(prefix + "docs/runbooks/customer-alpha.md", files)
            self.assertIn(prefix + "docs/runbooks/docker-resource-safety.md", files)
            self.assertNotIn(prefix + ".env", files)
            self.assertFalse(any(name.startswith(prefix + "backend/") for name in files))
            self.assertFalse(any(name.startswith(prefix + "frontend/") for name in files))
            self.assertEqual(files[prefix + "container-images.txt"].decode().splitlines(), [BACKEND, OBSERVER])
            self.assertIn(BACKEND.encode(), files[prefix + "RELEASE-MANIFEST.env"])
            self.assertIn(b"sha256sum -c SHA256SUMS", files[prefix + "INSTALL-RELEASE.md"])

            for line in files[prefix + "SHA256SUMS"].decode().splitlines():
                digest, relative = line.split("  ", 1)
                member_path = prefix + relative.removeprefix("./")
                self.assertEqual(digest, hashlib.sha256(files[member_path]).hexdigest(), member_path)

    def test_core_bundle_accepts_only_pinned_private_registry(self):
        image = "localhost:5443/private/backend@sha256:" + "c" * 64
        with tempfile.TemporaryDirectory() as output:
            subprocess.run([str(SCRIPT), "--core-only", "0.8.0-alpha.8", "1" * 40, image, output], check=True, capture_output=True)
            archive = Path(output) / "rustshare-v0.8.0-alpha.8-deployment-bundle.tar.gz"
            with tarfile.open(archive) as bundle:
                prefix = "rustshare-v0.8.0-alpha.8-deployment-bundle/"
                self.assertEqual(bundle.extractfile(prefix + "container-images.txt").read().decode().splitlines(), [image])
                instructions = bundle.extractfile(prefix + "INSTALL-RELEASE.md").read()
                self.assertIn(b"init --core-only --release", instructions)
                self.assertNotIn(b"init --with-chat", instructions)
                self.assertNotIn(b"export ELEMBRA_CHAT_OBSERVER_IMAGE", instructions)
            for invalid in ["localhost:5443/private/backend:latest", "user:password@registry.example/backend@sha256:" + "a" * 64]:
                result = subprocess.run([str(SCRIPT), "--core-only", "0.8.0-alpha.8", "1" * 40, invalid, output], capture_output=True)
                self.assertNotEqual(result.returncode, 0)

    def test_rejects_mutable_image_tags(self):
        with tempfile.TemporaryDirectory() as output:
            result = subprocess.run(
                [str(SCRIPT), "0.8.0-alpha.8", "1" * 40, "ghcr.io/kubedoio/rustshare-backend:alpha8", OBSERVER, output],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("sha256 digest", result.stderr)


if __name__ == "__main__":
    unittest.main()
