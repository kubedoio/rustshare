import unittest

from check_build_pins import violations


class BuildPins(unittest.TestCase):
    def test_build_inputs(self):
        pin = "rust:1-bookworm@sha256:" + "a" * 64
        for line in ["FROM rust:1", "ARG RUST_BUILDER_IMAGE=rust:1",
                     "FROM ${UNKNOWN}", "RUN npm install", "RUN npm ci",
                     "RUN cargo build --release # --locked",
                     "cargo build && cargo build --locked", "cargo build --locked=false"]:
            with self.subTest(line=line):
                self.assertTrue(list(violations("backend.Dockerfile", line)))
        self.assertTrue(list(violations("release.yml", "container:\n  image: rust:1")))
        self.assertFalse(list(violations("backend.Dockerfile", f"""ARG RUST_BUILDER_IMAGE={pin}
FROM ${{RUST_BUILDER_IMAGE}} AS builder
RUN npm ci --ignore-scripts && cargo build --release --locked
FROM {pin}""")))
