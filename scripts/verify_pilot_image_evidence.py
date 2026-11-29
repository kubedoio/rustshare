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
    source_root: Path,
    expected_source_sha: str,
    expected_source_tree_sha: str,
    expected_workflow_repository: str,
    expected_workflow_ref: str,
    expected_run_id: str,
    expected_run_attempt: int,
) -> dict[str, str]:
    metadata = read_env(artifact_dir / "tested-image.env")
    expected_fields = {
        "SOURCE_SHA",
        "SOURCE_TREE_SHA",
        "WORKFLOW_REPOSITORY",
        "WORKFLOW_REF",
        "WORKFLOW_PATH",
        "WORKFLOW_RUN_ID",
        "WORKFLOW_RUN_ATTEMPT",
        "IMAGE_VERSION",
        "IMAGE_REVISION",
        "IMAGE_ID",
        "ARCHIVE_ROOT_DIGEST",
        "ARCHIVE_MANIFEST_DIGEST",
        "ARCHIVE_CONFIG_DIGEST",
        "ARCHIVE_SHA256",
        "SBOM_SHA256",
        "TRIVY_ALL_SHA256",
        "TRIVY_POLICY_SHA256",
        "TRIVY_VERSION_SHA256",
        "SECURITY_EVIDENCE_SHA256",
        "FRONTEND_SBOM_SHA256",
        "FRONTEND_AUDIT_SHA256",
        "CARGO_DENY_SHA256",
        "CARGO_DENY_VERSION_SHA256",
        "BUILD_TOOLCHAIN_SHA256",
        "BUILDKIT_METADATA_SHA256",
        "ARCHIVE_IMAGE_IDENTITY_SHA256",
        "DOCKERFILE_SHA256",
        "FRONTEND_BUNDLE_SHA256",
        "FRONTEND_LOCK_SHA256",
        "RUST_LOCK_SHA256",
    }
    require(expected_fields <= metadata.keys(), "tested-image.env is missing required fields")
    require(metadata["SOURCE_SHA"] == expected_source_sha, "source SHA mismatch")
    require(metadata["SOURCE_TREE_SHA"] == expected_source_tree_sha, "source tree SHA mismatch")
    require(metadata["WORKFLOW_REPOSITORY"] == expected_workflow_repository, "workflow repository mismatch")
    require(metadata["WORKFLOW_REF"] == expected_workflow_ref, "workflow ref mismatch")
    require(metadata["WORKFLOW_PATH"] == ".github/workflows/pilot-release.yml", "workflow path mismatch")
    require(metadata["IMAGE_REVISION"] == expected_source_sha, "image revision mismatch")
    require(metadata["WORKFLOW_RUN_ID"] == expected_run_id, "workflow run ID mismatch")
    attempt = int(metadata["WORKFLOW_RUN_ATTEMPT"])
    require(attempt == expected_run_attempt, "workflow attempt mismatch")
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
        "FRONTEND_SBOM_SHA256": "frontend-production.spdx.json",
        "FRONTEND_AUDIT_SHA256": "frontend-production-audit.json",
        "CARGO_DENY_SHA256": "cargo-deny-policy.txt",
        "CARGO_DENY_VERSION_SHA256": "cargo-deny-version.txt",
        "BUILD_TOOLCHAIN_SHA256": "build-toolchain.env",
        "BUILDKIT_METADATA_SHA256": "buildkit-metadata.json",
        "ARCHIVE_IMAGE_IDENTITY_SHA256": "archive-image-identity.json",
        "FRONTEND_BUNDLE_SHA256": "frontend-production-bundle.tar",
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

    archive_identity = json.loads((artifact_dir / "archive-image-identity.json").read_text(encoding="utf-8"))
    require(archive_identity.get("ARCHIVE_SHA256") == metadata["ARCHIVE_SHA256"], "archive identity SHA mismatch")
    require(archive_identity.get("DOCKER_ENGINE_IMAGE_ID") == metadata["IMAGE_ID"], "Docker engine image identity mismatch")
    for field in ("ARCHIVE_ROOT_DIGEST", "ARCHIVE_MANIFEST_DIGEST", "ARCHIVE_CONFIG_DIGEST"):
        require(archive_identity.get(field) == metadata[field], f"{field} differs from archive identity")
    targets = archive_identity.get("ARCHIVE_TARGET_DIGESTS")
    require(isinstance(targets, list) and metadata["IMAGE_ID"] in targets, "Docker engine image ID is not bound to the archive graph")
    require(
        archive_identity.get("BUILDKIT_CONFIG_DIGEST_SOURCE") in ("buildkit-metadata", "archive-graph"),
        "BuildKit config digest evidence source is invalid",
    )
    direct_config_digest = archive_identity.get("BUILDKIT_CONFIG_DIGEST")
    if direct_config_digest:
        require(direct_config_digest == metadata["ARCHIVE_CONFIG_DIGEST"], "BuildKit and archive config digests differ")
        require(archive_identity.get("BUILDKIT_CONFIG_DIGEST_SOURCE") == "buildkit-metadata", "direct BuildKit config digest source mismatch")
    else:
        require(archive_identity.get("BUILDKIT_CONFIG_DIGEST_SOURCE") == "archive-graph", "missing BuildKit config digest is not graph-bound")
    require(archive_identity.get("BUILDKIT_IMAGE_DIGEST") in targets, "BuildKit image digest is not in the archive graph")
    buildkit = json.loads((artifact_dir / "buildkit-metadata.json").read_text(encoding="utf-8"))
    buildkit_config_digest = buildkit.get("containerimage.config.digest")
    if buildkit_config_digest is not None:
        require(buildkit_config_digest == metadata["ARCHIVE_CONFIG_DIGEST"], "BuildKit metadata config identity mismatch")
    else:
        require(archive_identity.get("BUILDKIT_CONFIG_DIGEST_SOURCE") == "archive-graph", "BuildKit config digest is missing without graph binding")
    require(buildkit.get("containerimage.digest") == archive_identity.get("BUILDKIT_IMAGE_DIGEST"), "BuildKit metadata image identity mismatch")
    require(archive_identity.get("DOCKER_IMAGE_ID_KIND") in ("index", "manifest", "config"), "Docker image ID kind is invalid")

    frontend_sbom = json.loads(
        (artifact_dir / "frontend-production.spdx.json").read_text(encoding="utf-8")
    )
    require(frontend_sbom.get("spdxVersion") == "SPDX-2.3", "frontend SBOM format is not SPDX 2.3")
    require(bool(frontend_sbom.get("packages")), "frontend production SBOM contains no packages")
    audit = json.loads(
        (artifact_dir / "frontend-production-audit.json").read_text(encoding="utf-8")
    )
    vulnerabilities = audit.get("metadata", {}).get("vulnerabilities", {})
    require(
        all(type(vulnerabilities.get(level)) is int for level in ("low", "moderate", "high", "critical")),
        "frontend production audit severity counts are missing",
    )
    require(
        vulnerabilities["high"] == 0 and vulnerabilities["critical"] == 0,
        "frontend production audit has a HIGH or CRITICAL finding",
    )
    cargo_policy = (artifact_dir / "cargo-deny-policy.txt").read_text(encoding="utf-8").lower()
    require(
        all(f"{check} ok" in cargo_policy for check in ("advisories", "bans", "licenses", "sources")),
        "Cargo Deny policy report does not show all policy checks passed",
    )
    cargo_deny_version = (artifact_dir / "cargo-deny-version.txt").read_text(encoding="utf-8")
    require(bool(cargo_deny_version.strip()), "Cargo Deny version is missing")
    toolchain = read_env(artifact_dir / "build-toolchain.env")
    required_toolchain_fields = {
        "NODE_BUILDER_IMAGE",
        "RUST_BUILDER_IMAGE",
        "RUNTIME_LIBRARIES_BASE_IMAGE",
        "RUNTIME_BASE_IMAGE",
        "NODE_VERSION",
        "NPM_VERSION",
        "RUSTC_VERSION",
        "CARGO_VERSION",
        "DOCKER_VERSION",
        "DOCKER_SERVER_VERSION",
        "BUILDX_VERSION",
        "DOCKERFILE_SHA256",
    }
    require(required_toolchain_fields <= toolchain.keys(), "build toolchain evidence is incomplete")
    image_fields = {
        "NODE_BUILDER_IMAGE",
        "RUST_BUILDER_IMAGE",
        "RUNTIME_LIBRARIES_BASE_IMAGE",
        "RUNTIME_BASE_IMAGE",
    }
    for field in image_fields:
        require(
            re.fullmatch(r"[^@\s]+@sha256:[0-9a-f]{64}", toolchain[field]) is not None,
            f"{field} is not an immutable image reference",
        )
    for field in required_toolchain_fields - image_fields - {"DOCKERFILE_SHA256"}:
        require(bool(toolchain[field].strip()), f"{field} is missing from build toolchain evidence")
    dockerfile_path = source_root / "docker/backend.Dockerfile"
    dockerfile = dockerfile_path.read_text(encoding="utf-8")
    require(re.fullmatch(r"[0-9a-f]{64}", metadata["DOCKERFILE_SHA256"]) is not None, "Dockerfile SHA-256 is invalid")
    require(sha256(dockerfile_path) == metadata["DOCKERFILE_SHA256"], "Dockerfile SHA-256 mismatch")
    require(toolchain["DOCKERFILE_SHA256"] == metadata["DOCKERFILE_SHA256"], "toolchain Dockerfile hash mismatch")
    require(
        re.search(r"(?m)^ARG NODE_BUILDER_IMAGE=", dockerfile) is not None
        and re.search(r"(?m)^FROM --platform=\$BUILDPLATFORM \$\{NODE_BUILDER_IMAGE\} AS frontend-builder$", dockerfile)
        is not None,
        "Dockerfile does not use the recorded Node builder image argument",
    )
    require(
        re.search(r"(?m)^ARG RUST_BUILDER_IMAGE=", dockerfile) is not None
        and re.search(r"(?m)^FROM \$\{RUST_BUILDER_IMAGE\} AS builder$", dockerfile) is not None,
        "Dockerfile does not use the recorded Rust builder image argument",
    )
    runtime_libraries_match = re.search(
        r"(?m)^FROM\s+(\S+)\s+AS\s+runtime-libraries\s*$", dockerfile
    )
    runtime_matches = re.findall(r"(?m)^FROM\s+(\S+)\s*$", dockerfile)
    require(runtime_libraries_match is not None, "runtime libraries base is missing from Dockerfile")
    require(
        toolchain["RUNTIME_LIBRARIES_BASE_IMAGE"] == runtime_libraries_match.group(1),
        "runtime libraries base image differs from source Dockerfile",
    )
    require(bool(runtime_matches), "runtime base is missing from Dockerfile")
    require(toolchain["RUNTIME_BASE_IMAGE"] == runtime_matches[-1], "runtime base image differs from source Dockerfile")
    for lock_name, field in (
        ("frontend/package-lock.json", "FRONTEND_LOCK_SHA256"),
        ("Cargo.lock", "RUST_LOCK_SHA256"),
    ):
        lock_path = source_root / lock_name
        require(lock_path.is_file(), f"source dependency lockfile is missing: {lock_name}")
        require(sha256(lock_path) == metadata[field], f"source lockfile SHA-256 mismatch: {lock_name}")

    for name in ("trivy-all-severities.json", "trivy-policy.json"):
        report = json.loads((artifact_dir / name).read_text(encoding="utf-8"))
        require(report.get("ArtifactType") == "container_image", f"invalid Trivy image report: {name}")
        require(report.get("Metadata", {}).get("ImageID") == metadata["ARCHIVE_CONFIG_DIGEST"], f"Trivy config digest mismatch: {name}")

    scanner_info = (artifact_dir / "trivy-version.txt").read_text(encoding="utf-8")
    require(re.search(r"(?m)^Version:\s+\S+", scanner_info) is not None, "Trivy version is missing")
    require(re.search(r"(?m)^Vulnerability DB:\s*$", scanner_info) is not None, "Trivy DB metadata is missing")
    security = read_env(artifact_dir / "security-evidence.env")
    require(security.get("DOCKER_ENGINE_IMAGE_ID") == metadata["IMAGE_ID"], "security evidence Docker engine ID mismatch")
    require(security.get("TRIVY_IMAGE_ID") == metadata["ARCHIVE_CONFIG_DIGEST"], "security evidence Trivy config digest mismatch")
    require(security.get("ARCHIVE_ROOT_DIGEST") == metadata["ARCHIVE_ROOT_DIGEST"], "security evidence archive root mismatch")
    require(security.get("ARCHIVE_MANIFEST_DIGEST") == metadata["ARCHIVE_MANIFEST_DIGEST"], "security evidence archive manifest mismatch")
    require(security.get("ARCHIVE_CONFIG_DIGEST") == metadata["ARCHIVE_CONFIG_DIGEST"], "security evidence archive config mismatch")
    require(security.get("SCAN_ARCHIVE_SHA256") == metadata["ARCHIVE_SHA256"], "security evidence archive SHA mismatch")
    require(security.get("POLICY_STATUS") == "passed", "security policy did not pass")
    require(security.get("POLICY_SEVERITIES") == "CRITICAL,HIGH", "security policy threshold mismatch")
    require(security.get("TRIVY_SECRET_FINDING_COUNT") == "0", "embedded secret findings block qualification")
    require(security.get("SBOM_SOURCE_ARCHIVE") == "rustshare-backend-pilot.tar", "SBOM source archive mismatch")
    require(security.get("SBOM_SOURCE_ARCHIVE_SHA256") == metadata["ARCHIVE_SHA256"], "SBOM source archive SHA mismatch")
    require(security.get("FRONTEND_LOCK_SHA256") == metadata["FRONTEND_LOCK_SHA256"], "frontend lockfile identity mismatch")
    require(security.get("RUST_LOCK_SHA256") == metadata["RUST_LOCK_SHA256"], "Rust lockfile identity mismatch")
    require(security.get("FRONTEND_BUNDLE_SHA256") == metadata["FRONTEND_BUNDLE_SHA256"], "frontend bundle identity mismatch")
    require(
        security.get("FRONTEND_SBOM_SOURCE") == "frontend/package-lock.json",
        "frontend SBOM source mismatch",
    )
    require(security.get("FRONTEND_SBOM_TOOL") == "syft", "frontend SBOM tool mismatch")
    require(security.get("FRONTEND_SBOM_TOOL_VERSION") == "1.40.0", "frontend SBOM tool version mismatch")
    require(security.get("FRONTEND_AUDIT_STATUS") == "passed", "frontend production audit policy did not pass")
    require(security.get("CARGO_DENY_STATUS") == "passed", "Cargo Deny advisories check did not pass")
    require(security.get("FRONTEND_SBOM_SHA256") == metadata["FRONTEND_SBOM_SHA256"], "frontend SBOM identity mismatch")
    require(security.get("FRONTEND_AUDIT_SHA256") == metadata["FRONTEND_AUDIT_SHA256"], "frontend audit identity mismatch")
    frontend_sbom = json.loads((artifact_dir / "frontend-production.spdx.json").read_text(encoding="utf-8"))
    frontend_packages = frontend_sbom.get("packages", [])
    require(frontend_sbom.get("spdxVersion") == "SPDX-2.3", "frontend SBOM is not SPDX-2.3")
    require(
        any(package.get("name") == "react" for package in frontend_packages),
        "frontend SBOM lacks production packages",
    )
    require(
        not any(package.get("name") == "vitest" for package in frontend_packages),
        "frontend SBOM includes development dependencies",
    )
    require(security.get("CARGO_DENY_SHA256") == metadata["CARGO_DENY_SHA256"], "Cargo Deny report identity mismatch")
    require(security.get("BUILD_TOOLCHAIN_SHA256") == metadata["BUILD_TOOLCHAIN_SHA256"], "build toolchain evidence identity mismatch")
    for severity in ("low", "moderate", "high", "critical"):
        require(
            security.get(f"FRONTEND_AUDIT_{severity.upper()}_COUNT") == str(vulnerabilities[severity]),
            f"frontend {severity} audit count mismatch",
        )
    require(security.get("FRONTEND_AUDIT_SEVERITY_THRESHOLD") == "high", "frontend audit blocking threshold mismatch")
    require(
        security.get("CARGO_DENY_VERSION") == cargo_deny_version.strip(),
        "Cargo Deny version identity mismatch",
    )
    return metadata


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifact-dir", required=True, type=Path)
    parser.add_argument("--source-root", required=True, type=Path)
    parser.add_argument("--expected-source-sha", required=True)
    parser.add_argument("--expected-source-tree-sha", required=True)
    parser.add_argument("--expected-workflow-repository", required=True)
    parser.add_argument("--expected-workflow-ref", required=True)
    parser.add_argument("--expected-run-id", required=True)
    parser.add_argument("--expected-run-attempt", required=True, type=int)
    args = parser.parse_args()
    try:
        metadata = verify(
            args.artifact_dir,
            args.source_root,
            args.expected_source_sha,
            args.expected_source_tree_sha,
            args.expected_workflow_repository,
            args.expected_workflow_ref,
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
