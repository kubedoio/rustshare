import argparse
import tempfile
import unittest
from pathlib import Path

from release_asset_manifest import build, verify, REQUIRED_ASSETS


class ReleaseAssetManifestTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.version = "0.9.0-alpha.1"
        self.commit = "a" * 40
        self.tree = "b" * 40
        self.backend = "sha256:" + "1" * 64
        self.observer = "sha256:" + "2" * 64
        names = REQUIRED_ASSETS | {f"rustshare-v{self.version}-deployment-bundle.tar.gz",
                                  f"rustshare-v{self.version}-deployment-bundle.tar.gz.sha256"}
        for name in names:
            path = self.root / name
            path.write_text("backend image inventory\nobserver image inventory\n" if name == "container-images.txt" else name)
        (self.root / "container-images.txt").write_text(
            f"ghcr.io/kubedoio/rustshare-backend@{self.backend}\n"
            f"ghcr.io/kubedoio/rustshare-chat-observer@{self.observer}\n")
        self.paths = sorted(self.root.iterdir())
        self.args = argparse.Namespace(version=self.version, source_commit=self.commit, source_tree=self.tree,
            run_id="123", attempt="2", backend_digest=self.backend, observer_digest=self.observer,
            repository="kubedoio/rustshare", publication_run_id="456", publication_attempt="3",
            asset=[str(p) for p in self.paths])

    def test_complete_inventory_and_provenance(self):
        manifest = build(self.args)
        verify(manifest, self.args.asset, self.version, self.commit, self.tree, "123", "2", self.backend, self.observer)
        self.assertEqual(manifest["qualification"], {"run_id": 123, "attempt": 2})
        self.assertIn("/runs/456/attempts/3", manifest["provenance"]["publication_run"])

    def test_missing_and_additional_assets_fail(self):
        self.args.asset.pop()
        with self.assertRaises(ValueError):
            build(self.args)
        self.args.asset.append(str(self.root / "extra.txt"))
        (self.root / "extra.txt").write_text("extra")
        with self.assertRaises(ValueError):
            build(self.args)

    def test_altered_asset_fails_verification(self):
        manifest = build(self.args)
        Path(self.args.asset[0]).write_text("tampered")
        with self.assertRaises(ValueError):
            verify(manifest, self.args.asset, self.version, self.commit, self.tree, "123", "2", self.backend, self.observer)

    def test_mismatched_source_or_image_digest_fails(self):
        manifest = build(self.args)
        with self.assertRaises(ValueError):
            verify(manifest, self.args.asset, self.version, "c" * 40, self.tree, "123", "2", self.backend, self.observer)
        with self.assertRaises(ValueError):
            verify(manifest, self.args.asset, self.version, self.commit, self.tree, "123", "2", "sha256:" + "3" * 64, self.observer)

    def test_requested_version_and_qualification_attempt_must_match(self):
        manifest = build(self.args)
        with self.assertRaisesRegex(ValueError, "version"):
            verify(manifest, self.args.asset, "0.9.0-alpha.2", self.commit, self.tree, "123", "2", self.backend, self.observer)
        with self.assertRaisesRegex(ValueError, "attempt"):
            verify(manifest, self.args.asset, self.version, self.commit, self.tree, "123", "3", self.backend, self.observer)

    def test_bad_image_inventory_digest_fails(self):
        (self.root / "container-images.txt").write_text("ghcr.io/kubedoio/rustshare-backend@sha256:" + "4" * 64)
        with self.assertRaisesRegex(ValueError, "inventory"):
            build(self.args)


if __name__ == "__main__":
    unittest.main()
