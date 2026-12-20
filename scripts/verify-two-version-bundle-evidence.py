#!/usr/bin/env python3
"""Bind an installed bundle to its manifest and verified GitHub provenance."""

import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

SHA = re.compile(r"^[0-9a-f]{40}$")
DIGEST = re.compile(r"^sha256:[0-9a-f]{64}$")


def fail(message):
    raise ValueError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--bundle", required=True, type=Path)
    parser.add_argument("--evidence-kind", choices=("previous", "candidate"), required=True)
    args = parser.parse_args()
    archive = args.archive.resolve()
    bundle = args.bundle.resolve()
    manifest_path = Path(str(archive) + ".qualification.json")
    attestation_path = Path(str(archive) + ".attestation.json")
    producer_path = Path(str(archive) + ".producer.env")
    for path in (manifest_path, attestation_path, producer_path):
        if not path.is_file():
            fail(f"required trusted bundle evidence is missing: {path.name}")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    source = manifest.get("source", {})
    qualification = manifest.get("qualification", {})
    images = manifest.get("images", {})
    backend = images.get("backend", {}).get("reference", "")
    observer = images.get("observer", {}).get("reference", "")
    version = manifest.get("version", "")
    commit, tree = source.get("commit", ""), source.get("tree", "")
    run_id, attempt = str(qualification.get("run_id", "")), str(qualification.get("attempt", ""))
    if not version or not SHA.fullmatch(commit) or not SHA.fullmatch(tree):
        fail("qualification evidence has invalid version or source identity")
    actual_tree = subprocess.run(
        ["gh", "api", f"repos/kubedoio/rustshare/git/commits/{commit}", "--jq", ".tree.sha"],
        check=True, capture_output=True, text=True,
    ).stdout.strip()
    if actual_tree != tree:
        fail("qualification source tree does not match the protected repository commit")
    if not run_id.isdecimal() or not attempt.isdecimal() or int(attempt) < 1:
        fail("qualification evidence has invalid run identity")
    for ref, image in ((backend, "rustshare-backend"), (observer, "rustshare-chat-observer")):
        if not ref.startswith(f"ghcr.io/kubedoio/{image}@") or not DIGEST.fullmatch(ref.rsplit("@", 1)[-1]):
            fail("qualification evidence has invalid image reference")
    release = {}
    for line in (bundle / "RELEASE-MANIFEST.env").read_text(encoding="utf-8").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            if key in release:
                fail(f"bundle release manifest repeats {key}")
            release[key] = value
    expected_release = {
        "VERSION": version,
        "SOURCE_COMMIT": commit,
        "RUSTSHARE_BACKEND_IMAGE": backend,
        "ELEMBRA_CHAT_OBSERVER_IMAGE": observer,
    }
    if any(release.get(key) != value for key, value in expected_release.items()):
        fail("qualification evidence does not match RELEASE-MANIFEST.env")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    expected_digest = manifest.get("bundle_sha256") or manifest.get("assets", {}).get(archive.name)
    if expected_digest != digest:
        fail("archive SHA-256 does not match trusted qualification evidence")
    producer = {}
    for line in producer_path.read_text(encoding="utf-8").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            if key in producer:
                fail(f"producer evidence repeats {key}")
            producer[key] = value
    producer_run, producer_attempt = producer.get("ATTESTATION_RUN_ID", ""), producer.get("ATTESTATION_ATTEMPT", "")
    if not producer_run.isdecimal() or not producer_attempt.isdecimal() or int(producer_attempt) < 1:
        fail("trusted attestation producer run identity is missing or invalid")
    signer_refs = [
        "kubedoio/rustshare/.github/workflows/release.yml@refs/heads/main"
    ]
    if args.evidence_kind == "previous":
        signer_refs.append(f"kubedoio/rustshare/.github/workflows/release.yml@refs/tags/v{version}")
    command = [
        sys.executable, str(Path(__file__).with_name("verify_pilot_attestation.py")),
        "--attestation-json", str(attestation_path), "--repository", "kubedoio/rustshare",
        "--run-id", producer_run, "--run-attempt", producer_attempt, "--subject-sha256", digest,
    ]
    for signer_ref in signer_refs:
        command.extend(("--signer-workflow-ref", signer_ref))
    subprocess.run(command, check=True)
    if args.evidence_kind == "candidate" and manifest.get("qualification_only") is not True:
        fail("candidate bundle evidence is not qualification-only")
    print(f"VERSION={version}")
    print(f"SOURCE_COMMIT={commit}")
    print(f"SOURCE_TREE={tree}")
    print(f"QUALIFICATION_RUN_ID={run_id}")
    print(f"QUALIFICATION_ATTEMPT={attempt}")
    print(f"RUSTSHARE_BACKEND_IMAGE={backend}")
    print(f"ELEMBRA_CHAT_OBSERVER_IMAGE={observer}")
    print(f"BUNDLE_SHA256={digest}")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"Two-version bundle evidence rejected: {error}", file=sys.stderr)
        raise SystemExit(1)
