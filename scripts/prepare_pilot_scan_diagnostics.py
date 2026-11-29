#!/usr/bin/env python3
"""Stage only safe scan metadata/reports; never stage the candidate image."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import sys
from pathlib import Path

WHITELIST = (
    "trivy-all-severities.json",
    "trivy-policy.json",
    "trivy-version.txt",
    "pilot-image.spdx.json",
    "archive-image-identity.json",
    "buildkit-metadata.json",
    "pilot-identity.env",
)


def sanitized_digest(value: object) -> str | None:
    if isinstance(value, str) and re.fullmatch(r"sha256:[0-9a-f]{64}", value):
        return value
    if isinstance(value, str) and re.fullmatch(r"sha256:[0-9a-f]{0,64}", value):
        return f"noncanonical:{value}"
    if isinstance(value, str):
        return "<noncanonical>"
    return None


def sanitize_buildkit(value: dict) -> dict:
    result = {}
    for key in ("containerimage.config.digest", "containerimage.digest"):
        if key in value:
            safe = sanitized_digest(value[key])
            result[key] = safe if safe is not None else "<noncanonical>"
    descriptor = value.get("containerimage.descriptor")
    if isinstance(descriptor, dict):
        safe_descriptor = {}
        annotations = descriptor.get("annotations")
        if not isinstance(annotations, dict):
            annotations = {}
        for key in ("digest", "config.digest"):
            if key in annotations:
                safe = sanitized_digest(annotations[key])
                if safe:
                    safe_descriptor.setdefault("annotations", {})[key] = safe
        if isinstance(descriptor.get("mediaType"), str) and re.fullmatch(
            r"application/[A-Za-z0-9.+_-]+", descriptor["mediaType"]
        ):
            safe_descriptor["mediaType"] = descriptor["mediaType"]
        if type(descriptor.get("size")) is int and descriptor["size"] >= 0:
            safe_descriptor["size"] = descriptor["size"]
        safe = sanitized_digest(descriptor.get("digest"))
        if safe:
            safe_descriptor["digest"] = safe
        result["containerimage.descriptor"] = safe_descriptor
    return result


def sanitize_inspect(value: list) -> list:
    image = value[0]
    result = {}
    for key in ("Id",):
        safe = sanitized_digest(image.get(key))
        if safe:
            result[key] = safe
    for key in ("Os", "Architecture"):
        item = image.get(key)
        if isinstance(item, str) and re.fullmatch(r"[A-Za-z0-9._-]{1,32}", item):
            result[key] = item
    rootfs = image.get("RootFS")
    if isinstance(rootfs, dict):
        layers = rootfs.get("Layers")
        if isinstance(layers, list):
            result["RootFS"] = {
                "Type": rootfs.get("Type") if rootfs.get("Type") == "layers" else "unknown",
                "Layers": [safe for item in layers if (safe := sanitized_digest(item)) is not None],
            }
    return [result]


def stage(source: Path, output: Path, source_sha: str, run_id: str, attempt: str,
          archive_sha: str, binding: str, all_scan: str, policy: str,
          docker_inspect: Path | None = None) -> bool:
    report_path = source / "trivy-all-severities.json"
    report = None
    if report_path.is_file():
        try:
            report = json.loads(report_path.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, UnicodeDecodeError):
            return False
        if not isinstance(report, dict) or report.get("ArtifactType") != "container_image":
            return False
        results = report.get("Results", [])
        if not isinstance(results, list) or any(not isinstance(item, dict) or item.get("Secrets") for item in results):
            return False
    buildkit_path = source / "buildkit-metadata.json"
    sanitized_buildkit = None
    if buildkit_path.is_file():
        try:
            buildkit = json.loads(buildkit_path.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, UnicodeDecodeError):
            return False
        if not isinstance(buildkit, dict):
            return False
        sanitized_buildkit = sanitize_buildkit(buildkit)
    if docker_inspect is not None and docker_inspect.is_file():
        try:
            inspect = json.loads(docker_inspect.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, UnicodeDecodeError):
            return False
        if not isinstance(inspect, list) or len(inspect) != 1 or not isinstance(inspect[0], dict):
            return False
        sanitized_image_inspect = sanitize_inspect(inspect)
    has_identity = any((buildkit_path.is_file(), docker_inspect is not None and docker_inspect.is_file(),
                        (source / "archive-image-identity.json").is_file()))
    if report is None and not has_identity:
        return False
    shutil.rmtree(output, ignore_errors=True)
    output.mkdir(parents=True)
    for name in WHITELIST:
        path = source / name
        if path.is_file() and name not in ("buildkit-metadata.json",):
            shutil.copyfile(path, output / name)
    if sanitized_buildkit is not None:
        (output / "buildkit-metadata.json").write_text(
            json.dumps(sanitized_buildkit, sort_keys=True), encoding="utf-8"
        )
    if docker_inspect is not None and docker_inspect.is_file():
        (output / "docker-inspect.json").write_text(
            json.dumps(sanitized_image_inspect, sort_keys=True), encoding="utf-8"
        )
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
    parser.add_argument("--docker-inspect", type=Path)
    args = parser.parse_args()
    if not stage(args.source, args.output, args.source_sha, args.run_id, args.attempt,
                 args.archive_sha, args.binding_status, args.all_scan_status, args.policy_status,
                 args.docker_inspect):
        print("Scan diagnostics withheld: report is missing, invalid, or has possible secret findings", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
