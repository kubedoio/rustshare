#!/usr/bin/env python3
"""Redact configured pilot credentials from byte-oriented diagnostic streams."""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path
from typing import Mapping, Sequence

SECRET_ENV_VARS = (
    "JWT_SECRET",
    "RUSTSHARE_SECRET_ENCRYPTION_KEY",
    "RUSTSHARE_CHAT_WEBHOOK_SECRET",
    "RUSTSHARE_ADMIN_PASSWORD",
    "RUSTSHARE_DEMO_VIEWER_PASSWORD",
    "POSTGRES_PASSWORD",
    "DATABASE_URL",
    "RUSTFS_ROOT_USER",
    "RUSTFS_ROOT_PASSWORD",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
)
REDACTED = b"[REDACTED]"
OPTIONAL_SECRET_ENV_VARS = ("PILOT_RUNTIME_DB_PASSWORD", "METRICS_API_TOKEN")
SECRET_FOUND = 10
PILOT_LOG_SERVICES = (
    "postgres",
    "rustfs",
    "backend",
    "nginx",
    "chat-observer",
    "chat-bootstrap",
)
PILOT_LOG_PHASES = ("compose-evidence-collection",)
SENSITIVE_PATTERNS = (
    re.compile(
        rb"(?im)(authorization\s*[:=]\s*bearer\s+)(?!\[REDACTED\])[A-Za-z0-9._~+/=-]+"
    ),
    re.compile(rb"(?im)((?:set-cookie|cookie)\s*[:=]\s*)(?!\s*\[REDACTED\])[^\r\n]+"),
    re.compile(rb"(?i)\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b"),
)
SENSITIVE_PATTERN_NAMES = ("authorization_header", "cookie_header", "jwt")


def secret_values(environ: Mapping[str, str]) -> tuple[bytes, ...]:
    return tuple(
        sorted(
            {
                environ[name].encode("utf-8", errors="surrogateescape")
                for name in SECRET_ENV_VARS + OPTIONAL_SECRET_ENV_VARS
                if environ.get(name)
            },
            key=len,
            reverse=True,
        )
    )


def missing_secret_names(environ: Mapping[str, str]) -> tuple[str, ...]:
    return tuple(name for name in SECRET_ENV_VARS if not environ.get(name))


def sensitive_match_kinds(data: bytes, environ: Mapping[str, str]) -> tuple[str, ...]:
    """Identify matching credential kinds without returning their values."""
    matches = [
        name
        for name in SECRET_ENV_VARS + OPTIONAL_SECRET_ENV_VARS
        if (value := environ.get(name))
        and value.encode("utf-8", errors="surrogateescape") in data
    ]
    matches.extend(
        name
        for name, pattern in zip(SENSITIVE_PATTERN_NAMES, SENSITIVE_PATTERNS)
        if pattern.search(data)
    )
    return tuple(matches)


def sensitive_match_counts(data: bytes, environ: Mapping[str, str]) -> dict[str, int]:
    counts = {
        name: data.count(value.encode("utf-8", errors="surrogateescape"))
        for name in SECRET_ENV_VARS + OPTIONAL_SECRET_ENV_VARS
        if (value := environ.get(name))
        and value.encode("utf-8", errors="surrogateescape") in data
    }
    counts.update(
        {
            name: len(pattern.findall(data))
            for name, pattern in zip(SENSITIVE_PATTERN_NAMES, SENSITIVE_PATTERNS)
            if pattern.search(data)
        }
    )
    return counts


