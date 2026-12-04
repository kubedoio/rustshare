#!/usr/bin/env python3
"""Admit an attested Pilot archive to an operator-controlled TLS staging registry."""

import argparse
import hashlib
import re
import subprocess
from pathlib import Path

from verify_pilot_attestation import verify_attestation
from verify_pilot_image_evidence import read_env, verify, sha256
import tempfile
import sys


def stage(artifact: Path, source: Path, destination: str) -> str:
    if not re.fullmatch(r"[a-z0-9][a-z0-9.:-]*/[a-z0-9][a-z0-9/_-]*:[a-zA-Z0-9_.-]+", destination):
        raise ValueError("Destination must be a registry/repository:tag without credentials")
    metadata = read_env(artifact / "tested-image.env")
    source_sha = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
    tree = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD^{tree}"], text=True).strip()
    repository = "kubedoio/rustshare"
    verify(artifact, source, source_sha, tree, repository,
           f"{repository}/.github/workflows/pilot-release.yml@refs/heads/main",
           metadata["WORKFLOW_RUN_ID"], int(metadata["WORKFLOW_RUN_ATTEMPT"]))
    for name in ("rustshare-backend-pilot.tar", "tested-image.env"):
        subject = artifact / name
        result = subprocess.check_output([
            "gh", "attestation", "verify", str(subject), "--repo", repository,
            "--signer-workflow", f"{repository}/.github/workflows/pilot-release.yml",
            "--source-digest", source_sha, "--source-ref", "refs/heads/main", "--format", "json",
        ], text=True)
        with tempfile.TemporaryDirectory() as temporary:
            attestation = Path(temporary) / "attestation.json"
            attestation.write_text(result, encoding="utf-8")
            verify_attestation(attestation, repository, metadata["WORKFLOW_RUN_ID"],
                               int(metadata["WORKFLOW_RUN_ATTEMPT"]), sha256(subject))
    subprocess.run(["skopeo", "copy", "--all", "--preserve-digests",
                    f"oci-archive:{artifact / 'rustshare-backend-pilot.tar'}",
                    f"docker://{destination}"], check=True, stdout=sys.stderr)
    immutable = destination.rsplit(":", 1)[0] + "@" + metadata["ARCHIVE_ROOT_DIGEST"]
    manifest = subprocess.check_output(["skopeo", "inspect", "--raw", f"docker://{immutable}"])
    if "sha256:" + hashlib.sha256(manifest).hexdigest() != metadata["ARCHIVE_ROOT_DIGEST"]:
        raise ValueError("Staging registry root differs from qualified archive")
    return immutable


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifact-dir", required=True, type=Path)
    parser.add_argument("--source-root", required=True, type=Path)
    parser.add_argument("--destination", required=True)
    args = parser.parse_args()
    print(stage(args.artifact_dir, args.source_root, args.destination))
