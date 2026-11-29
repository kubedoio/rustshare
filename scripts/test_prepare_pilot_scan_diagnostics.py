#!/usr/bin/env python3
"""Ensure failure diagnostics never include image bytes or secret findings."""

import json
import tempfile
import unittest
from pathlib import Path

from prepare_pilot_scan_diagnostics import stage


class ScanDiagnosticTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.source = self.root / "source"
        self.output = self.root / "diagnostic"
        self.source.mkdir()
        (self.source / "rustshare-backend-pilot.tar").write_bytes(b"must never copy")
        (self.source / "pilot-image.spdx.json").write_text("{}", encoding="utf-8")

    def tearDown(self):
        self.temp.cleanup()

    def write_report(self, results):
        (self.source / "trivy-all-severities.json").write_text(
            json.dumps({"ArtifactType": "container_image", "Results": results}), encoding="utf-8"
        )

    def test_clean_scan_stages_whitelisted_reports_without_image(self):
        self.write_report([{"Secrets": []}])
        self.assertTrue(stage(self.source, self.output, "a" * 40, "123", "1", "b" * 64,
                              "failure", "failure", "skipped"))
        self.assertEqual({path.name for path in self.output.iterdir()},
                         {"trivy-all-severities.json", "pilot-image.spdx.json", "diagnostic.env"})
        self.assertFalse((self.output / "rustshare-backend-pilot.tar").exists())
        self.assertIn("IMAGE_ARCHIVE_INCLUDED=false", (self.output / "diagnostic.env").read_text())

    def test_possible_secret_or_invalid_report_is_withheld(self):
        self.write_report([{"Secrets": [{"Match": "secret text"}]}])
        self.assertFalse(stage(self.source, self.output, "a" * 40, "123", "1", "b" * 64,
                               "failure", "failure", "skipped"))
        self.write_report([])
        (self.source / "trivy-all-severities.json").write_text("not json", encoding="utf-8")
        self.assertFalse(stage(self.source, self.output, "a" * 40, "123", "1", "b" * 64,
                               "failure", "failure", "skipped"))

    def test_identity_failure_stages_inspect_metadata_without_archive_or_scan(self):
        (self.source / "buildkit-metadata.json").write_text(
            json.dumps({
                "containerimage.config.digest": "invalid",
                "containerimage.digest": "sha256:" + "a" * 64,
                "containerimage.descriptor": {
                    "digest": "sha256:" + "a" * 64,
                    "mediaType": "application/vnd.oci.image.index.v1+json",
                    "size": 44,
                    "annotations": {"config.digest": "sha256:" + "c" * 64, "unsafe": "omit-me"},
                },
                "buildx.build.provenance": {"materials": [{"uri": "secret-provenance"}]},
            }),
            encoding="utf-8",
        )
        (self.source / "pilot-identity.env").write_text("SOURCE_SHA=" + "b" * 40 + "\n", encoding="utf-8")
        inspect = self.root / "inspect.json"
        inspect.write_text(json.dumps([{
            "Id": "sha256:" + "c" * 64,
            "Os": "linux",
            "Architecture": "amd64",
            "RootFS": {"Type": "layers", "Layers": ["sha256:" + "d" * 64]},
            "Config": {"Env": ["PASSWORD=secret-env"], "Labels": {"credential": "omit-me"}},
        }]), encoding="utf-8")
        self.assertTrue(stage(self.source, self.output, "b" * 40, "123", "2", "d" * 64,
                              "failure", "skipped", "skipped", inspect))
        self.assertEqual({path.name for path in self.output.iterdir()},
                         {"buildkit-metadata.json", "pilot-identity.env", "docker-inspect.json",
                          "pilot-image.spdx.json", "diagnostic.env"})
        self.assertFalse((self.output / "rustshare-backend-pilot.tar").exists())
        metadata = json.loads((self.output / "buildkit-metadata.json").read_text(encoding="utf-8"))
        inspect_data = json.loads((self.output / "docker-inspect.json").read_text(encoding="utf-8"))[0]
        self.assertEqual(set(metadata), {
            "containerimage.config.digest", "containerimage.digest", "containerimage.descriptor",
        })
        self.assertNotIn("buildx.build.provenance", metadata)
        self.assertNotIn("Config", inspect_data)
        self.assertNotIn("secret-env", (self.output / "docker-inspect.json").read_text(encoding="utf-8"))

if __name__ == "__main__":
    unittest.main()
