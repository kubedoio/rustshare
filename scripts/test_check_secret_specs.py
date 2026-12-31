#!/usr/bin/env python3
"""Tests for the preflight mirror of the Rust machine-secret policy."""

from __future__ import annotations

import base64
import secrets
import subprocess
import tempfile
import unittest
from pathlib import Path

import check_secret_specs as policy

ROOT = Path(__file__).resolve().parents[1]


class SecretPolicyTests(unittest.TestCase):
    def test_token_length_denylist_and_entropy_match_policy(self) -> None:
        self.assertEqual(policy.validate("x" * 31), "TooShort")
        self.assertIsNone(policy.validate("0123456789abcdef0123456789abcdef"))
        for prefix in policy.PLACEHOLDERS:
            self.assertEqual(policy.validate(prefix.upper() + "0" * 32), "Placeholder")
        for value in ("a" * 64, "ab" * 20):
            self.assertEqual(policy.validate(value), "LowEntropy")

    def test_key_decode_length_and_uniform_byte_checks(self) -> None:
        self.assertEqual(policy.validate("!" * 44, "key"), "InvalidKey")
        self.assertEqual(policy.validate(base64.b64encode(bytes(31)).decode(), "key"), "InvalidKey")
        self.assertEqual(policy.validate(base64.b64encode(bytes([5]) * 32).decode(), "key"), "InvalidKey")
        encoded = base64.b64encode(bytes(range(32))).decode()
        self.assertIsNone(policy.validate(encoded, "key"))
        alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        noncanonical = encoded[:-2] + alphabet[alphabet.index(encoded[-2]) + 1] + "="
        self.assertEqual(policy.validate(noncanonical, "key"), "InvalidKey")

    def test_reuse_reports_names_and_allows_only_rustfs_alias(self) -> None:
        token = "0123456789abcdef0123456789abcdef"
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / ".env"
            env.write_text(
                "JWT_SECRET=" + token + "\n"
                "RUSTSHARE_CHAT_WEBHOOK_SECRET=" + token + "\n"
                "RUSTFS_ROOT_PASSWORD=" + token + "\n"
                "AWS_SECRET_ACCESS_KEY=" + token + "\n",
                encoding="utf-8",
            )
            problems = policy.check_env(env, allow_missing=True)
        self.assertEqual(
            problems,
            ["JWT_SECRET: Reused", "RUSTSHARE_CHAT_WEBHOOK_SECRET: Reused", "AWS_SECRET_ACCESS_KEY: Reused"],
        )
        self.assertFalse(any(token in problem for problem in problems))

    def test_derived_aws_secret_may_match_rustfs_password(self) -> None:
        token = "0123456789abcdef0123456789abcdef"
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / ".env"
            env.write_text(
                "RUSTFS_ROOT_PASSWORD=" + token + "\n"
                "AWS_SECRET_ACCESS_KEY=" + token + "\n",
                encoding="utf-8",
            )
            self.assertEqual(policy.check_env(env, allow_missing=True), [])

    def test_buzz_compose_secret_aliases_are_validated(self) -> None:
        service_key = "0123456789abcdef0123456789abcdef"
        relay_key = "abcdef0123456789fedcba9876543210"
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / ".env"
            env.write_text(
                "RUSTSHARE_CHAT_AUTHORITY=buzz\n"
                f"BUZZ_SERVICE_SK={service_key}\n"
                f"BUZZ_RELAY_PRIVATE_KEY={relay_key}\n",
                encoding="utf-8",
            )
            self.assertEqual(policy.check_env(env, allow_missing=True), [])
            env.write_text(
                env.read_text(encoding="utf-8") + f"RUSTSHARE_CHAT_BRIDGE_SECRET_KEY={service_key}\n",
                encoding="utf-8",
            )
            self.assertEqual(policy.check_env(env, allow_missing=True), [])
            env.write_text(
                env.read_text(encoding="utf-8").replace(f"BUZZ_RELAY_PRIVATE_KEY={relay_key}", f"BUZZ_RELAY_PRIVATE_KEY={service_key}"),
                encoding="utf-8",
            )
            self.assertEqual(
                policy.check_env(env, allow_missing=True),
                [
                    "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY: Reused",
                    "BUZZ_SERVICE_SK: Reused",
                    "BUZZ_RELAY_PRIVATE_KEY: Reused",
                ],
            )

    def test_configured_bridge_key_is_validated_with_local_authority(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / ".env"
            env.write_text(
                "RUSTSHARE_CHAT_AUTHORITY=local\n"
                "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY=weak\n",
                encoding="utf-8",
            )
            self.assertIn(
                "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY: TooShort",
                policy.check_env(env, allow_missing=True),
            )

    def test_reuse_matches_rust_when_one_duplicate_has_invalid_key_encoding(self) -> None:
        token = "0123456789abcdef0123456789abcdef"
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / ".env"
            env.write_text(
                "JWT_SECRET=" + token + "\n"
                "RUSTSHARE_SECRET_ENCRYPTION_KEY=" + token + "\n",
                encoding="utf-8",
            )
            self.assertEqual(
                set(policy.check_env(env, allow_missing=True)),
                {"RUSTSHARE_SECRET_ENCRYPTION_KEY: InvalidKey", "JWT_SECRET: Reused"},
            )

    def test_optional_values_are_checked_only_when_configured_and_modes_fail_closed(self) -> None:
        token = "0123456789abcdef0123456789abcdef"
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / ".env"
            env.write_text("JWT_SECRET=" + token + "\n", encoding="utf-8")
            self.assertEqual(policy.check_env(env, allow_missing=True), [])
            env.write_text(
                "JWT_SECRET=" + token + "\nRUSTSHARE_CHAT_AUTHORITY=buzz\n",
                encoding="utf-8",
            )
            self.assertIn("RUSTSHARE_CHAT_BRIDGE_SECRET_KEY: missing", policy.check_env(env, False))
            env.write_text(
                "JWT_SECRET=" + token + "\nRUSTSHARE_MEMORY_EXECUTION_MODE=external\n",
                encoding="utf-8",
            )
            self.assertIn("RUSTSHARE_MEMORY_WORKER_SECRET: missing", policy.check_env(env, False))

    def test_rust_placeholder_drift_is_detected(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            rust = Path(directory) / "secret_policy.rs"
            rust.write_text(
                'const PLACEHOLDERS: &[&str] = &["change-me", "unexpected"];\n',
                encoding="utf-8",
            )
            result = subprocess.run(
                ["python3", str(ROOT / "scripts/check_secret_specs.py"), "check-rust-placeholders", str(rust)],
                capture_output=True,
                text=True,
                check=False,
            )
        self.assertEqual(result.returncode, 1)
        self.assertIn("placeholder list differs", result.stderr)

    def test_shell_and_python_secret_inventories_match(self) -> None:
        source = (ROOT / "scripts/pre-flight.sh").read_text(encoding="utf-8")
        block = source.split("SECRET_SPECS=(", 1)[1].split("\n)", 1)[0]
        machine_names = {
            fields[0]
            for line in block.splitlines()
            if line.lstrip().startswith('"') and "|" in line
            for fields in [line.strip().strip('"').split("|")]
            if fields[1] in {"secret", "optional_secret"}
        }
        self.assertEqual(
            machine_names,
            set(policy.SECRET_SPECS) - {"AWS_SESSION_TOKEN"},
        )

    def test_rust_server_token_inventory_drift_is_detected(self) -> None:
        expected = tuple(
            name for name, (kind, _) in policy.SECRET_SPECS.items() if kind == "token"
        ) + ("AWS_SESSION_TOKEN",)
        with tempfile.TemporaryDirectory() as directory:
            rust = Path(directory) / "secret_config.rs"
            rust.write_text(
                "const SERVER_TOKENS: &[&str] = &[" + ", ".join(f'"{name}"' for name in expected[:-1]) + "];\n",
                encoding="utf-8",
            )
            result = subprocess.run(
                ["python3", str(ROOT / "scripts/check_secret_specs.py"), "check-rust-server-tokens", str(rust)],
                capture_output=True,
                text=True,
                check=False,
            )
        self.assertEqual(result.returncode, 1)
        self.assertIn("inventory differs", result.stderr)

    def test_direct_runtime_secret_reads_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for package in ("backend/server/src", "backend/crates/storage/src"):
                (root / package).mkdir(parents=True)
            (root / "backend/server/src/config.rs").write_text(
                'let secret = std::env::var("JWT_SECRET");\n'
                '#[cfg(test)]\nmod tests {\n let _ = std::env::var("METRICS_API_TOKEN");\n}\n',
                encoding="utf-8",
            )
            (root / "backend/crates/storage/src/object_store.rs").write_text(
                'let secret = std::env::var_os(\n    "AWS_SECRET_ACCESS_KEY"\n);\n',
                encoding="utf-8",
            )
            self.assertEqual(
                policy.direct_secret_env_reads(root),
                [
                    "backend/server/src/config.rs:1: JWT_SECRET",
                    "backend/crates/storage/src/object_store.rs:1: AWS_SECRET_ACCESS_KEY",
                ],
            )

    def test_real_rust_token_list_matches_when_available(self) -> None:
        rust = ROOT / "backend/server/src/secret_config.rs"
        if not rust.exists():
            self.skipTest("Rust startup inventory lands in the sibling policy worktree")
        self.assertEqual(
            set(policy.rust_string_list(rust, "SERVER_TOKENS")),
            {
                name
                for name, (kind, _) in policy.SECRET_SPECS.items()
                if kind == "token"
            }
            | {"AWS_SESSION_TOKEN"},
        )

    def test_real_rust_placeholder_list_matches_when_available(self) -> None:
        rust = ROOT / "backend/crates/crypto/src/secret_policy.rs"
        if not rust.exists():
            self.skipTest("Rust policy lands in the sibling policy worktree")
        self.assertEqual(policy.placeholders_in_rust(rust), policy.PLACEHOLDERS)

    def test_disposable_preflight_generates_missing_and_preserves_invalid(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            copy = Path(directory) / "repo"
            (copy / "scripts").mkdir(parents=True)
            for name in ("pre-flight.sh", "check_secret_specs.py"):
                (copy / "scripts" / name).write_bytes((ROOT / "scripts" / name).read_bytes())
            (copy / ".env.example").write_bytes((ROOT / ".env.example").read_bytes())
            generated = subprocess.run(
                ["bash", str(copy / "scripts/pre-flight.sh")],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(generated.returncode, 0, generated.stderr)
            values = policy.read_env(copy / ".env")
            self.assertEqual(values["RUST_LOG"], "info")
            for name in ("JWT_SECRET", "RUSTSHARE_SECRET_ENCRYPTION_KEY", "RUSTSHARE_CHAT_WEBHOOK_SECRET"):
                self.assertIsNone(policy.validate(values[name], policy.SECRET_SPECS[name][0]))
            for name in ("RUSTSHARE_DEMO_VIEWER_PASSWORD", "BUZZ_POSTGRES_PASSWORD", "BUZZ_RUSTFS_ACCESS_KEY", "BUZZ_RUSTFS_SECRET_KEY"):
                self.assertFalse(values.get(name))
            for name in ("JWT_SECRET", "RUSTSHARE_SECRET_ENCRYPTION_KEY", "RUSTSHARE_CHAT_WEBHOOK_SECRET"):
                self.assertNotIn(values[name], generated.stdout + generated.stderr)

            unused_bridge = secrets.token_hex(32)
            with (copy / ".env").open("a", encoding="utf-8") as env:
                env.write("RUSTSHARE_CHAT_BRIDGE_SECRET_KEY=" + unused_bridge + "\n")
            local = subprocess.run(
                ["bash", str(copy / "scripts/pre-flight.sh")],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(local.returncode, 0, local.stderr)
            self.assertEqual(policy.read_env(copy / ".env")["RUSTSHARE_CHAT_BRIDGE_SECRET_KEY"], unused_bridge)
            env_contents = (copy / ".env").read_text(encoding="utf-8")
            (copy / ".env").write_text(
                env_contents.replace("RUSTSHARE_CHAT_BRIDGE_SECRET_KEY=" + unused_bridge, "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY="),
                encoding="utf-8",
            )

            with (copy / ".env").open("a", encoding="utf-8") as env:
                env.write("RUSTSHARE_CHAT_AUTHORITY=buzz\nRUSTSHARE_MEMORY_EXECUTION_MODE=external\nELEMBRA_CORE_ONLY=false\n")
            enabled = subprocess.run(
                ["bash", str(copy / "scripts/pre-flight.sh")],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(enabled.returncode, 0, enabled.stderr)
            values = policy.read_env(copy / ".env")
            for name in ("RUSTSHARE_CHAT_BRIDGE_SECRET_KEY", "RUSTSHARE_MEMORY_WORKER_SECRET"):
                self.assertIsNone(policy.validate(values[name], "token"))
            for name in ("BUZZ_POSTGRES_PASSWORD", "BUZZ_RUSTFS_ACCESS_KEY", "BUZZ_RUSTFS_SECRET_KEY"):
                self.assertGreaterEqual(len(values[name]), 16 if name != "BUZZ_RUSTFS_ACCESS_KEY" else 4)
                self.assertNotIn(values[name], enabled.stdout + enabled.stderr)
            for name in ("RUSTSHARE_CHAT_BRIDGE_SECRET_KEY", "RUSTSHARE_MEMORY_WORKER_SECRET"):
                self.assertNotIn(values[name], enabled.stdout + enabled.stderr)

            (copy / ".env").write_text("JWT_SECRET=" + "x" * 31 + "\n", encoding="utf-8")
            invalid = subprocess.run(
                ["bash", str(copy / "scripts/pre-flight.sh")],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(invalid.returncode, 1)
            self.assertEqual(policy.read_env(copy / ".env")["JWT_SECRET"], "x" * 31)
            self.assertNotIn("x" * 31, invalid.stdout + invalid.stderr)


if __name__ == "__main__":
    unittest.main()
