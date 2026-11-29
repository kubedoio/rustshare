#!/usr/bin/env python3
"""Stage only safe scan metadata/reports; never stage the candidate image."""

from __future__ import annotations

import argparse
import json
import shutil
import sys
from pathlib import Path

WHITELIST = (
    "trivy-all-severities.json",
    "trivy-policy.json",
    "trivy-version.txt",
    "pilot-image.spdx.json",
    "archive-image-identity.json",
)


def stage(source: Path, output: Path, source_sha: str, run_id: str, attempt: str,
          archive_sha: str, binding: str, all_scan: str, policy: str) -> bool:
    report_path = source / "trivy-all-severities.json"
    if not report_path.is_file():
        return False
    try:
        report = json.loads(report_path.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, UnicodeDecodeError):
        return False
    if not isinstance(report, dict) or report.get("ArtifactType") != "container_image":
        return False
    results = report.get("Results", [])
    if not isinstance(results, list) or any(
        not isinstance(item, dict) or item.get("Secrets") for item in results
    ):
        return False
    shutil.rmtree(output, ignore_errors=True)
    output.mkdir(parents=True)
    for name in WHITELIST:
        path = source / name
        if path.is_file():
            shutil.copyfile(path, output / name)
    (output / "diagnostic.env").write_text(
        f"SOURCE_SHA={source_sha}\nWORKFLOW_RUN_ID={run_id}\nWORKFLOW_RUN_ATTEMPT={attempt}\n"
        f"ARCHIVE_SHA256={archive_sha}\nARCHIVE_BINDING_STATUS={binding}\n"
        f"ALL_SEVERITY_SCAN_STATUS={all_scan}\nBLOCKING_SCAN_STATUS={policy}\n"
        "IMAGE_ARCHIVE_INCLUDED=false\n",
        encoding="utf-8",
    )
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--source-sha", required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--attempt", required=True)
    parser.add_argument("--archive-sha", required=True)
    parser.add_argument("--binding-status", required=True)
    parser.add_argument("--all-scan-status", required=True)
    parser.add_argument("--policy-status", required=True)
    args = parser.parse_args()
    if not stage(args.source, args.output, args.source_sha, args.run_id, args.attempt,
                 args.archive_sha, args.binding_status, args.all_scan_status, args.policy_status):
        print("Scan diagnostics withheld: report is missing, invalid, or has possible secret findings", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
