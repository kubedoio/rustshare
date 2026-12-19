import hashlib
import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/package-release-bundle.sh"
BACKEND = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "a" * 64
OBSERVER = "ghcr.io/kubedoio/rustshare-chat-observer@sha256:" + "b" * 64
VERSION = "0.8.0-alpha.8"
PREFIX = f"rustshare-v{VERSION}-deployment-bundle/"
# Legacy invocations must not inherit an ambient public reference from CI.
LEGACY_ENV = {**os.environ, "RUSTSHARE_PUBLIC_BACKEND_IMAGE": ""}


def read_bundle(archive: Path) -> dict:
    with tarfile.open(archive, "r:gz") as bundle:
        return {
            member.name: bundle.extractfile(member).read()
            for member in bundle.getmembers()
            if member.isfile()
        }


class ReleaseBundleTest(unittest.TestCase):
    def assert_checksums(self, files: dict) -> None:
        listed = set()
        prefix = next(name[:-len("SHA256SUMS")] for name in files if name.endswith("/SHA256SUMS"))
        for line in files[prefix + "SHA256SUMS"].decode().splitlines():
            digest, relative = line.split("  ", 1)
            member_path = prefix + relative.removeprefix("./")
            listed.add(member_path)
            self.assertEqual(digest, hashlib.sha256(files[member_path]).hexdigest(), member_path)
        # Reverse direction: every bundled file except SHA256SUMS must be
        # covered, so a silently dropped entry cannot pass.
        unlisted = {
            name
            for name in files
            if name != prefix + "SHA256SUMS" and name not in listed
        }
        self.assertEqual(unlisted, set())

    def test_bundle_is_checksummed_and_has_install_inputs(self):
        with tempfile.TemporaryDirectory() as output:
            subprocess.run(
                [str(SCRIPT), "0.8.0-alpha.8", "1" * 40, BACKEND, OBSERVER, output],
                check=True,
                capture_output=True,
                text=True,
                env=LEGACY_ENV,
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
            prefix = PREFIX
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
            # Legacy invocation without a public reference preserves the old
            # single-file behavior and must not invent a qualification file.
            self.assertNotIn(prefix + "container-images.qualification.txt", files)
            self.assertIn(BACKEND.encode(), files[prefix + "RELEASE-MANIFEST.env"])
            self.assertIn(b"sha256sum -c SHA256SUMS", files[prefix + "INSTALL-RELEASE.md"])
            self.assert_checksums(files)

    def test_pre_tag_candidate_binds_qualification_identity_and_is_reproducible(self):
        commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=ROOT, text=True).strip()
        with tempfile.TemporaryDirectory() as output:
            args = [str(SCRIPT), "--candidate-qualification", "123456", "2", tree,
                    "0.8.0-alpha.9", commit, BACKEND, OBSERVER, output]
            subprocess.run(args, check=True, capture_output=True, text=True, env=LEGACY_ENV)
            archive = Path(output) / "rustshare-v0.8.0-alpha.9-deployment-bundle.tar.gz"
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            files = read_bundle(archive)
            manifest = files["rustshare-v0.8.0-alpha.9-deployment-bundle/RELEASE-MANIFEST.env"].decode()
            for value in (f"SOURCE_COMMIT={commit}", f"SOURCE_TREE={tree}",
                          "QUALIFICATION_RUN_ID=123456", "QUALIFICATION_ATTEMPT=2",
                          "QUALIFICATION_ONLY=true",
                          f"BACKEND_IMAGE_DIGEST={BACKEND.split('@')[1]}",
                          f"OBSERVER_IMAGE_DIGEST={OBSERVER.split('@')[1]}"):
                self.assertIn(value, manifest)
            self.assert_checksums(files)
            subprocess.run(args, check=True, capture_output=True, text=True, env=LEGACY_ENV)
            self.assertEqual(hashlib.sha256(archive.read_bytes()).hexdigest(), digest)

    def test_candidate_bundle_rejects_missing_or_inconsistent_identity(self):
        commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=ROOT, text=True).strip()
        with tempfile.TemporaryDirectory() as output:
            base = [str(SCRIPT), "--candidate-qualification", "123", "1", tree,
                    "0.8.0-alpha.9", commit, BACKEND, OBSERVER, output]
            for args in (base[:3] + ["bad"] + base[4:], base[:3] + ["f" * 40] + base[4:]):
                result = subprocess.run(args, capture_output=True, text=True, env=LEGACY_ENV)
                self.assertNotEqual(result.returncode, 0)

    def test_core_bundle_accepts_only_pinned_private_registry(self):
        image = "localhost:5443/private/backend@sha256:" + "c" * 64
        with tempfile.TemporaryDirectory() as output:
            subprocess.run([str(SCRIPT), "--core-only", VERSION, "1" * 40, image, output], check=True, capture_output=True, env=LEGACY_ENV)
            archive = Path(output) / f"rustshare-v{VERSION}-deployment-bundle.tar.gz"
            files = read_bundle(archive)
            self.assertEqual(files[PREFIX + "container-images.txt"].decode().splitlines(), [image])
            self.assertNotIn(PREFIX + "container-images.qualification.txt", files)
            instructions = files[PREFIX + "INSTALL-RELEASE.md"]
            self.assertIn(b"init --core-only --release", instructions)
            self.assertNotIn(b"init --with-chat", instructions)
            self.assertNotIn(b"export ELEMBRA_CHAT_OBSERVER_IMAGE", instructions)
            self.assert_checksums(files)
            for invalid in ["localhost:5443/private/backend:latest", "user:password@registry.example/backend@sha256:" + "a" * 64]:
                result = subprocess.run([str(SCRIPT), "--core-only", VERSION, "1" * 40, invalid, output], capture_output=True, env=LEGACY_ENV)
                self.assertNotEqual(result.returncode, 0)

    def test_public_core_bundle_separates_canonical_and_qualification_refs(self):
        staging = "localhost:5443/private/backend@sha256:" + "c" * 64
        public = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "c" * 64
        with tempfile.TemporaryDirectory() as output:
            subprocess.run(
                [str(SCRIPT), "--core-only", "--public-image", public, VERSION, "1" * 40, staging, output],
                check=True,
                capture_output=True,
                text=True,
            )
            files = read_bundle(Path(output) / f"rustshare-v{VERSION}-deployment-bundle.tar.gz")
            self.assertEqual(files[PREFIX + "container-images.txt"].decode().splitlines(), [public])
            self.assertEqual(files[PREFIX + "container-images.qualification.txt"].decode().splitlines(), [staging])
            manifest = files[PREFIX + "RELEASE-MANIFEST.env"].decode()
            self.assertIn(f"RUSTSHARE_BACKEND_IMAGE={public}", manifest)
            self.assertIn(f"RUSTSHARE_BACKEND_QUALIFICATION_IMAGE={staging}", manifest)
            self.assertIn(b"container-images.qualification.txt", files[PREFIX + "INSTALL-RELEASE.md"])
            self.assertIn(b"must not be used on a clean host", files[PREFIX + "INSTALL-RELEASE.md"])
            self.assertIn(b"init --core-only --release", files[PREFIX + "INSTALL-RELEASE.md"])
            self.assertNotIn(b"export ELEMBRA_CHAT_OBSERVER_IMAGE", files[PREFIX + "INSTALL-RELEASE.md"])
            self.assert_checksums(files)

    def test_public_chat_bundle_keeps_both_images(self):
        public = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "d" * 64
        observer = "ghcr.io/kubedoio/rustshare-chat-observer@sha256:" + "e" * 64
        with tempfile.TemporaryDirectory() as output:
            subprocess.run(
                [str(SCRIPT), VERSION, "1" * 40, public, observer, output],
                check=True,
                capture_output=True,
                text=True,
                env={**os.environ, "RUSTSHARE_PUBLIC_BACKEND_IMAGE": public},
            )
            files = read_bundle(Path(output) / f"rustshare-v{VERSION}-deployment-bundle.tar.gz")
            self.assertEqual(files[PREFIX + "container-images.txt"].decode().splitlines(), [public, observer])
            self.assertEqual(files[PREFIX + "container-images.qualification.txt"].decode().splitlines(), [public, observer])
            manifest = files[PREFIX + "RELEASE-MANIFEST.env"].decode()
            self.assertIn(f"RUSTSHARE_BACKEND_IMAGE={public}", manifest)
            self.assertIn(f"RUSTSHARE_BACKEND_QUALIFICATION_IMAGE={public}", manifest)
            self.assertIn(f"ELEMBRA_CHAT_OBSERVER_IMAGE={observer}", manifest)
            self.assertIn(b"export ELEMBRA_CHAT_OBSERVER_IMAGE", files[PREFIX + "INSTALL-RELEASE.md"])
            self.assertIn(b"init --with-chat --release", files[PREFIX + "INSTALL-RELEASE.md"])
            # Public and qualified references are identical here, so the
            # guidance must not describe them as staging-only.
            self.assertIn(b"same canonical references", files[PREFIX + "INSTALL-RELEASE.md"])
            self.assertNotIn(b"must not be used on a clean host", files[PREFIX + "INSTALL-RELEASE.md"])
            self.assert_checksums(files)

    def test_explicitly_empty_public_image_is_rejected(self):
        staging = "localhost:5443/private/backend@sha256:" + "c" * 64
        with tempfile.TemporaryDirectory() as output:
            for args in (["--public-image", ""], ["--public-image="]):
                result = subprocess.run(
                    [str(SCRIPT), "--core-only", *args, VERSION, "1" * 40, staging, output],
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(result.returncode, 0, args)
                self.assertIn("non-empty", result.stderr, args)

    def test_public_image_reference_is_validated(self):
        staging = "localhost:5443/private/backend@sha256:" + "c" * 64
        invalid_refs = [
            # Not the canonical public repository.
            staging,
            "ghcr.io/kubedoio/other-backend@sha256:" + "c" * 64,
            # Mutable tag rather than a digest.
            "ghcr.io/kubedoio/rustshare-backend:latest",
            # Different content digest than the qualified image.
            "ghcr.io/kubedoio/rustshare-backend@sha256:" + "d" * 64,
        ]
        with tempfile.TemporaryDirectory() as output:
            for public in invalid_refs:
                result = subprocess.run(
                    [str(SCRIPT), "--core-only", f"--public-image={public}", VERSION, "1" * 40, staging, output],
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(result.returncode, 0, public)
                self.assertIn("Public backend image", result.stderr, public)

    def test_public_image_flag_overrides_environment(self):
        staging = "localhost:5443/private/backend@sha256:" + "c" * 64
        env_ref = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "a" * 64
        flag_ref = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "c" * 64
        cases = [
            # Flag digest differs from the environment digest: the flag wins.
            (env_ref, flag_ref),
            # Same digest in both: still expect the flag value to be recorded.
            (flag_ref, flag_ref),
        ]
        with tempfile.TemporaryDirectory() as output:
            for env_value, flag_value in cases:
                with self.subTest(env=env_value, flag=flag_value):
                    subprocess.run(
                        [str(SCRIPT), "--core-only", "--public-image", flag_value, VERSION, "1" * 40, staging, output],
                        check=True,
                        capture_output=True,
                        text=True,
                        env={**os.environ, "RUSTSHARE_PUBLIC_BACKEND_IMAGE": env_value},
                    )
                    files = read_bundle(Path(output) / f"rustshare-v{VERSION}-deployment-bundle.tar.gz")
                    self.assertEqual(files[PREFIX + "container-images.txt"].decode().splitlines(), [flag_value])
                    self.assert_checksums(files)

    def test_rejects_unknown_option(self):
        staging = "localhost:5443/private/backend@sha256:" + "c" * 64
        with tempfile.TemporaryDirectory() as output:
            result = subprocess.run(
                [str(SCRIPT), "--bogus", "--core-only", VERSION, "1" * 40, staging, output],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 2)
            self.assertIn("Unknown option", result.stderr)

    def test_rejects_mutable_image_tags(self):
        with tempfile.TemporaryDirectory() as output:
            result = subprocess.run(
                [str(SCRIPT), VERSION, "1" * 40, "ghcr.io/kubedoio/rustshare-backend:alpha8", OBSERVER, output],
                capture_output=True,
                text=True,
                env=LEGACY_ENV,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("sha256 digest", result.stderr)


if __name__ == "__main__":
    unittest.main()
