#!/usr/bin/env python3
"""Exercise installed-release orchestration with a synthetic bundle and Docker stub."""

import hashlib
import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
BACKEND = "ghcr.io/kubedoio/rustshare-backend@sha256:" + "1" * 64
OBSERVER = "ghcr.io/kubedoio/rustshare-chat-observer@sha256:" + "2" * 64


class InstalledAcceptanceRunnerTest(unittest.TestCase):
    def test_runs_bundle_smoke_restart_backup_and_restore_without_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = root / "bundle"
            scripts = bundle / "scripts"
            scripts.mkdir(parents=True)
            (bundle / "RELEASE-MANIFEST.env").write_text(
                f"VERSION=0.8.1\nSOURCE_COMMIT={'a' * 40}\n"
                f"RUSTSHARE_BACKEND_IMAGE={BACKEND}\nELEMBRA_CHAT_OBSERVER_IMAGE={OBSERVER}\n"
            )
            (bundle / "container-images.txt").write_text(f"{BACKEND}\n{OBSERVER}\n")
            verifier = scripts / "verify-installed-release-bundle.sh"
            verifier.write_text("#!/bin/sh\necho INSTALLED_BUNDLE_VERIFIED=true\n")
            verifier.chmod(0o755)
            marker = root / "calls"
            fake = {
                "elembra.sh": "#!/bin/sh\necho elembra-$1 >>\"$CALLS\"\n",
                "run-beta-smoke.sh": "#!/bin/sh\nif [ -n \"${PILOT_VERIFY_STATE_FILE:-}\" ]; then test -f \"$PILOT_VERIFY_STATE_FILE\"; echo persistence >>\"$CALLS\"; else mkdir -p \"$(dirname \"$PILOT_REPORT_PATH\")\"; : >\"$PILOT_REPORT_PATH\"; echo smoke >>\"$CALLS\"; fi\n",
                "run-installed-group-acceptance.sh": "#!/bin/sh\necho groups >>\"$CALLS\"\n",
                "backup-stack.sh": "#!/bin/sh\nmkdir -p \"$2/backup1\"\necho backup >>\"$CALLS\"\n",
                "verify-backup-bundle.sh": "#!/bin/sh\necho verify-backup >>\"$CALLS\"\n",
                "run-restore-drill.sh": "#!/bin/sh\necho restore >>\"$CALLS\"\n",
            }
            for name, content in fake.items():
                path = scripts / name
                path.write_text(content)
                path.chmod(0o755)
            for name in ("docker-compose.yml", "docker-compose.prod.yml", "docker-compose.alpha.yml", "docker-compose.dogfood.yml", "docker-compose.pilot.yml"):
                (bundle / name).write_text("services: {}\n")
            archive = root / "candidate.tar.gz"
            with tarfile.open(archive, "w:gz") as output:
                output.add(bundle, arcname="release-bundle")
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            (root / "candidate.tar.gz.sha256").write_text(f"{digest}  candidate.tar.gz\n")
            bindir = root / "bin"
            bindir.mkdir()
            docker = bindir / "docker"
            docker.write_text("#!/bin/sh\nexit 0\n")
            docker.chmod(0o755)
            evidence = root / "evidence"
            result = subprocess.run(
                [str(ROOT / "scripts/run-installed-release-acceptance.sh"), str(archive), str(evidence)],
                env=os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}", "CALLS": str(marker)},
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            calls = marker.read_text().splitlines()
            self.assertEqual(calls, ["elembra-init", "elembra-up", "smoke", "persistence", "groups", "backup", "verify-backup", "restore"])
            self.assertIn("INSTALLED_ACCEPTANCE_STATUS=passed", (evidence / "installed-acceptance.env").read_text())
            self.assertNotIn("docker build", (ROOT / "scripts/run-installed-release-acceptance.sh").read_text())

    def test_group_acceptance_uses_installed_bundle_script(self):
        runner = (ROOT / "scripts/run-installed-release-acceptance.sh").read_text()
        groups = (ROOT / "scripts/run-installed-group-acceptance.sh").read_text()
        self.assertIn("run-installed-group-acceptance.sh", runner)
        self.assertIn("/organization-admin/groups", groups)
        self.assertIn("/share/group", groups)
        self.assertIn("GROUP_MEMBERSHIP_REVOCATION=passed", groups)
        self.assertIn('/administrators/$org_id', groups)
        self.assertNotIn('/administrators/$member_id', groups)


if __name__ == "__main__":
    unittest.main()
