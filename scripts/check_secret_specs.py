#!/usr/bin/env python3
"""Mirror the Rust machine-secret policy for deployment preflight checks."""

from __future__ import annotations

import argparse
import base64
import binascii
import math
import re
import sys
from collections import Counter
from pathlib import Path

PLACEHOLDERS = (
    "change-me",
    "changeme",
    "change-this-secret",
    "dev-secret",
    "ci-pilot-secret",
    "rustfsadmin",
    "buzz_dev",
)

# Keep this inventory aligned with the variables wired to SecretPolicy.
SECRET_SPECS = {
    "JWT_SECRET": ("token", True),
    "RUSTSHARE_SECRET_ENCRYPTION_KEY": ("key", True),
    "RUSTSHARE_CHAT_WEBHOOK_SECRET": ("token", True),
    "OIDC_CLIENT_SECRET": ("token", False),
    "OIDC_MOBILE_CLIENT_SECRET": ("token", False),
    "RUSTSHARE_CALENDAR_GOOGLE_CLIENT_SECRET": ("token", False),
    "RUSTSHARE_CALENDAR_MICROSOFT_CLIENT_SECRET": ("token", False),
    "ELEMBRA_LLM_API_KEY": ("token", False),
    "RUSTSHARE_SCIM_BEARER_TOKEN": ("token", False),
    "AWS_SECRET_ACCESS_KEY": ("token", False),
    "AWS_SESSION_TOKEN": ("external_token", False),
    "METRICS_API_TOKEN": ("token", False),
    "RUSTSHARE_MEMORY_WORKER_SECRET": ("token", False),
    "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY": ("token", False),
    "BUZZ_SERVICE_SK": ("external_token", False),
    "BUZZ_RELAY_PRIVATE_KEY": ("external_token", False),
}

# The preflight script derives this AWS credential from the RustFS root password.
ALLOWED_REUSE = frozenset({
    frozenset({"AWS_SECRET_ACCESS_KEY", "RUSTFS_ROOT_PASSWORD"}),
    frozenset({"BUZZ_SERVICE_SK", "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY"}),
})


def validate(value: str, kind: str = "token") -> str | None:
    """Return the Rust SecretViolation name, or None when accepted."""
    value = value.strip()
    if len(value) < 32:
        return "TooShort"
    if any(value[: len(prefix)].casefold() == prefix.casefold() for prefix in PLACEHOLDERS):
        return "Placeholder"

    if kind == "key":
        try:
            decoded = base64.b64decode(value, validate=True)
        except (binascii.Error, ValueError):
            return "InvalidKey"
        if (
            base64.b64encode(decoded).decode("ascii") != value
            or len(decoded) != 32
            or all(byte == decoded[0] for byte in decoded)
        ):
            return "InvalidKey"

    counts = Counter(value.encode("utf-8"))
    entropy_bits = sum(n * math.log2(len(value.encode("utf-8")) / n) for n in counts.values())
    classes = {
        "lower" if "a" <= char <= "z" else
        "upper" if "A" <= char <= "Z" else
        "digit" if "0" <= char <= "9" else "other"
        for char in value
    }
    if len(classes) < 3 and entropy_bits < 128.0:
        return "LowEntropy"
    return None


