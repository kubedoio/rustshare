#!/usr/bin/env python3
"""Require a verified GitHub provenance statement from the exact producer run."""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path


class AttestationError(ValueError):
    pass


def verify_attestation(
    path: Path, repository: str, run_id: str, attempt: int, subject_sha256: str,
    signer_workflow_ref: str | tuple[str, ...] | None = None,
) -> None:
    records = json.loads(path.read_text(encoding="utf-8"))
    expected_invocation = (
        f"https://github.com/{repository}/actions/runs/{run_id}/attempts/{attempt}"
    )
    if not isinstance(records, list):
        raise AttestationError("attestation verification output is not a record list")
    for record in records:
        result = record.get("verificationResult", {}) if isinstance(record, dict) else {}
        statement = result.get("statement", {}) if isinstance(result, dict) else {}
        if not isinstance(statement, dict):
            continue
        signature = result.get("signature", {}) if isinstance(result, dict) else {}
        certificate = signature.get("certificate", {}) if isinstance(signature, dict) else {}
        certificate_extensions = (
            certificate.get("extensions", {}) if isinstance(certificate, dict) else {}
        )
        # This certificate extension is derived from GitHub's OIDC token and
        # is the cryptographically verified run identity. The predicate check
        # below is only corroboration; GitHub warns that predicates can be
        # workflow-controlled.
        certificate_invocation = (
            certificate.get("runInvocationUri")
            or certificate.get("runInvocationURI")
            or certificate_extensions.get("runInvocationUri")
            or certificate_extensions.get("runInvocationURI")
        )
        if certificate_invocation != expected_invocation:
            continue
        if signer_workflow_ref is not None:
            expected_refs = (signer_workflow_ref,) if isinstance(signer_workflow_ref, str) else signer_workflow_ref
            old_identity_matches = any(
                reference.startswith(f"{repository}/")
                and "@" in reference.removeprefix(f"{repository}/")
                and certificate_extensions.get("sourceRepository") == repository
                and certificate_extensions.get("sourceRepositoryWorkflow")
                == reference.removeprefix(f"{repository}/").rsplit("@", 1)[0]
                and certificate_extensions.get("sourceRepositoryRef")
                == reference.removeprefix(f"{repository}/").rsplit("@", 1)[1]
                for reference in expected_refs
            )
            current_identity_matches = any(
                reference.startswith(f"{repository}/")
                and "@" in reference.removeprefix(f"{repository}/")
                and certificate.get("subjectAlternativeName") == f"https://github.com/{reference}"
                and certificate.get("githubWorkflowRepository") == repository
                and certificate.get("githubWorkflowRef")
                == reference.removeprefix(f"{repository}/").rsplit("@", 1)[1]
                for reference in expected_refs
            )
            if not old_identity_matches and not current_identity_matches:
                continue
        predicate = statement.get("predicate", {})
        invocation = (
            predicate.get("runDetails", {}).get("metadata", {}).get("invocationId")
            if isinstance(predicate, dict)
            else None
        )
        subjects = statement.get("subject", [])
        digest_matches = any(
            isinstance(subject, dict)
            and subject.get("digest", {}).get("sha256") == subject_sha256
            for subject in subjects
        )
        if invocation == expected_invocation and digest_matches:
            return
    raise AttestationError("verified provenance does not match producer run, attempt, and subject digest")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--attestation-json", required=True, type=Path)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--run-attempt", required=True, type=int)
    parser.add_argument("--subject-sha256", required=True)
    parser.add_argument("--signer-workflow-ref", action="append")
    args = parser.parse_args()
    try:
        if re.fullmatch(r"[0-9a-f]{64}", args.subject_sha256) is None:
            raise AttestationError("subject SHA-256 is invalid")
        verify_attestation(
            args.attestation_json,
            args.repository,
            args.run_id,
            args.run_attempt,
            args.subject_sha256,
            tuple(args.signer_workflow_ref) if args.signer_workflow_ref else None,
        )
    except Exception as error:
        print(f"Pilot provenance verification failed: {error}", file=sys.stderr)
        return 1
    print("Pilot provenance matched the expected producer run, attempt, and subject digest")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
