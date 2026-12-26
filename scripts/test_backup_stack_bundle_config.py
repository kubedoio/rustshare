#!/usr/bin/env python3
"""Exercise backup config snapshots against release-bundle file layouts."""

import os
import pathlib
import subprocess
import tempfile
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]


class BackupStackBundleConfigTests(unittest.TestCase):
    def test_release_bundle_without_optional_compose_files_is_backed_up(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            project = root / "release-bundle"
            bindir = root / "bin"
            project.mkdir()
            bindir.mkdir()
            for name in (
                "docker-compose.yml",
                "docker-compose.prod.yml",
                "docker-compose.alpha.yml",
                "docker-compose.dogfood.yml",
                "docker-compose.pilot.yml",
                "README.md",
            ):
                (project / name).write_text("fixture\n", encoding="utf-8")
            for name in ("docker", "scripts", "config", "docs"):
                (project / name).mkdir()
            (project / "config/buzz-compatibility.env").write_text("fixture=1\n", encoding="utf-8")
            (project / "docs/PRODUCTION_READINESS.md").write_text("fixture\n", encoding="utf-8")
            (project / "scripts/backup-stack.sh").write_text(
                (ROOT / "scripts/backup-stack.sh").read_text(encoding="utf-8"),
                encoding="utf-8",
            )
            (project / "scripts/backup-stack.sh").chmod(0o755)
            docker = bindir / "docker"
            docker.write_text(
                "#!/usr/bin/env bash\n"
                "if [[ \"$1\" == run ]]; then printf snapshot; exit 0; fi\n"
                "if [[ \"$1\" == inspect ]]; then printf 'fixture-volume\\n'; exit 0; fi\n"
                "if [[ \"$1\" == compose && \"$*\" == *'ps --services'* ]]; then printf 'postgres\\nrustfs\\nbuzz-postgres\\nbuzz-rustfs\\n'; exit 0; fi\n"
                "if [[ \"$1\" == compose && \"$*\" == *'ps -q'* ]]; then printf 'fixture-container\\n'; exit 0; fi\n"
                "if [[ \"$1\" == compose && \"$*\" == *' exec '* ]]; then printf sql; exit 0; fi\n"
                "exit 97\n",
                encoding="utf-8",
            )
            docker.chmod(0o755)

            result = subprocess.run(
                [str(project / "scripts/backup-stack.sh"), str(root / "backups")],
                env=os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}"},
                capture_output=True,
                text=True,
                check=False,
            )

            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            backup_dir = next((root / "backups").iterdir())
            self.assertFalse((backup_dir / "buzz-postgres.sql.gz").exists())
            self.assertFalse((backup_dir / "buzz-rustfs-data.tar.gz").exists())
            config_archive = backup_dir / "config.tar.gz"
            listing = subprocess.run(
                ["tar", "-tzf", str(config_archive)], capture_output=True, text=True, check=True
            ).stdout.splitlines()
            self.assertIn("docker-compose.yml", listing)
            self.assertNotIn("docker-compose.fws-candidate.yml", listing)
            self.assertNotIn("docker-compose.dev.yml", listing)
            self.assertNotIn(".elembra/fws-candidate.yml", listing)

            for name in ("docker-compose.fws-candidate.yml", "docker-compose.dev.yml"):
                (project / name).write_text("optional fixture\n", encoding="utf-8")
            (project / ".elembra").mkdir()
            (project / ".elembra/fws-candidate.yml").write_text(
                "host override fixture\n", encoding="utf-8"
            )
            present_result = subprocess.run(
                [str(project / "scripts/backup-stack.sh"), "--with-chat", str(root / "backups-with-optional")],
                env=os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}"},
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(present_result.returncode, 0, present_result.stdout + present_result.stderr)
            present_backup_dir = next((root / "backups-with-optional").iterdir())
            self.assertTrue((present_backup_dir / "buzz-postgres.sql.gz").exists())
            self.assertTrue((present_backup_dir / "buzz-rustfs-data.tar.gz").exists())
            present_archive = present_backup_dir / "config.tar.gz"
            present_listing = subprocess.run(
                ["tar", "-tzf", str(present_archive)], capture_output=True, text=True, check=True
            ).stdout.splitlines()
            self.assertIn("docker-compose.fws-candidate.yml", present_listing)
            self.assertIn("docker-compose.dev.yml", present_listing)
            self.assertIn(".elembra/fws-candidate.yml", present_listing)


if __name__ == "__main__":
    unittest.main()
