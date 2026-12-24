#!/usr/bin/env python3
"""Offline contract tests for Elembra offsite backup chat/core modes."""

import os
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


class OffsiteBackupModeTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.project = Path(self.tmp.name) / "project"
        scripts = self.project / "scripts"
        scripts.mkdir(parents=True)
        shutil.copy2(ROOT / "scripts/elembra-offsite-backup.sh", scripts / "elembra-offsite-backup.sh")
        (self.project / ".env").write_text("POSTGRES_USER=test\n")
        os.chmod(self.project / ".env", 0o644)

        self.log_dir = Path(self.tmp.name) / "logs"
        self.log_dir.mkdir()
        self.fakebin = Path(self.tmp.name) / "bin"
        self.fakebin.mkdir()
        self.staging = Path(self.tmp.name) / "staging"

        self.write_executable(
            scripts / "backup-stack.sh",
            "#!/usr/bin/env bash\n"
            "set -e\n"
            "printf '%s\\n' \"$@\" > \"${TEST_LOG_DIR}/backup-args\"\n"
            "for arg in \"$@\"; do last=\"${arg}\"; done\n"
            "mkdir -p \"${last}/20261224T000000Z\"\n"
            "touch \"${last}/20261224T000000Z/postgres.sql.gz\"\n",
        )
        self.write_executable(
            scripts / "verify-backup-bundle.sh",
            "#!/usr/bin/env bash\n"
            "printf '%s\\n' \"$*\" >> \"${TEST_LOG_DIR}/verify-calls\"\n",
        )
        self.write_executable(
            self.fakebin / "age",
            "#!/usr/bin/env bash\nset -e\ntee \"${TEST_LOG_DIR}/plain.tar\"\n",
        )
        self.write_executable(
            self.fakebin / "aws",
            "#!/usr/bin/env bash\nprintf '%s\\n' \"$*\" >> \"${TEST_LOG_DIR}/aws-calls\"\nexit 0\n",
        )
        self.write_executable(self.fakebin / "curl", "#!/usr/bin/env bash\nexit 0\n")
        self.write_executable(self.fakebin / "docker", "#!/usr/bin/env bash\nexit 0\n")

        self.env = {
            "PATH": f"{self.fakebin}:/usr/bin:/bin",
            "HOME": self.tmp.name,
            "TEST_LOG_DIR": str(self.log_dir),
            "ELEMBRA_BACKUP_S3_ENDPOINT": "https://s3.example.invalid",
            "ELEMBRA_BACKUP_S3_BUCKET": "elembra-test-bucket",
            "ELEMBRA_BACKUP_AGE_RECIPIENT": "age1test",
            "ELEMBRA_BACKUP_HEARTBEAT_URL": "https://heartbeat.example.invalid/hb",
            "AWS_ACCESS_KEY_ID": "test",
            "AWS_SECRET_ACCESS_KEY": "test",
            "ELEMBRA_BACKUP_STAGING_DIR": str(self.staging),
        }

    @staticmethod
    def write_executable(path, content):
        path.write_text(content)
        path.chmod(0o755)

    def write_chat_files(self):
        (self.project / ".elembra").mkdir(exist_ok=True)
        (self.project / ".elembra/chat.env").write_text("CHAT_SECRET=test\n")
        os.chmod(self.project / ".elembra/chat.env", 0o644)
        (self.project / "config").mkdir(exist_ok=True)
        (self.project / "config/buzz-compatibility.env").write_text("BUZZ_SUPPORTED_IMAGE_TAG=fixture-pin\n")
        os.chmod(self.project / "config/buzz-compatibility.env", 0o644)

    def run_backup(self, include_chat=None):
        env = self.env.copy()
        if include_chat is not None:
            env["ELEMBRA_BACKUP_WITH_CHAT"] = include_chat
        return subprocess.run(
            [str(self.project / "scripts/elembra-offsite-backup.sh")],
            env=env,
            capture_output=True,
            text=True,
        )

    def backup_args(self):
        return (self.log_dir / "backup-args").read_text().splitlines()

    def tar_members(self):
        with tarfile.open(self.log_dir / "plain.tar") as archive:
            return {member.name for member in archive.getmembers()}

    def test_default_requires_chat_env_and_fails_closed(self):
        (self.project / "config").mkdir()
        (self.project / "config/buzz-compatibility.env").write_text("BUZZ_SUPPORTED_IMAGE_TAG=fixture-pin\n")

        result = self.run_backup()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn(".elembra/chat.env", result.stderr)
        self.assertFalse((self.log_dir / "backup-args").exists())
        self.assertFalse((self.log_dir / "aws-calls").exists())

    def test_default_with_chat_archives_chat_secrets_and_passes_with_chat_flag(self):
        self.write_chat_files()

        result = self.run_backup()

        self.assertEqual(result.returncode, 0, result.stderr)
        args = self.backup_args()
        self.assertEqual(len(args), 2)
        self.assertEqual(args[0], "--with-chat")
        self.assertTrue(args[1].endswith("/bundle"), args)
        self.assertTrue(
            {".env", "config/buzz-compatibility.env", ".elembra/chat.env"}.issubset(self.tar_members())
        )

    def test_archived_secret_files_strip_group_and_other_permissions(self):
        for include_chat in (True, False):
            with self.subTest(include_chat=include_chat):
                if include_chat:
                    self.write_chat_files()
                    secrets = (".env", "config/buzz-compatibility.env", ".elembra/chat.env")
                else:
                    (self.project / ".elembra/chat.env").unlink()
                    (self.project / "config/buzz-compatibility.env").unlink()
                    secrets = (".env",)

                result = self.run_backup(include_chat="true" if include_chat else "false")

                self.assertEqual(result.returncode, 0, result.stderr)
                with tarfile.open(self.log_dir / "plain.tar") as archive:
                    members = {member.name: member for member in archive.getmembers()}
                for secret in secrets:
                    member = members[secret]
                    self.assertEqual(member.mode & 0o077, 0, secret)
                    self.assertNotEqual(member.mode & 0o400, 0, secret)
                for member in members.values():
                    if member.isdir() and member.name.rstrip("/") == "20261224T000000Z":
                        self.assertEqual(member.mode & 0o077, 0, member.name)

    def test_core_only_mode_runs_without_chat_files_and_excludes_chat_secrets(self):
        result = self.run_backup(include_chat="false")

        self.assertEqual(result.returncode, 0, result.stderr)
        args = self.backup_args()
        self.assertEqual(len(args), 1)
        self.assertTrue(args[0].endswith("/bundle"), args)
        members = self.tar_members()
        self.assertIn(".env", members)
        self.assertIn("20261224T000000Z/postgres.sql.gz", members)
        self.assertNotIn(".elembra/chat.env", members)
        self.assertNotIn("config/buzz-compatibility.env", members)

    def test_invalid_chat_flag_rejected_before_any_command(self):
        self.write_chat_files()

        result = self.run_backup(include_chat="yes")

        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertFalse((self.log_dir / "backup-args").exists())
        self.assertFalse((self.log_dir / "aws-calls").exists())


if __name__ == "__main__":
    unittest.main()
