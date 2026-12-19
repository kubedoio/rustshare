#!/usr/bin/env python3
"""Create and verify the deterministic inventory attached to a release."""

import argparse
import hashlib
import json
import re
from pathlib import Path


SHA = re.compile(r"^[0-9a-f]{40}$")
DIGEST = re.compile(r"^sha256:[0-9a-f]{64}$")
REQUIRED_ASSETS = {
    "rustshare-server-x86_64-unknown-linux-gnu",
    "rustshare-server-aarch64-unknown-linux-gnu",
    "sbom-x86_64.spdx.json",
    "sbom-aarch64.spdx.json",
    "sbom-docker.spdx.json",
    "sbom-chat-observer.spdx.json",
    "container-images.txt",
}


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def build(args):
    assets = {}
    for path in sorted(map(Path, args.asset), key=lambda p: p.name):
        if not path.is_file() or path.name in assets:
            raise ValueError(f"missing or duplicate asset: {path.name}")
        assets[path.name] = sha256(path)
    expected = REQUIRED_ASSETS | {f"rustshare-v{args.version}-deployment-bundle.tar.gz",
                                 f"rustshare-v{args.version}-deployment-bundle.tar.gz.sha256"}
    if set(assets) != expected:
        raise ValueError(f"release asset set mismatch: missing={sorted(expected - set(assets))}, additional={sorted(set(assets) - expected)}")
    if not SHA.fullmatch(args.source_commit):
        raise ValueError("invalid source commit")
    if not SHA.fullmatch(args.source_tree):
        raise ValueError("invalid source tree")
    for digest in (args.backend_digest, args.observer_digest):
        if not DIGEST.fullmatch(digest):
            raise ValueError("invalid image digest")
    if not args.run_id.isdecimal() or not args.attempt.isdecimal() or int(args.attempt) < 1:
        raise ValueError("invalid qualification run identity")
    inventory = next((p for p in map(Path, args.asset) if p.name == "container-images.txt"), None)
    if inventory is None:
        raise ValueError("container-images.txt is required")
    expected_images = {
        f"ghcr.io/kubedoio/rustshare-backend@{args.backend_digest}",
        f"ghcr.io/kubedoio/rustshare-chat-observer@{args.observer_digest}",
    }
    if set(inventory.read_text().splitlines()) != expected_images:
        raise ValueError("container image inventory does not match image digests")
    return {
        "schema_version": 1,
        "version": args.version,
        "source": {"commit": args.source_commit, "tree": args.source_tree},
        "qualification": {"run_id": int(args.run_id), "attempt": int(args.attempt)},
        "images": {
            "backend": {"reference": f"ghcr.io/kubedoio/rustshare-backend@{args.backend_digest}", "digest": args.backend_digest},
            "observer": {"reference": f"ghcr.io/kubedoio/rustshare-chat-observer@{args.observer_digest}", "digest": args.observer_digest},
        },
        "container_image_inventory_sha256": sha256(inventory),
        "assets": assets,
        "provenance": {
            "workflow_run": f"https://github.com/{args.repository}/actions/runs/{args.run_id}/attempts/{args.attempt}",
            "publication_run": f"https://github.com/{args.repository}/actions/runs/{args.publication_run_id}/attempts/{args.publication_attempt}",
            "workflow": f"{args.repository}/.github/workflows/release.yml",
            "image_attestations": [f"oci://ghcr.io/kubedoio/{name}@{digest}" for name, digest in (
                ("rustshare-backend", args.backend_digest), ("rustshare-chat-observer", args.observer_digest)
            )],
            "asset_manifest_attestation": "GitHub build provenance for release-manifest.json",
        },
    }


def verify(manifest, assets, version, source_commit, source_tree, run_id, attempt, backend_digest, observer_digest):
    if manifest["version"] != version:
        raise ValueError("manifest version mismatch")
    if manifest["source"] != {"commit": source_commit, "tree": source_tree}:
        raise ValueError("manifest source identity mismatch")
    if manifest["qualification"] != {"run_id": int(run_id), "attempt": int(attempt)}:
        raise ValueError("manifest qualification attempt mismatch")
    if manifest["images"]["backend"]["digest"] != backend_digest or manifest["images"]["observer"]["digest"] != observer_digest:
        raise ValueError("manifest image digest mismatch")
    actual = {Path(path).name: sha256(path) for path in assets}
    if actual != manifest["assets"]:
        raise ValueError("release assets differ from manifest")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", required=True)
    parser.add_argument("--source-commit", required=True)
    parser.add_argument("--source-tree", required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--attempt", required=True)
    parser.add_argument("--backend-digest", required=True)
    parser.add_argument("--observer-digest", required=True)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--publication-run-id", required=True)
    parser.add_argument("--publication-attempt", required=True)
    parser.add_argument("--verify-manifest")
    parser.add_argument("--output", required=True)
    parser.add_argument("--asset", action="append", default=[])
    args = parser.parse_args()
    manifest = build(args)
    if args.verify_manifest:
        published = json.loads(Path(args.verify_manifest).read_text())
        if published != manifest:
            raise SystemExit("prepared release manifest or asset contents changed")
        return
    Path(args.output).write_text(json.dumps(manifest, sort_keys=True, indent=2) + "\n")


if __name__ == "__main__":
    main()