def read_env(path: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line or line.lstrip().startswith("#") or "=" not in line:
            continue
        name, value = line.split("=", 1)
        name = name.strip()
        value = value.strip()
        if len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
            value = value[1:-1]
        else:
            value = re.sub(r"\s+#.*$", "", value).rstrip()
        values[name] = value
    return values


def check_env(path: Path, allow_missing: bool) -> list[str]:
    values = read_env(path)
    problems: list[str] = []
    configured: list[tuple[str, str, bool]] = []
    required_names = {name for name, (_, required) in SECRET_SPECS.items() if required}
    chat_bridge_enabled = values.get("RUSTSHARE_CHAT_AUTHORITY", "local").strip() == "buzz"
    if chat_bridge_enabled and not values.get("BUZZ_SERVICE_SK", "").strip():
        required_names.add("RUSTSHARE_CHAT_BRIDGE_SECRET_KEY")
    if values.get("RUSTSHARE_MEMORY_EXECUTION_MODE", "").strip().casefold() == "external":
        required_names.add("RUSTSHARE_MEMORY_WORKER_SECRET")
    for name, (kind, _) in SECRET_SPECS.items():
        if name == "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY" and not chat_bridge_enabled:
            continue
        value = values.get(name, "").strip()
        if not value:
            if name in required_names and not allow_missing:
                problems.append(f"{name}: missing")
            continue
        reason = validate(value, "token" if kind == "external_token" else kind)
        if reason:
            problems.append(f"{name}: {reason}")
        configured.append((name, value, reason is None))

    for name, value, valid in configured:
        if valid and any(
            name != other and value == candidate and frozenset({name, other}) not in ALLOWED_REUSE
            for other, candidate, _ in configured
        ):
            problems.append(f"{name}: Reused")
    return list(dict.fromkeys(problems))


def placeholders_in_rust(path: Path) -> tuple[str, ...]:
    source = path.read_text(encoding="utf-8")
    match = re.search(r"const PLACEHOLDERS: &\[&str\] = &\[(.*?)\];", source, re.S)
    if not match:
        raise ValueError("Rust PLACEHOLDERS list not found")
    return tuple(re.findall(r'"([^"\\]*)"', match.group(1)))


def rust_string_list(path: Path, constant: str) -> tuple[str, ...]:
    source = path.read_text(encoding="utf-8")
    match = re.search(rf"const {re.escape(constant)}: &\[&str\] = &\[(.*?)\];", source, re.S)
    if not match:
        raise ValueError(f"Rust {constant} list not found")
    return tuple(re.findall(r'"([^"\\]*)"', match.group(1)))


def direct_secret_env_reads(root: Path) -> list[str]:
    """Find runtime reads that bypass the shared _FILE-aware helper."""
    names = tuple(name for name, (kind, _) in SECRET_SPECS.items() if kind == "token") + (
        "AWS_SESSION_TOKEN",
        "RUSTSHARE_SECRET_ENCRYPTION_KEY",
    )
    findings: list[str] = []
    pattern = re.compile(
        r"(?:std\s*::\s*)?env\s*::\s*var(?:_os)?\s*\(\s*\"("
        + "|".join(map(re.escape, names))
        + r")\"",
        re.S,
    )
    for source_root in (root / "backend/server/src", root / "backend/crates"):
        for path in source_root.rglob("*.rs"):
            if path.name == "secret_source.rs" or "tests" in path.parts:
                continue
            source = path.read_text(encoding="utf-8")
            # Unit tests may inspect environment restoration; they do not form
            # a runtime secret-loading path.
            source = re.split(r"\n#\[cfg\(test\)\]\s*mod tests\s*\{", source, maxsplit=1)[0]
            for match in pattern.finditer(source):
                line_number = source.count("\n", 0, match.start()) + 1
                line = source.splitlines()[line_number - 1].lstrip()
                if not line.startswith(("//", "/*", "*")):
                    findings.append(f"{path.relative_to(root)}:{line_number}: {match.group(1)}")
    return findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    check = subparsers.add_parser("check", help="validate configured secrets in an env file")
    check.add_argument("--env-file", required=True, type=Path)
    check.add_argument("--allow-missing", action="store_true")
    drift = subparsers.add_parser("check-rust-placeholders", help="verify the Rust denylist mirror")
    drift.add_argument("rust_file", type=Path)
    tokens = subparsers.add_parser("check-rust-server-tokens", help="verify the Rust token inventory mirror")
    tokens.add_argument("rust_file", type=Path)
    reads = subparsers.add_parser("check-direct-secret-env-reads", help="reject runtime secret reads outside the shared helper")
    reads.add_argument("root", type=Path, nargs="?", default=Path(__file__).resolve().parents[1])
    args = parser.parse_args(argv)

    if args.command == "check-direct-secret-env-reads":
        findings = direct_secret_env_reads(args.root)
        if findings:
            print("Direct secret environment reads must use rustshare_crypto::read_secret:", file=sys.stderr)
            print("\n".join(findings), file=sys.stderr)
            return 1
        return 0

    if args.command in {"check-rust-placeholders", "check-rust-server-tokens"}:
        try:
            if args.command == "check-rust-placeholders":
                rust_values = placeholders_in_rust(args.rust_file)
                expected = PLACEHOLDERS
                message = "Machine-secret placeholder list differs from Rust SecretPolicy"
            else:
                rust_values = rust_string_list(args.rust_file, "SERVER_TOKENS")
                expected = tuple(
                    name for name, (kind, _) in SECRET_SPECS.items() if kind == "token"
                ) + ("AWS_SESSION_TOKEN",)
                message = "Preflight machine-secret inventory differs from Rust SERVER_TOKENS"
        except (OSError, ValueError) as error:
            print(f"Cannot verify Rust placeholder list: {error}", file=sys.stderr)
            return 2
        matches = rust_values == expected
        if args.command == "check-rust-server-tokens":
            matches = len(rust_values) == len(expected) and set(rust_values) == set(expected)
        if not matches:
            print(message, file=sys.stderr)
            return 1
        return 0

    try:
        problems = check_env(args.env_file, args.allow_missing)
    except OSError:
        print("Cannot read configured secrets from env file", file=sys.stderr)
        return 2
    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