def _json_object_without_duplicates(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON key")
        result[key] = value
    return result


def _json_string_spans(text: str) -> dict[tuple[object, ...], tuple[str, int, int]]:
    decoder = json.JSONDecoder(parse_constant=lambda _: (_ for _ in ()).throw(ValueError()))
    spans: dict[tuple[object, ...], tuple[str, int, int]] = {}

    def whitespace(position: int) -> int:
        while position < len(text) and text[position] in " \t\r\n":
            position += 1
        return position

    def value(position: int, path: tuple[object, ...]) -> int:
        position = whitespace(position)
        if text[position] == "{":
            position = whitespace(position + 1)
            if text[position] == "}":
                return position + 1
            while True:
                key, key_end = decoder.raw_decode(text, position)
                position = whitespace(key_end)
                if text[position] != ":":
                    raise ValueError("invalid JSON object")
                position = value(position + 1, path + (key,))
                position = whitespace(position)
                if text[position] == "}":
                    return position + 1
                if text[position] != ",":
                    raise ValueError("invalid JSON object")
                position = whitespace(position + 1)
        if text[position] == "[":
            position = whitespace(position + 1)
            index = 0
            if text[position] == "]":
                return position + 1
            while True:
                position = value(position, path + (index,))
                index += 1
                position = whitespace(position)
                if text[position] == "]":
                    return position + 1
                if text[position] != ",":
                    raise ValueError("invalid JSON array")
                position = whitespace(position + 1)
        parsed, end = decoder.raw_decode(text, position)
        if isinstance(parsed, str):
            spans[path] = (parsed, position, end)
        return end

    if whitespace(value(0, ())) != len(text):
        raise ValueError("trailing JSON data")
    return spans


def _cpe_cookie_match_offsets(data: bytes) -> set[int]:
    """Find only unambiguous cookie-pattern spans in SPDX CPE product names."""
    try:
        text = data.decode("utf-8")
        document = json.loads(text, object_pairs_hook=_json_object_without_duplicates)
        string_spans = _json_string_spans(text)
    except (UnicodeDecodeError, ValueError):
        return set()
    if not isinstance(document, dict) or not isinstance(document.get("packages"), list):
        return set()

    offsets: set[int] = set()
    for package_index, package in enumerate(document["packages"]):
        if not isinstance(package, dict) or not isinstance(package.get("externalRefs"), list):
            continue
        for reference_index, reference in enumerate(package["externalRefs"]):
            if not isinstance(reference, dict) or reference.get("referenceType") != "cpe23Type":
                continue
            locator = reference.get("referenceLocator")
            if (
                not isinstance(locator, str)
                or not locator.startswith("cpe:2.3:")
                or "\\" in locator
            ):
                continue

            # CPE escapes delimiters with a backslash. Only plain product suffixes
            # are exempt; escaped or otherwise ambiguous forms remain detectable.
            components: list[str] = []
            component: list[str] = []
            escaped = False
            for char in locator[len("cpe:2.3:"):]:
                if escaped:
                    component.extend(("\\", char))
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == ":":
                    components.append("".join(component))
                    component.clear()
                else:
                    component.append(char)
            if escaped:
                continue
            components.append("".join(component))
            if (
                len(components) != 11
                or components[0] not in {"a", "o", "h"}
                or not components[1]
                or not components[2]
            ):
                continue
            product = components[2]
            suffix = next(
                (value for value in ("-set-cookie", "-cookie") if product.endswith(value)),
                None,
            )
            if suffix is None:
                continue

            span = string_spans.get(("packages", package_index, "externalRefs", reference_index, "referenceLocator"))
            if span is None or span[0] != locator or "\\" in text[span[1] : span[2]]:
                continue
            token = text[span[1] : span[2]].encode("utf-8")
            token_offset = len(text[: span[1]].encode("utf-8"))
            if data.count(token) != 1:
                continue
            pattern_offset = (
                token_offset
                + 1
                + len("cpe:2.3:".encode())
                + sum(len(item.encode("utf-8")) + 1 for item in components[:2])
                + len(product[: -len(suffix)].encode("utf-8"))
                + suffix.index("cookie")
            )
            offsets.add(pattern_offset)
    return offsets


def _tree_match_counts(data: bytes, environ: Mapping[str, str], file_id: str) -> dict[str, int]:
    counts = sensitive_match_counts(data, environ)
    if file_id != "frontend_sbom" or "cookie_header" not in counts:
        return counts
    exempt = _cpe_cookie_match_offsets(data)
    # Mask only the proven metadata trigger, then rescan so a later real header
    # on the same line is still visible to the intentionally broad pattern.
    scanned = bytearray(data)
    for offset in exempt:
        scanned[offset : offset + len(b"cookie")] = b"xxxxxx"
    remaining = len(SENSITIVE_PATTERNS[1].findall(scanned))
    if remaining:
        counts["cookie_header"] = remaining
    else:
        counts.pop("cookie_header", None)
    return counts


def append_safe_match_summary(
    path: Path, service: str, phase: str, counts: Mapping[str, int]
) -> None:
    categories = ", ".join(f"`{name}` ({count})" for name, count in sorted(counts.items()))
    with path.open("a", encoding="utf-8") as summary:
        summary.write(f"| `{phase}` | `{service}` | {categories} |\n")


def append_safe_jsonl_summary(
    path: Path, service: str, phase: str, counts: Mapping[str, int]
) -> None:
    rows = counts or {"no_match": 0}
    with path.open("a", encoding="utf-8") as summary:
        for category, count in sorted(rows.items()):
            summary.write(json.dumps({
                "service": service,
                "phase": phase,
                "category": category,
                "count": count,
                "redaction_result": "redacted" if counts else "no_match",
            }, sort_keys=True) + "\n")


def redact_bytes(data: bytes, secrets: Sequence[bytes]) -> tuple[bytes, bool]:
    """Return redacted bytes and whether any configured secret was present."""
    # bytes.replace treats the secret literally (including regex/sed syntax,
    # backslashes, and newlines); longest-first also handles overlapping values.
    secrets = tuple(secret for secret in set(secrets) if secret)
    found = any(secret in data for secret in secrets)
    for secret in sorted(secrets, key=len, reverse=True):
        data = data.replace(secret, REDACTED)
    for pattern in SENSITIVE_PATTERNS:
        if pattern.search(data):
            found = True
            if pattern.groups:
                data = pattern.sub(lambda match: match.group(1) + REDACTED, data)
            else:
                data = pattern.sub(REDACTED, data)
    return data, found


def tree_contains_secret(root: Path, secrets: Sequence[bytes]) -> bool:
    if root.is_symlink() or not root.is_dir():
        raise OSError("evidence directory is missing")

    def raise_walk_error(error: OSError) -> None:
        raise error

    for directory, subdirectories, filenames in os.walk(
        root, onerror=raise_walk_error, followlinks=False
    ):
        directory_path = Path(directory)
        for name in subdirectories + filenames:
            if (directory_path / name).is_symlink():
                raise OSError("evidence tree contains a symbolic link")
        for name in filenames:
            data = (directory_path / name).read_bytes()
            file_id = evidence_file_id((directory_path / name).relative_to(root))
            if any(secret and secret in data for secret in secrets) or _tree_match_counts(
                data, {}, file_id
            ):
                return True
    return False


EVIDENCE_FILE_IDS = {
    "archive-image-identity.json": "archive_image_identity",
    "buildkit-metadata.json": "buildkit_metadata",
    "pilot-image.spdx.json": "runtime_sbom",
    "trivy-all-severities.json": "trivy_all_report",
    "trivy-policy.json": "trivy_policy_report",
    "trivy-version.txt": "trivy_version",
    "frontend-production.spdx.json": "frontend_sbom",
    "frontend-production-audit.json": "frontend_audit",
    "cargo-deny-policy.txt": "cargo_deny_report",
    "cargo-deny-version.txt": "cargo_deny_version",
    "pilot-identity.env": "pilot_identity",
    "source-sha.txt": "source_metadata",
    "source-status.txt": "source_metadata",
    "security-evidence.env": "security_metadata",
    "security-sanity.env": "security_sanity",
    "evidence-collection.env": "evidence_collection_metadata",
    "evidence-collection-status.env": "evidence_collection_metadata",
    "compose-logs.txt": "compose_logs",
    "compose-ps.txt": "compose_status",
    "health-live.json": "health_live",
    "health-ready-final.json": "readiness_final",
    "compose-config.sha256": "compose_checksum",
    "canonical-smoke.env": "canonical_acceptance",
    "clean-install.env": "canonical_acceptance",
    "restore-persistence.env": "backup_restore",
    "ui-playwright-results.json": "browser_acceptance",
    "ui-index.html": "browser_acceptance",
    "disabled-user-auth-playwright-results.json": "browser_acceptance",
    "ui.env": "browser_acceptance",
    "runtime-db-negative.txt": "runtime_database",
    "backup.env": "backup_restore",
    "backup.log": "backup_restore",
    "restore.env": "backup_restore",
    "restore.log": "backup_restore",
    "rollback-restore.env": "upgrade_rollback",
    "upgrade.env": "upgrade_rollback",
    "upgrade-backup.env": "upgrade_rollback",
    "rollback.env": "upgrade_rollback",
    "migration.env": "upgrade_rollback",
    "migration.log": "upgrade_rollback",
    "migration-failure.env": "upgrade_rollback",
    "migration-failure.log": "upgrade_rollback",
    "frontend-production-lock-input": "frontend_lock_input",
}
EVIDENCE_MATCH_CATEGORIES = {
    *SECRET_ENV_VARS,
    *OPTIONAL_SECRET_ENV_VARS,
    *SENSITIVE_PATTERN_NAMES,
}


def evidence_file_id(relative_path: Path) -> str:
    if relative_path.parts and relative_path.parts[0] == "frontend-production-lock-input":
        return "frontend_lock_input"
    return EVIDENCE_FILE_IDS.get(relative_path.name, "unknown_file")


def scan_evidence_tree(root: Path, environ: Mapping[str, str]) -> dict[str, object]:
    """Return only static filesystem classifications and safe match counts."""
    if missing_secret_names(environ):
        return {"outcome": "MISSING_REQUIRED_CONFIGURATION", "matches": []}
    if root.is_symlink():
        return {"outcome": "SYMBOLIC_LINK", "matches": []}
    if not root.exists() or not root.is_dir():
        return {"outcome": "MISSING_DIRECTORY", "matches": []}

    counts_by_id_and_category: dict[tuple[str, str], int] = {}
    try:
        for directory, subdirectories, filenames in os.walk(
            root, onerror=lambda _: (_ for _ in ()).throw(OSError()), followlinks=False
        ):
            directory_path = Path(directory)
            for name in subdirectories + filenames:
                path = directory_path / name
                if path.is_symlink():
                    return {"outcome": "SYMBOLIC_LINK", "matches": []}
            for name in filenames:
                path = directory_path / name
                if not path.is_file():
                    return {"outcome": "UNSAFE_FILE_TYPE", "matches": []}
                data = path.read_bytes()
                counts = _tree_match_counts(
                    data, environ, evidence_file_id(path.relative_to(root))
                )
                for category, count in sorted(counts.items()):
                    if category not in EVIDENCE_MATCH_CATEGORIES:
                        return {"outcome": "VALIDATION_ERROR", "matches": []}
                    key = (evidence_file_id(path.relative_to(root)), category)
                    counts_by_id_and_category[key] = counts_by_id_and_category.get(key, 0) + count
    except PermissionError:
        return {"outcome": "READ_ERROR", "matches": []}
    except FileNotFoundError:
        return {"outcome": "READ_ERROR", "matches": []}
    except OSError:
        return {"outcome": "READ_ERROR", "matches": []}
    except Exception:
        return {"outcome": "OTHER_FAILURE", "matches": []}
    matches = [
        {"file_id": file_id, "category": category, "count": count}
        for (file_id, category), count in sorted(counts_by_id_and_category.items())
    ]
    return {"outcome": "SENSITIVE_MATCH" if matches else "CLEAN", "matches": matches}


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-all", action="store_true")
    parser.add_argument("--check-tree", type=Path)
    parser.add_argument("--check-tree-diagnostic-json", type=Path)
    parser.add_argument("--match-summary", type=Path)
    parser.add_argument("--jsonl-summary", type=Path)
    parser.add_argument("--service")
    parser.add_argument("--phase")
    args = parser.parse_args(argv)

    if (args.match_summary is not None or args.jsonl_summary is not None) and (
        args.service not in PILOT_LOG_SERVICES or args.phase not in PILOT_LOG_PHASES
    ):
        print("Pilot match summary requires an allowlisted service and phase.", file=sys.stderr)
        return 2

    environ = os.environ
    secrets = secret_values(environ)
    if args.require_all and missing_secret_names(environ):
        if args.check_tree_diagnostic_json is not None:
            args.check_tree_diagnostic_json.write_text(
                json.dumps({"outcome": "MISSING_REQUIRED_CONFIGURATION", "matches": []}) + "\n",
                encoding="utf-8",
            )
        print("Pilot evidence redaction is missing required secret values.", file=sys.stderr)
        return 2

    try:
        if args.check_tree is not None:
            if args.check_tree_diagnostic_json is not None:
                tree_result = scan_evidence_tree(args.check_tree, environ)
                args.check_tree_diagnostic_json.write_text(
                    json.dumps(tree_result, sort_keys=True) + "\n", encoding="utf-8"
                )
                found = tree_result["outcome"] == "SENSITIVE_MATCH"
                if not found and tree_result["outcome"] != "CLEAN":
                    raise OSError("evidence tree diagnostic classification failed")
                match_kinds = ("evidence_tree_credential",) if found else ()
            else:
                found = tree_contains_secret(args.check_tree, secrets)
                match_kinds = ("evidence_tree_credential",) if found else ()
        else:
            data = sys.stdin.buffer.read()
            match_kinds = sensitive_match_kinds(data, environ)
            match_counts = sensitive_match_counts(data, environ)
            data, found = redact_bytes(data, secrets)
            sys.stdout.buffer.write(data)
            if args.jsonl_summary is not None:
                append_safe_jsonl_summary(
                    args.jsonl_summary, args.service, args.phase, match_counts
                )
            if found and args.match_summary is not None:
                append_safe_match_summary(
                    args.match_summary, args.service, args.phase, match_counts
                )
    except Exception:
        # Exception details may contain input data, including the secret itself.
        print("Pilot evidence redaction or verification failed.", file=sys.stderr)
        return 2

    if found:
        kinds = ", ".join(match_kinds) or "credential_pattern"
        print(
            "Sensitive log content was redacted (match types: " + kinds + ").",
            file=sys.stderr,
        )
        return SECRET_FOUND
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
