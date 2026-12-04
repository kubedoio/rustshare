#!/usr/bin/env python3
"""Core-only release installation must neither require nor start Chat."""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


class CoreInstallTests(unittest.TestCase):
    def test_qualification_overlay_remains_inside_recovery_trust_boundary(self):
        workflow = (Path(__file__).parents[1] / ".github/workflows/candidate-install.yml").read_text()
        paths = [line.split("export ELEMBRA_COMPOSE_EXTRA_FILE=", 1)[1].strip()
                 for line in workflow.splitlines() if "export ELEMBRA_COMPOSE_EXTRA_FILE=" in line]
        self.assertTrue(paths)
        for path in paths:
            self.assertTrue(Path(path.replace("${GITHUB_WORKSPACE}", "/qualification")).is_relative_to("/qualification/source"))

    def test_core_release_and_chat_validation(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "scripts").mkdir()
            (root / "config").mkdir()
            (root / "bin").mkdir()
            shutil.copy(Path(__file__).with_name("elembra.sh"), root / "scripts/elembra.sh")
            (root / "scripts/docker-project-safety.sh").write_text("")
            (root / "scripts/pre-flight.sh").write_text("#!/bin/sh\nexit 0\n")
            (root / "scripts/pre-flight.sh").chmod(0o755)
            (root / "config/buzz-compatibility.env").write_text("")
            (root / ".env.example").write_text("")
            (root / "bin/docker").write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$CALLS"\n')
            (root / "bin/docker").chmod(0o755)
            env = dict(os.environ, PATH=str(root / "bin") + ":" + os.environ["PATH"], CALLS=str(root / "calls"), RUSTSHARE_BACKEND_IMAGE="registry.example/backend@sha256:" + "a" * 64)
            command = ["bash", str(root / "scripts/elembra.sh")]
            subprocess.run(command + ["init", "--release", "--core-only"], env=env, check=True, capture_output=True)
            subprocess.run(command + ["up"], env=env, check=True, capture_output=True)
            calls = (root / "calls").read_text()
            self.assertIn("up -d postgres rustfs backend nginx", calls)
            self.assertNotIn("--profile chat", calls)
            self.assertNotIn("docker-compose.alpha.yml", calls)
            self.assertNotIn("docker-compose.dogfood.yml", calls)
            self.assertNotIn("--build", calls)
            self.assertNotEqual(subprocess.run(command + ["init", "--release", "--with-chat"], env=env, capture_output=True).returncode, 0)
            self.assertNotEqual(subprocess.run(command + ["init", "--core-only", "--with-chat"], env=env, capture_output=True).returncode, 0)


if __name__ == "__main__":
    unittest.main()
