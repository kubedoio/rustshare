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


if __name__ == "__main__":
    unittest.main()
