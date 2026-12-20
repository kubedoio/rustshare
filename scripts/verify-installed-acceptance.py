#!/usr/bin/env python3
"""Validate candidate acceptance evidence against trusted workflow identities."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys


RESULTS = (
    "installed_smoke_result",
    "restart_persistence_result",
    "group_authorization_result",
    "group_revocation_result",
    "restore_group_authorization_result",
    "restore_group_revocation_result",
    "public_share_browser_result",
    "backup_verification_result",
    "representative_restore_result",
)
SHA = re.compile(r"^[0-9a-f]{64}$")
IMAGE = re.compile(r"^ghcr\.io/kubedoio/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$")


def load(path):
    return json.loads(Path(path).read_text())


def require(value, message):
    if not value:
        raise ValueError(message)


def verify(evidence, checksum_path, qualification_run, acceptance_run, expected):
    raw = Path(evidence).read_bytes()
    checksum = Path(checksum_path).read_text().split()[0]
    require(SHA.fullmatch(checksum) and hashlib.sha256(raw).hexdigest() == checksum,
            "acceptance evidence checksum mismatch")
    record = json.loads(raw)
    require(record.get("schema_version") == 1, "unsupported acceptance evidence schema")

    q = record.get("qualification", {})
    p = record.get("producer", {})
    candidate = record.get("candidate", {})
    require(q == {
        "run_id": expected["qualification_run_id"],
        "attempt": expected["qualification_attempt"],
        "workflow": "Release",
        "event": "workflow_dispatch",
        "qualification_only": True,
        "conclusion": "success",
        "source_commit": expected["source_commit"],
        "source_tree": expected["source_tree"],
    }, "qualification workflow identity does not match candidate")
    require(qualification_run.get("id") == expected["qualification_run_id"]
            and qualification_run.get("run_attempt") == expected["qualification_attempt"]
            and qualification_run.get("name") == "Release"
            and qualification_run.get("path", "").split("@", 1)[0] == ".github/workflows/release.yml"
            and qualification_run.get("event") == "workflow_dispatch"
            and qualification_run.get("status") == "completed"
            and qualification_run.get("conclusion") == "success"
            and qualification_run.get("head_branch") == "main"
            and qualification_run.get("head_sha") == expected["source_commit"],
            "qualification producer is not a successful protected-main Release run")
    require(p.get("run_id") == acceptance_run.get("id")
            and p.get("attempt") == acceptance_run.get("run_attempt")
            and p.get("workflow_path") == ".github/workflows/candidate-qualification.yml"
            and acceptance_run.get("path", "").split("@", 1)[0] == p.get("workflow_path")
            and acceptance_run.get("status") == "completed"
            and acceptance_run.get("conclusion") == "success"
            and acceptance_run.get("head_branch") == "main",
            "acceptance evidence producer identity is invalid")
    require(candidate == {
        "version": expected["version"],
        "source_commit": expected["source_commit"],
        "source_tree": expected["source_tree"],
        "bundle_sha256": expected["bundle_sha256"],
        "backend_image": expected["backend_image"],
        "observer_image": expected["observer_image"],
    }, "acceptance evidence candidate identity mismatch")
    require(SHA.fullmatch(candidate["bundle_sha256"]), "invalid candidate bundle checksum")
    require(IMAGE.fullmatch(candidate["backend_image"]) and IMAGE.fullmatch(candidate["observer_image"]),
            "candidate images must be immutable GHCR digest references")
    results = record.get("results", {})
    require(all(results.get(name) == "PASS" for name in RESULTS),
            "mandatory acceptance result is failed or incomplete")
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--checksum", required=True)
    parser.add_argument("--qualification-run", required=True)
    parser.add_argument("--acceptance-run", required=True)
    parser.add_argument("--expected", required=True, help="JSON candidate identity contract")
    args = parser.parse_args()
    try:
        record = verify(args.evidence, args.checksum, load(args.qualification_run),
                        load(args.acceptance_run), load(args.expected))
    except (OSError, ValueError, KeyError, TypeError, json.JSONDecodeError) as error:
        print(f"acceptance evidence rejected: {error}", file=sys.stderr)
        return 1
    print(f"accepted {record['candidate']['version']} candidate acceptance evidence")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
