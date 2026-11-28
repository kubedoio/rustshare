#!/usr/bin/env python3
"""Negative tests for the pilot archive and security-evidence verifier."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from verify_pilot_image_evidence import EvidenceError, sha256, verify  # noqa: E402


SOURCE_SHA = "a" * 40
SOURCE_TREE_SHA = "b" * 40
RUN_ID = "12345"
RUN_ATTEMPT = 2
IMAGE_ID = "sha256:" + "c" * 64


def write_env(path: Path, values: dict[str, str]) -> None:
    path.write_text("".join(f"{key}={value}\n" for key, value in values.items()), encoding="utf-8")


class PilotImageEvidenceTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.directory = Path(self.temp.name)
        (self.directory / "rustshare-backend-pilot.tar").write_bytes(b"same tested image archive")
        (self.directory / "pilot-image.spdx.json").write_text(
            json.dumps(
                {
                    "spdxVersion": "SPDX-2.3",
                    "documentNamespace": "urn:uuid:test",
                    "packages": [{"name": "rustshare-backend"}],
                }
            ),
            encoding="utf-8",
        )
        report = {"ArtifactType": "container_image", "Metadata": {"ImageID": IMAGE_ID}}
        for name in ("trivy-all-severities.json", "trivy-policy.json"):
            (self.directory / name).write_text(json.dumps(report), encoding="utf-8")
        (self.directory / "trivy-version.txt").write_text(
            "Version: 0.75.0\nVulnerability DB:\n  Version: 2\n  UpdatedAt: today\n",
            encoding="utf-8",
        )
        security = {
            "SCAN_IMAGE_ID": IMAGE_ID,
            "SCAN_ARCHIVE_SHA256": sha256(self.directory / "rustshare-backend-pilot.tar"),
            "POLICY_STATUS": "passed",
            "POLICY_SEVERITIES": "CRITICAL,HIGH",
        }
        write_env(self.directory / "security-evidence.env", security)
        self.manifest = {
            "SOURCE_SHA": SOURCE_SHA,
            "SOURCE_TREE_SHA": SOURCE_TREE_SHA,
            "WORKFLOW_RUN_ID": RUN_ID,
            "WORKFLOW_RUN_ATTEMPT": str(RUN_ATTEMPT),
            "IMAGE_VERSION": f"pilot-{SOURCE_SHA[:12]}",
            "IMAGE_REVISION": SOURCE_SHA,
            "IMAGE_ID": IMAGE_ID,
        }
        self.manifest.update(
            {
                "ARCHIVE_SHA256": sha256(self.directory / "rustshare-backend-pilot.tar"),
                "SBOM_SHA256": sha256(self.directory / "pilot-image.spdx.json"),
                "TRIVY_ALL_SHA256": sha256(self.directory / "trivy-all-severities.json"),
                "TRIVY_POLICY_SHA256": sha256(self.directory / "trivy-policy.json"),
                "TRIVY_VERSION_SHA256": sha256(self.directory / "trivy-version.txt"),
                "SECURITY_EVIDENCE_SHA256": sha256(self.directory / "security-evidence.env"),
            }
        )
        write_env(self.directory / "tested-image.env", self.manifest)

    def tearDown(self) -> None:
        self.temp.cleanup()

    def refresh_manifest(self) -> None:
        for field, name in {
            "ARCHIVE_SHA256": "rustshare-backend-pilot.tar",
            "SBOM_SHA256": "pilot-image.spdx.json",
            "TRIVY_ALL_SHA256": "trivy-all-severities.json",
            "TRIVY_POLICY_SHA256": "trivy-policy.json",
            "TRIVY_VERSION_SHA256": "trivy-version.txt",
            "SECURITY_EVIDENCE_SHA256": "security-evidence.env",
        }.items():
            if (self.directory / name).is_file():
                self.manifest[field] = sha256(self.directory / name)
        write_env(self.directory / "tested-image.env", self.manifest)

    def test_accepts_bound_image_archive_and_security_reports(self) -> None:
        self.assertEqual(
            verify(
                self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT + 1
            )["IMAGE_ID"],
            IMAGE_ID,
        )

    def test_rejects_archive_substitution(self) -> None:
        (self.directory / "rustshare-backend-pilot.tar").write_bytes(b"different image")
        with self.assertRaisesRegex(EvidenceError, "SHA-256 mismatch: rustshare-backend-pilot.tar"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_substituted_sbom(self) -> None:
        (self.directory / "pilot-image.spdx.json").write_text("{}", encoding="utf-8")
        with self.assertRaisesRegex(EvidenceError, "SHA-256 mismatch: pilot-image.spdx.json"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_scan_for_another_image(self) -> None:
        other = {"ArtifactType": "container_image", "Metadata": {"ImageID": "sha256:" + "d" * 64}}
        path = self.directory / "trivy-all-severities.json"
        path.write_text(json.dumps(other), encoding="utf-8")
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "Trivy image ID mismatch"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_wrong_source_or_workflow_run(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "source SHA mismatch"):
            verify(self.directory, "e" * 40, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)
        with self.assertRaisesRegex(EvidenceError, "workflow run ID mismatch"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, "54321", RUN_ATTEMPT)

    def test_rejects_future_producer_attempt(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "future"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT - 1)

    def test_rejects_wrong_source_tree(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "source tree SHA mismatch"):
            verify(self.directory, SOURCE_SHA, "f" * 40, RUN_ID, RUN_ATTEMPT)

    def test_rejects_missing_sbom_or_scan(self) -> None:
        (self.directory / "pilot-image.spdx.json").unlink()
        with self.assertRaisesRegex(EvidenceError, "required evidence file is missing: pilot-image.spdx.json"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_missing_policy_scan(self) -> None:
        (self.directory / "trivy-policy.json").unlink()
        with self.assertRaisesRegex(EvidenceError, "required evidence file is missing: trivy-policy.json"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_failed_policy_evidence(self) -> None:
        write_env(
            self.directory / "security-evidence.env",
            {
                "SCAN_IMAGE_ID": IMAGE_ID,
                "SCAN_ARCHIVE_SHA256": self.manifest["ARCHIVE_SHA256"],
                "POLICY_STATUS": "failed",
                "POLICY_SEVERITIES": "CRITICAL,HIGH",
            },
        )
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "security policy did not pass"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_image_config_id_substitution(self) -> None:
        self.manifest["IMAGE_ID"] = "sha256:" + "d" * 64
        write_env(self.directory / "tested-image.env", self.manifest)
        with self.assertRaisesRegex(EvidenceError, "Trivy image ID mismatch"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_archive_digest_mismatch(self) -> None:
        self.manifest["ARCHIVE_SHA256"] = "0" * 64
        write_env(self.directory / "tested-image.env", self.manifest)
        with self.assertRaisesRegex(EvidenceError, "SHA-256 mismatch: rustshare-backend-pilot.tar"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)

    def test_rejects_missing_producer_attempt(self) -> None:
        self.manifest.pop("WORKFLOW_RUN_ATTEMPT")
        write_env(self.directory / "tested-image.env", self.manifest)
        with self.assertRaisesRegex(EvidenceError, "missing required fields"):
            verify(self.directory, SOURCE_SHA, SOURCE_TREE_SHA, RUN_ID, RUN_ATTEMPT)


if __name__ == "__main__":
    unittest.main()
