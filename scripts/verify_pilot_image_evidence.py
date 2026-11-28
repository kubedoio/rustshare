#!/usr/bin/env python3
"""Verify hashes and identity recorded for a non-publishing pilot image artifact."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path


class EvidenceError(ValueError):
    pass


def read_env(path: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        key, separator, value = line.partition("=")
        if not separator or not key or key in values:
            raise EvidenceError(f"invalid or duplicate field in {path.name}")
        values[key] = value
    return values


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def require(condition: bool, message: str) -> None:
    if not condition:
        raise EvidenceError(message)


def verify(
    artifact_dir: Path,
    expected_source_sha: str,
    expected_source_tree_sha: str,
    expected_run_id: str,
    expected_run_attempt: int,
) -> dict[str, str]:
    metadata = read_env(artifact_dir / "tested-image.env")
    expected_fields = {
        "SOURCE_SHA",
        "SOURCE_TREE_SHA",
        "WORKFLOW_RUN_ID",
        "WORKFLOW_RUN_ATTEMPT",
        "IMAGE_VERSION",
        "IMAGE_REVISION",
        "IMAGE_ID",
        "ARCHIVE_SHA256",
        "SBOM_SHA256",
        "TRIVY_ALL_SHA256",
        "TRIVY_POLICY_SHA256",
        "TRIVY_VERSION_SHA256",
        "SECURITY_EVIDENCE_SHA256",
    }
    require(expected_fields <= metadata.keys(), "tested-image.env is missing required fields")
    require(metadata["SOURCE_SHA"] == expected_source_sha, "source SHA mismatch")
    require(metadata["SOURCE_TREE_SHA"] == expected_source_tree_sha, "source tree SHA mismatch")
    require(metadata["IMAGE_REVISION"] == expected_source_sha, "image revision mismatch")
    require(metadata["WORKFLOW_RUN_ID"] == expected_run_id, "workflow run ID mismatch")
    attempt = int(metadata["WORKFLOW_RUN_ATTEMPT"])
    require(1 <= attempt <= expected_run_attempt, "workflow attempt is invalid or from the future")
    require(
        re.fullmatch(r"[0-9a-f]{40}", metadata["SOURCE_TREE_SHA"]) is not None,
        "source tree SHA is invalid",
    )
    require(
        metadata["IMAGE_VERSION"] == f"pilot-{expected_source_sha[:12]}",
        "image version mismatch",
    )
    require(
        re.fullmatch(r"sha256:[0-9a-f]{64}", metadata["IMAGE_ID"]) is not None,
        "image ID is invalid",
    )

    files = {
        "ARCHIVE_SHA256": "rustshare-backend-pilot.tar",
        "SBOM_SHA256": "pilot-image.spdx.json",
        "TRIVY_ALL_SHA256": "trivy-all-severities.json",
        "TRIVY_POLICY_SHA256": "trivy-policy.json",
        "TRIVY_VERSION_SHA256": "trivy-version.txt",
        "SECURITY_EVIDENCE_SHA256": "security-evidence.env",
    }
    for field, name in files.items():
        path = artifact_dir / name
        expected = metadata[field]
        require(re.fullmatch(r"[0-9a-f]{64}", expected) is not None, f"{field} is invalid")
        require(path.is_file(), f"required evidence file is missing: {name}")
        require(sha256(path) == expected, f"SHA-256 mismatch: {name}")

    sbom = json.loads((artifact_dir / "pilot-image.spdx.json").read_text(encoding="utf-8"))
    require(sbom.get("spdxVersion") == "SPDX-2.3", "SBOM format is not SPDX 2.3")
    require(bool(sbom.get("documentNamespace")), "SBOM document namespace is missing")
    require(bool(sbom.get("packages")), "SBOM contains no packages")

    for name in ("trivy-all-severities.json", "trivy-policy.json"):
        report = json.loads((artifact_dir / name).read_text(encoding="utf-8"))
        require(report.get("ArtifactType") == "container_image", f"invalid Trivy image report: {name}")
        require(report.get("Metadata", {}).get("ImageID") == metadata["IMAGE_ID"], f"Trivy image ID mismatch: {name}")

    scanner_info = (artifact_dir / "trivy-version.txt").read_text(encoding="utf-8")
    require(re.search(r"(?m)^Version:\s+\S+", scanner_info) is not None, "Trivy version is missing")
    require(re.search(r"(?m)^Vulnerability DB:\s*$", scanner_info) is not None, "Trivy DB metadata is missing")
    security = read_env(artifact_dir / "security-evidence.env")
    require(security.get("SCAN_IMAGE_ID") == metadata["IMAGE_ID"], "security evidence image ID mismatch")
    require(security.get("SCAN_ARCHIVE_SHA256") == metadata["ARCHIVE_SHA256"], "security evidence archive SHA mismatch")
    require(security.get("POLICY_STATUS") == "passed", "security policy did not pass")
    require(security.get("POLICY_SEVERITIES") == "CRITICAL,HIGH", "security policy threshold mismatch")
    return metadata


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifact-dir", required=True, type=Path)
    parser.add_argument("--expected-source-sha", required=True)
    parser.add_argument("--expected-source-tree-sha", required=True)
    parser.add_argument("--expected-run-id", required=True)
    parser.add_argument("--expected-run-attempt", required=True, type=int)
    args = parser.parse_args()
    try:
        metadata = verify(
            args.artifact_dir,
            args.expected_source_sha,
            args.expected_source_tree_sha,
            args.expected_run_id,
            args.expected_run_attempt,
        )
    except Exception as error:
        print(f"Pilot image evidence verification failed: {error}", file=sys.stderr)
        return 1
    print(
        "Pilot image evidence verified: "
        f"{metadata['IMAGE_ID']} archive sha256:{metadata['ARCHIVE_SHA256']} "
        f"source {metadata['SOURCE_SHA']} run {metadata['WORKFLOW_RUN_ID']} "
        f"attempt {metadata['WORKFLOW_RUN_ATTEMPT']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
