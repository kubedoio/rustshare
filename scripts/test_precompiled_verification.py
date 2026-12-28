import hashlib
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


class PrecompiledVerificationTests(unittest.TestCase):
    def test_dockerfile_checks_selected_binary_before_copy_and_requires_hash(self):
        dockerfile = (ROOT / "docker/backend.Dockerfile").read_text()
        for name in ("RUSTSHARE_SERVER_SHA256_AMD64", "RUSTSHARE_SERVER_SHA256_ARM64"):
            self.assertIn(f"ARG {name}", dockerfile)
        verify = dockerfile.index("sha256sum --check --strict -")
        copy = dockerfile.index('cp "$binary" target/release/rustshare-server')
        self.assertLess(verify, copy)
        self.assertIn('test -n "$expected"', dockerfile)
        self.assertIn('sha256sum --check --strict - || exit 1', dockerfile)

    def test_checksum_mismatch_fails_closed(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            binary = Path(temp_dir) / "rustshare-server"
            binary.write_bytes(b"synthetic precompiled binary")
            good_hash = hashlib.sha256(binary.read_bytes()).hexdigest()

            def check(expected):
                return subprocess.run(
                    ["sha256sum", "--check", "--strict", "-"],
                    input=f"{expected}  {binary}\n",
                    text=True,
                    capture_output=True,
                    check=False,
                )

            self.assertEqual(check(good_hash).returncode, 0)
            self.assertNotEqual(check("0" * 64).returncode, 0)

    def test_release_verifies_attestation_before_build_and_passes_verified_hashes(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text()
        verify = workflow.index("- name: Verify precompiled binary provenance and checksums")
        build = workflow.index("- name: Build and push candidate")
        self.assertLess(verify, build)
        self.assertIn("gh attestation verify \"$binary\"", workflow[verify:build])
        verification = workflow[verify:build]
        self.assertIn("--source-digest \"$RELEASE_COMMIT\"", verification)
        self.assertIn("--source-ref \"$GITHUB_REF\"", verification)
        self.assertIn("@${GITHUB_REF}", verification)
        self.assertIn("RELEASE_COMMIT: ${{ needs.validate-tag.outputs.commit }}", verification)
        self.assertIn("id-token: write", workflow[workflow.index("  build-binaries:"):verify])
        self.assertIn("attestations: write", workflow[workflow.index("  build-binaries:"):verify])
        self.assertIn("if: needs.validate-tag.outputs.qualification_only == 'true'", verification)
        build_args = workflow[build : workflow.index("- name:", build + 4)]
        self.assertIn("RUSTSHARE_SERVER_SHA256_AMD64=${{ steps.verify_precompiled.outputs.sha256_amd64 }}", build_args)
        self.assertIn("RUSTSHARE_SERVER_SHA256_ARM64=${{ steps.verify_precompiled.outputs.sha256_arm64 }}", build_args)


if __name__ == "__main__":
    unittest.main()
