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
OPTIONAL_SECRET_ENV_VARS = ("PILOT_RUNTIME_DB_PASSWORD",)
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
            if any(secret and secret in data for secret in secrets) or any(
                pattern.search(data) for pattern in SENSITIVE_PATTERNS
            ):
                return True
    return False


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-all", action="store_true")
    parser.add_argument("--check-tree", type=Path)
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
        print("Pilot evidence redaction is missing required secret values.", file=sys.stderr)
        return 2

    try:
        if args.check_tree is not None:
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
