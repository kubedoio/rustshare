#!/usr/bin/env python3
"""Negative tests for the pilot archive and security-evidence verifier."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from verify_pilot_attestation import AttestationError, verify_attestation  # noqa: E402
from verify_pilot_image_evidence import EvidenceError, sha256, verify  # noqa: E402


SOURCE_SHA = "a" * 40
SOURCE_TREE_SHA = "b" * 40
RUN_ID = "12345"
RUN_ATTEMPT = 2
IMAGE_ID = "sha256:" + "c" * 64
ROOT_ID = "sha256:" + "d" * 64
MANIFEST_ID = "sha256:" + "e" * 64
REPOSITORY = "kubedoio/rustshare"
WORKFLOW_REF = f"{REPOSITORY}/.github/workflows/pilot-release.yml@refs/heads/main"


def write_env(path: Path, values: dict[str, str]) -> None:
    path.write_text("".join(f"{key}={value}\n" for key, value in values.items()), encoding="utf-8")


class PilotImageEvidenceTests(unittest.TestCase):
    def test_frontend_audit_uses_lockfile_without_install_tree_peer_validation(self) -> None:
        workflow = Path(__file__).parents[1] / ".github/workflows/pilot-release.yml"
        self.assertIn("npm audit --package-lock-only --omit=dev", workflow.read_text(encoding="utf-8"))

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
        (self.directory / "frontend-production-bundle.tar").write_bytes(b"exact frontend build from image")
        (self.directory / "frontend-production.spdx.json").write_text(
            json.dumps(
                {
                    "spdxVersion": "SPDX-2.3",
                    "packages": [{"name": "react", "versionInfo": "19.3.1"}],
                }
            ),
            encoding="utf-8",
        )
        (self.directory / "frontend-production-audit.json").write_text(
            json.dumps({"metadata": {"vulnerabilities": {"low": 1, "moderate": 0, "high": 0, "critical": 0}}}),
            encoding="utf-8",
        )
        (self.directory / "cargo-deny-policy.txt").write_text(
            "advisories ok\nbans ok\nlicenses ok\nsources ok\n", encoding="utf-8"
        )
        (self.directory / "cargo-deny-version.txt").write_text("cargo-deny 0.18.4\n", encoding="utf-8")
        runtime_lib = "gcr.io/distroless/cc-debian13:nonroot@sha256:" + "e" * 64
        runtime = "gcr.io/distroless/base-nossl-debian13:nonroot@sha256:" + "f" * 64
        dockerfile = (
            "ARG NODE_BUILDER_IMAGE=node:26-bookworm-slim\n"
            "ARG RUST_BUILDER_IMAGE=rust:1.97.1-bookworm\n"
            "FROM --platform=$BUILDPLATFORM ${NODE_BUILDER_IMAGE} AS frontend-builder\n"
            "FROM ${RUST_BUILDER_IMAGE} AS builder\n"
            f"FROM {runtime_lib} AS runtime-libraries\n"
            f"FROM {runtime}\n"
        )
        (self.directory / "docker/backend.Dockerfile").parent.mkdir(parents=True)
        (self.directory / "docker/backend.Dockerfile").write_text(dockerfile, encoding="utf-8")
        toolchain = {
            "NODE_BUILDER_IMAGE": "node:26-bookworm-slim@sha256:" + "a" * 64,
            "RUST_BUILDER_IMAGE": "rust:1.97.1-bookworm@sha256:" + "b" * 64,
            "RUNTIME_LIBRARIES_BASE_IMAGE": runtime_lib,
            "RUNTIME_BASE_IMAGE": runtime,
            "NODE_VERSION": "v26.0.0",
            "NPM_VERSION": "11.0.0",
            "RUSTC_VERSION": "rustc 1.97.1",
            "CARGO_VERSION": "cargo 1.97.1",
            "DOCKER_VERSION": "28.0.0",
            "DOCKER_SERVER_VERSION": "28.0.0",
            "BUILDX_VERSION": "v0.22.0",
            "DOCKERFILE_SHA256": sha256(self.directory / "docker/backend.Dockerfile"),
        }
        write_env(self.directory / "build-toolchain.env", toolchain)
        (self.directory / "frontend/package-lock.json").parent.mkdir(parents=True)
        (self.directory / "frontend/package-lock.json").write_text("{}\n", encoding="utf-8")
        (self.directory / "Cargo.lock").write_text("version = 4\n", encoding="utf-8")
        (self.directory / "trivy-version.txt").write_text(
            "Version: 0.75.0\nVulnerability DB:\n  Version: 2\n  UpdatedAt: today\n",
            encoding="utf-8",
        )
        buildkit = {"containerimage.config.digest": IMAGE_ID, "containerimage.digest": ROOT_ID}
        (self.directory / "buildkit-metadata.json").write_text(json.dumps(buildkit), encoding="utf-8")
        archive_identity = {
            "ARCHIVE_SHA256": sha256(self.directory / "rustshare-backend-pilot.tar"),
            "ARCHIVE_FORMAT": "oci-index",
            "ARCHIVE_ROOT_DIGEST": ROOT_ID,
            "ARCHIVE_TOP_LEVEL_TARGET_DIGEST": ROOT_ID,
            "ARCHIVE_MANIFEST_DIGEST": MANIFEST_ID,
            "ARCHIVE_CONFIG_DIGEST": IMAGE_ID,
            "ARCHIVE_TARGET_DIGESTS": [ROOT_ID, MANIFEST_ID, IMAGE_ID],
            "DOCKER_ENGINE_IMAGE_ID": IMAGE_ID,
            "DOCKER_IMAGE_ID_KIND": "index",
            "BUILDKIT_CONFIG_DIGEST": IMAGE_ID,
            "BUILDKIT_CONFIG_DIGEST_SOURCE": "buildkit-metadata",
            "BUILDKIT_IMAGE_DIGEST": ROOT_ID,
        }
        (self.directory / "archive-image-identity.json").write_text(json.dumps(archive_identity), encoding="utf-8")
        security = {
            "DOCKER_ENGINE_IMAGE_ID": IMAGE_ID,
            "TRIVY_IMAGE_ID": IMAGE_ID,
            "ARCHIVE_ROOT_DIGEST": ROOT_ID,
            "ARCHIVE_MANIFEST_DIGEST": MANIFEST_ID,
            "ARCHIVE_CONFIG_DIGEST": IMAGE_ID,
            "SCAN_ARCHIVE_SHA256": sha256(self.directory / "rustshare-backend-pilot.tar"),
            "POLICY_STATUS": "passed",
            "POLICY_SEVERITIES": "CRITICAL,HIGH",
            "SBOM_SOURCE_ARCHIVE": "rustshare-backend-pilot.tar",
            "SBOM_SOURCE_ARCHIVE_SHA256": sha256(self.directory / "rustshare-backend-pilot.tar"),
            "FRONTEND_LOCK_SHA256": sha256(self.directory / "frontend/package-lock.json"),
            "RUST_LOCK_SHA256": sha256(self.directory / "Cargo.lock"),
            "FRONTEND_BUNDLE_SHA256": sha256(self.directory / "frontend-production-bundle.tar"),
            "FRONTEND_SBOM_SOURCE": "frontend/package-lock.json",
            "FRONTEND_SBOM_TOOL": "syft",
            "FRONTEND_SBOM_TOOL_VERSION": "1.40.0",
            "FRONTEND_AUDIT_STATUS": "passed",
            "CARGO_DENY_STATUS": "passed",
            "TRIVY_SECRET_FINDING_COUNT": "0",
            "FRONTEND_AUDIT_SEVERITY_THRESHOLD": "high",
            "FRONTEND_AUDIT_LOW_COUNT": "1",
            "FRONTEND_AUDIT_MODERATE_COUNT": "0",
            "FRONTEND_AUDIT_HIGH_COUNT": "0",
            "FRONTEND_AUDIT_CRITICAL_COUNT": "0",
            "CARGO_DENY_VERSION": "cargo-deny 0.18.4",
            "BUILD_TOOLCHAIN_SHA256": sha256(self.directory / "build-toolchain.env"),
            "FRONTEND_SBOM_SHA256": sha256(self.directory / "frontend-production.spdx.json"),
            "FRONTEND_AUDIT_SHA256": sha256(self.directory / "frontend-production-audit.json"),
            "CARGO_DENY_SHA256": sha256(self.directory / "cargo-deny-policy.txt"),
        }
        write_env(self.directory / "security-evidence.env", security)
        self.manifest = {
            "SOURCE_SHA": SOURCE_SHA,
            "SOURCE_TREE_SHA": SOURCE_TREE_SHA,
            "WORKFLOW_REPOSITORY": REPOSITORY,
            "WORKFLOW_REF": WORKFLOW_REF,
            "WORKFLOW_PATH": ".github/workflows/pilot-release.yml",
            "WORKFLOW_RUN_ID": RUN_ID,
            "WORKFLOW_RUN_ATTEMPT": str(RUN_ATTEMPT),
            "IMAGE_VERSION": f"pilot-{SOURCE_SHA[:12]}",
            "IMAGE_REVISION": SOURCE_SHA,
            "IMAGE_ID": IMAGE_ID,
            "ARCHIVE_ROOT_DIGEST": ROOT_ID,
            "ARCHIVE_MANIFEST_DIGEST": MANIFEST_ID,
            "ARCHIVE_CONFIG_DIGEST": IMAGE_ID,
        }
        self.manifest.update(
            {
                "ARCHIVE_SHA256": sha256(self.directory / "rustshare-backend-pilot.tar"),
                "SBOM_SHA256": sha256(self.directory / "pilot-image.spdx.json"),
                "TRIVY_ALL_SHA256": sha256(self.directory / "trivy-all-severities.json"),
                "TRIVY_POLICY_SHA256": sha256(self.directory / "trivy-policy.json"),
                "TRIVY_VERSION_SHA256": sha256(self.directory / "trivy-version.txt"),
                "SECURITY_EVIDENCE_SHA256": sha256(self.directory / "security-evidence.env"),
                "FRONTEND_SBOM_SHA256": sha256(self.directory / "frontend-production.spdx.json"),
                "FRONTEND_AUDIT_SHA256": sha256(self.directory / "frontend-production-audit.json"),
                "CARGO_DENY_SHA256": sha256(self.directory / "cargo-deny-policy.txt"),
                "CARGO_DENY_VERSION_SHA256": sha256(self.directory / "cargo-deny-version.txt"),
                "BUILD_TOOLCHAIN_SHA256": sha256(self.directory / "build-toolchain.env"),
                "BUILDKIT_METADATA_SHA256": sha256(self.directory / "buildkit-metadata.json"),
                "ARCHIVE_IMAGE_IDENTITY_SHA256": sha256(self.directory / "archive-image-identity.json"),
                "DOCKERFILE_SHA256": sha256(self.directory / "docker/backend.Dockerfile"),
                "FRONTEND_BUNDLE_SHA256": sha256(self.directory / "frontend-production-bundle.tar"),
                "FRONTEND_LOCK_SHA256": sha256(self.directory / "frontend/package-lock.json"),
                "RUST_LOCK_SHA256": sha256(self.directory / "Cargo.lock"),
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
            "FRONTEND_SBOM_SHA256": "frontend-production.spdx.json",
            "FRONTEND_AUDIT_SHA256": "frontend-production-audit.json",
            "CARGO_DENY_SHA256": "cargo-deny-policy.txt",
            "CARGO_DENY_VERSION_SHA256": "cargo-deny-version.txt",
            "BUILD_TOOLCHAIN_SHA256": "build-toolchain.env",
            "BUILDKIT_METADATA_SHA256": "buildkit-metadata.json",
            "ARCHIVE_IMAGE_IDENTITY_SHA256": "archive-image-identity.json",
            "FRONTEND_BUNDLE_SHA256": "frontend-production-bundle.tar",
        }.items():
            if (self.directory / name).is_file():
                self.manifest[field] = sha256(self.directory / name)
        write_env(self.directory / "tested-image.env", self.manifest)

    def verify_artifact(self, **overrides: object) -> dict[str, str]:
        expected = {
            "expected_source_sha": SOURCE_SHA,
            "expected_source_tree_sha": SOURCE_TREE_SHA,
            "expected_workflow_repository": REPOSITORY,
            "expected_workflow_ref": WORKFLOW_REF,
            "expected_run_id": RUN_ID,
            "expected_run_attempt": RUN_ATTEMPT,
        }
        expected.update(overrides)
        return verify(self.directory, self.directory, **expected)  # type: ignore[arg-type]

    def test_accepts_bound_image_archive_and_security_reports(self) -> None:
        self.assertEqual(
            self.verify_artifact()["IMAGE_ID"],
            IMAGE_ID,
        )

    def test_rejects_frontend_sbom_with_development_dependency(self) -> None:
        path = self.directory / "frontend-production.spdx.json"
        sbom = json.loads(path.read_text(encoding="utf-8"))
        sbom["packages"].append({"name": "vitest", "versionInfo": "5.1.1"})
        path.write_text(json.dumps(sbom), encoding="utf-8")
        security_path = self.directory / "security-evidence.env"
        security = {
            line.split("=", 1)[0]: line.split("=", 1)[1]
            for line in security_path.read_text(encoding="utf-8").splitlines()
        }
        security["FRONTEND_SBOM_SHA256"] = sha256(path)
        write_env(security_path, security)
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "frontend SBOM includes development dependencies"):
            self.verify_artifact()

    def test_workflow_generates_production_sbom_from_lockfile(self) -> None:
        repository = Path(__file__).parents[1]
        workflow = (repository / ".github/workflows/pilot-release.yml").read_text(encoding="utf-8")
        config = (repository / ".github/syft-frontend-production.yaml").read_text(encoding="utf-8")
        self.assertIn("path: /tmp/rustshare-pilot-evidence/frontend-production-lock-input", workflow)
        self.assertIn("syft-version: v1.40.0", workflow)
        self.assertIn("npm audit --package-lock-only --omit=dev --audit-level=high", workflow)
        self.assertIn("include-dev-dependencies: false", config)

    def test_rejects_source_lockfile_substitution(self) -> None:
        (self.directory / "Cargo.lock").write_text("tampered lockfile\n", encoding="utf-8")
        with self.assertRaisesRegex(EvidenceError, "source lockfile SHA-256 mismatch: Cargo.lock"):
            self.verify_artifact()

    def test_rejects_archive_substitution(self) -> None:
        (self.directory / "rustshare-backend-pilot.tar").write_bytes(b"different image")
        with self.assertRaisesRegex(EvidenceError, "SHA-256 mismatch: rustshare-backend-pilot.tar"):
            self.verify_artifact()

    def test_rejects_substituted_sbom(self) -> None:
        (self.directory / "pilot-image.spdx.json").write_text("{}", encoding="utf-8")
        with self.assertRaisesRegex(EvidenceError, "SHA-256 mismatch: pilot-image.spdx.json"):
            self.verify_artifact()

    def test_rejects_scan_for_another_image(self) -> None:
        other = {"ArtifactType": "container_image", "Metadata": {"ImageID": "sha256:" + "d" * 64}}
        path = self.directory / "trivy-all-severities.json"
        path.write_text(json.dumps(other), encoding="utf-8")
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "Trivy config digest mismatch"):
            self.verify_artifact()

    def test_rejects_wrong_source_or_workflow_run(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "source SHA mismatch"):
            self.verify_artifact(expected_source_sha="e" * 40)
        with self.assertRaisesRegex(EvidenceError, "workflow run ID mismatch"):
            self.verify_artifact(expected_run_id="54321")

    def test_rejects_future_producer_attempt(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "workflow attempt mismatch"):
            self.verify_artifact(expected_run_attempt=RUN_ATTEMPT + 1)

    def test_rejects_older_producer_attempt(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "workflow attempt mismatch"):
            self.verify_artifact(expected_run_attempt=RUN_ATTEMPT - 1)

    def test_rejects_wrong_source_tree(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "source tree SHA mismatch"):
            self.verify_artifact(expected_source_tree_sha="f" * 40)

    def test_rejects_wrong_workflow_repository_or_ref(self) -> None:
        with self.assertRaisesRegex(EvidenceError, "workflow repository mismatch"):
            self.verify_artifact(expected_workflow_repository="attacker/fork")
        with self.assertRaisesRegex(EvidenceError, "workflow ref mismatch"):
            self.verify_artifact(expected_workflow_ref="refs/heads/feature")

    def test_rejects_missing_sbom_or_scan(self) -> None:
        (self.directory / "pilot-image.spdx.json").unlink()
        with self.assertRaisesRegex(EvidenceError, "required evidence file is missing: pilot-image.spdx.json"):
            self.verify_artifact()

    def test_rejects_missing_policy_scan(self) -> None:
        (self.directory / "trivy-policy.json").unlink()
        with self.assertRaisesRegex(EvidenceError, "required evidence file is missing: trivy-policy.json"):
            self.verify_artifact()

    def test_rejects_cargo_policy_report_missing_license_check(self) -> None:
        (self.directory / "cargo-deny-policy.txt").write_text(
            "advisories ok\nbans ok\nsources ok\n", encoding="utf-8"
        )
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "does not show all policy checks passed"):
            self.verify_artifact()

    def test_rejects_mutable_builder_image_reference(self) -> None:
        toolchain_path = self.directory / "build-toolchain.env"
        toolchain = toolchain_path.read_text(encoding="utf-8").replace(
            "node:26-bookworm-slim@sha256:" + "a" * 64,
            "node:26-bookworm-slim",
        )
        toolchain_path.write_text(toolchain, encoding="utf-8")
        security = (self.directory / "security-evidence.env").read_text(encoding="utf-8")
        security = security.replace(
            f"BUILD_TOOLCHAIN_SHA256={self.manifest['BUILD_TOOLCHAIN_SHA256']}",
            f"BUILD_TOOLCHAIN_SHA256={sha256(toolchain_path)}",
        )
        (self.directory / "security-evidence.env").write_text(security, encoding="utf-8")
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "NODE_BUILDER_IMAGE is not an immutable image reference"):
            self.verify_artifact()

    def test_rejects_dockerfile_substitution(self) -> None:
        path = self.directory / "docker/backend.Dockerfile"
        path.write_text(path.read_text(encoding="utf-8") + "# changed after build\n", encoding="utf-8")
        with self.assertRaisesRegex(EvidenceError, "Dockerfile SHA-256 mismatch"):
            self.verify_artifact()

    def test_rejects_failed_policy_evidence(self) -> None:
        write_env(
            self.directory / "security-evidence.env",
            {
                "DOCKER_ENGINE_IMAGE_ID": IMAGE_ID,
                "TRIVY_IMAGE_ID": IMAGE_ID,
                "ARCHIVE_ROOT_DIGEST": ROOT_ID,
                "ARCHIVE_MANIFEST_DIGEST": MANIFEST_ID,
                "ARCHIVE_CONFIG_DIGEST": IMAGE_ID,
                "SCAN_ARCHIVE_SHA256": self.manifest["ARCHIVE_SHA256"],
                "POLICY_STATUS": "failed",
                "POLICY_SEVERITIES": "CRITICAL,HIGH",
            },
        )
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "security policy did not pass"):
            self.verify_artifact()

    def test_rejects_embedded_secret_result(self) -> None:
        security = self.directory / "security-evidence.env"
        contents = security.read_text(encoding="utf-8").replace(
            "TRIVY_SECRET_FINDING_COUNT=0", "TRIVY_SECRET_FINDING_COUNT=1"
        )
        security.write_text(contents, encoding="utf-8")
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "embedded secret findings block qualification"):
            self.verify_artifact()

    def test_rejects_frontend_high_severity_even_with_low_findings_retained(self) -> None:
        path = self.directory / "frontend-production-audit.json"
        path.write_text(
            json.dumps({"metadata": {"vulnerabilities": {"low": 1, "moderate": 0, "high": 1, "critical": 0}}}),
            encoding="utf-8",
        )
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "HIGH or CRITICAL"):
            self.verify_artifact()

    def test_rejects_image_config_id_substitution(self) -> None:
        self.manifest["IMAGE_ID"] = "sha256:" + "d" * 64
        write_env(self.directory / "tested-image.env", self.manifest)
        with self.assertRaisesRegex(EvidenceError, "Docker engine image identity mismatch"):
            self.verify_artifact()

    def test_accepts_buildkit_image_digest_bound_through_archive_graph(self) -> None:
        identity_path = self.directory / "archive-image-identity.json"
        identity = json.loads(identity_path.read_text(encoding="utf-8"))
        identity["BUILDKIT_CONFIG_DIGEST"] = ""
        identity["BUILDKIT_CONFIG_DIGEST_SOURCE"] = "archive-graph"
        identity_path.write_text(json.dumps(identity), encoding="utf-8")
        metadata_path = self.directory / "buildkit-metadata.json"
        metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
        del metadata["containerimage.config.digest"]
        metadata_path.write_text(json.dumps(metadata), encoding="utf-8")
        self.refresh_manifest()
        self.assertEqual(self.verify_artifact()["ARCHIVE_CONFIG_DIGEST"], IMAGE_ID)

    def test_rejects_invalid_present_buildkit_config_digest(self) -> None:
        metadata_path = self.directory / "buildkit-metadata.json"
        metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
        metadata["containerimage.config.digest"] = "invalid"
        metadata_path.write_text(json.dumps(metadata), encoding="utf-8")
        self.refresh_manifest()
        with self.assertRaisesRegex(EvidenceError, "BuildKit metadata config identity mismatch"):
            self.verify_artifact()

    def test_rejects_archive_digest_mismatch(self) -> None:
        self.manifest["ARCHIVE_SHA256"] = "0" * 64
        write_env(self.directory / "tested-image.env", self.manifest)
        with self.assertRaisesRegex(EvidenceError, "SHA-256 mismatch: rustshare-backend-pilot.tar"):
            self.verify_artifact()

    def test_rejects_missing_producer_attempt(self) -> None:
        self.manifest.pop("WORKFLOW_RUN_ATTEMPT")
        write_env(self.directory / "tested-image.env", self.manifest)
        with self.assertRaisesRegex(EvidenceError, "missing required fields"):
            self.verify_artifact()

    def test_scan_secret_count_is_preserved_between_steps(self) -> None:
        workflow = (Path(__file__).parents[1] / ".github/workflows/pilot-release.yml").read_text(
            encoding="utf-8"
        )
        all_severity_scan = workflow.split(
            "- name: Scan exact candidate archive at all severities", 1
        )[1].split("- name: Enforce exact-image vulnerability policy", 1)[0]
        policy_scan = workflow.split("- name: Enforce exact-image vulnerability policy", 1)[1]
        self.assertIn(
            'echo "TRIVY_SECRET_COUNT=${trivy_secret_count}" >> "$GITHUB_ENV"',
            all_severity_scan,
        )
        self.assertIn("TRIVY_SECRET_FINDING_COUNT=${TRIVY_SECRET_COUNT}", policy_scan)

    def test_promotion_downloads_prior_run_and_never_rebuilds(self) -> None:
        workflow = (Path(__file__).parents[1] / ".github/workflows/pilot-release.yml").read_text(
            encoding="utf-8"
        )
        self.assertIn("qualification_run_id:", workflow)
        self.assertIn("run-id: ${{ needs.validate-qualified-pilot.outputs.producer_run_id }}", workflow)
        self.assertIn("${{ needs.validate-qualified-pilot.outputs.producer_attempt }}", workflow)
        self.assertIn("tested-image-${{ github.sha }}-${{ github.run_attempt }}", workflow)
        self.assertIn(".head_sha == $current_sha", workflow)
        self.assertIn("docker buildx imagetools inspect", workflow)
        self.assertIn("--build-arg NODE_BUILDER_IMAGE=", workflow)
        self.assertIn("--build-arg RUST_BUILDER_IMAGE=", workflow)
        self.assertIn("cargo deny --manifest-path Cargo.toml --all-features check", workflow)
        self.assertIn("cargo-deny-policy.txt", workflow)
        self.assertIn("needs: validate-qualified-pilot", workflow)
        publish_job = workflow.split("\n  publish-pilot-image:", 1)[1]
        self.assertNotIn("docker build", publish_job)
        self.assertNotIn("pilot-compose-smoke", publish_job)


class PilotAttestationTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name) / "verified.json"
        statement = {
            "predicate": {
                "runDetails": {
                    "metadata": {
                        "invocationId": f"https://github.com/{REPOSITORY}/actions/runs/{RUN_ID}/attempts/{RUN_ATTEMPT}"
                    }
                }
            },
            "subject": [{"digest": {"sha256": "d" * 64}}],
        }
        self.path.write_text(
            json.dumps(
                [
                    {
                        "verificationResult": {
                            "signature": {
                                "certificate": {
                                    "runInvocationUri": f"https://github.com/{REPOSITORY}/actions/runs/{RUN_ID}/attempts/{RUN_ATTEMPT}"
                                }
                            },
                            "statement": statement,
                        }
                    }
                ]
            ),
            encoding="utf-8",
        )

    def tearDown(self) -> None:
        self.temp.cleanup()

    def test_accepts_exact_producer_run_attempt_and_subject(self) -> None:
        verify_attestation(self.path, REPOSITORY, RUN_ID, RUN_ATTEMPT, "d" * 64)

    def test_rejects_wrong_run_or_attempt(self) -> None:
        with self.assertRaisesRegex(AttestationError, "producer run, attempt"):
            verify_attestation(self.path, REPOSITORY, "54321", RUN_ATTEMPT, "d" * 64)
        with self.assertRaisesRegex(AttestationError, "producer run, attempt"):
            verify_attestation(self.path, REPOSITORY, RUN_ID, RUN_ATTEMPT + 1, "d" * 64)
        with self.assertRaisesRegex(AttestationError, "producer run, attempt"):
            verify_attestation(self.path, "fork/rustshare", RUN_ID, RUN_ATTEMPT, "d" * 64)

    def test_rejects_subject_digest_substitution(self) -> None:
        with self.assertRaisesRegex(AttestationError, "subject digest"):
            verify_attestation(self.path, REPOSITORY, RUN_ID, RUN_ATTEMPT, "e" * 64)

    def test_rejects_certificate_run_identity_mismatch(self) -> None:
        content = json.loads(self.path.read_text(encoding="utf-8"))
        content[0]["verificationResult"]["signature"]["certificate"][
            "runInvocationUri"
        ] = f"https://github.com/{REPOSITORY}/actions/runs/{RUN_ID}/attempts/{RUN_ATTEMPT + 1}"
        self.path.write_text(json.dumps(content), encoding="utf-8")
        with self.assertRaisesRegex(AttestationError, "producer run, attempt"):
            verify_attestation(self.path, REPOSITORY, RUN_ID, RUN_ATTEMPT, "d" * 64)

    def test_signer_workflow_ref_is_bound_to_certificate_identity(self) -> None:
        content = json.loads(self.path.read_text(encoding="utf-8"))
        certificate = content[0]["verificationResult"]["signature"]["certificate"]
        certificate["extensions"] = {
            "sourceRepository": REPOSITORY,
            "sourceRepositoryWorkflow": ".github/workflows/release.yml",
            "sourceRepositoryRef": "refs/heads/main",
        }
        self.path.write_text(json.dumps(content), encoding="utf-8")
        workflow_ref = f"{REPOSITORY}/.github/workflows/release.yml@refs/heads/main"
        verify_attestation(self.path, REPOSITORY, RUN_ID, RUN_ATTEMPT, "d" * 64, workflow_ref)
        certificate["extensions"]["sourceRepositoryWorkflow"] = ".github/workflows/other.yml"
        self.path.write_text(json.dumps(content), encoding="utf-8")
        with self.assertRaisesRegex(AttestationError, "producer run, attempt"):
            verify_attestation(self.path, REPOSITORY, RUN_ID, RUN_ATTEMPT, "d" * 64, workflow_ref)


if __name__ == "__main__":
    unittest.main()
