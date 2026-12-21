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
                "elembra.sh": "#!/bin/sh\necho elembra-$1 >>\"$CALLS\"\nif [ \"$1\" = init ]; then printf 'RUSTSHARE_DEMO_VIEWER_PASSWORD=\"%s\" # generated credential\\n' \"${INSTALL_VIEWER_PASSWORD-fixture#viewer-password}\" > .env; fi\n",
                "run-beta-smoke.sh": "#!/bin/sh\nmkdir -p \"$(dirname \"$PILOT_REPORT_PATH\")\"; if [ -n \"${PILOT_VERIFY_STATE_FILE:-}\" ]; then test -f \"$PILOT_VERIFY_STATE_FILE\"; printf 'BETA_SMOKE_PERSISTENCE_STATE_VERIFIED=passed\\nBETA_SMOKE_SOURCE_SHA=%s\\nBETA_SMOKE_BUILD_VERSION=%s\\nBETA_SMOKE_MODE=restore-verify\\n' \"$state_sha\" \"$PILOT_BUILD_VERSION\" >\"$PILOT_REPORT_PATH\"; echo persistence >>\"$CALLS\"; else : >\"$PILOT_REPORT_PATH\"; echo smoke >>\"$CALLS\"; fi\n",
                "run-installed-group-acceptance.sh": "#!/bin/sh\ntest \"$ADMIN_EMAIL\" = admin@localhost && test \"$ADMIN_PASSWORD\" = fixture-admin-password || exit 23\necho groups >>\"$CALLS\"\nprintf 'INSTALLED_GROUP_ACCEPTANCE_STATUS=passed\\nGROUP_MEMBERSHIP_ACCESS=passed\\nGROUP_MEMBERSHIP_REVOCATION=passed\\n'\n",
                "backup-stack.sh": "#!/bin/sh\nmkdir -p \"$2/backup1\"\necho backup >>\"$CALLS\"\n",
                "verify-backup-bundle.sh": "#!/bin/sh\necho verify-backup >>\"$CALLS\"\nprintf 'BACKUP_VERIFY_STATUS=passed\\n'\n",
                "run-restore-drill.sh": "#!/bin/sh\ntest -n \"$VIEWER_PASSWORD\" || exit 25\ntest \"$VIEWER_PASSWORD\" = 'fixture#viewer-password' || exit 26\ntest -d \"$DRILL_REPORT_DIR\" || exit 27\ntest -d \"$(dirname \"$RESTORE_DRILL_PILOT_REPORT_PATH\")\" || exit 28\necho restore >>\"$CALLS\"\nstate_sha=\"$PILOT_SOURCE_SHA\"\ncase \"${RESTORE_CASE:-pass}\" in missing) exit 0 ;; altered) state_sha=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb ;; incomplete) printf 'BETA_SMOKE_SOURCE_SHA=%s\\nBETA_SMOKE_BUILD_VERSION=%s\\nBETA_SMOKE_MODE=restore-verify\\n' \"$state_sha\" \"$PILOT_BUILD_VERSION\" >\"$RESTORE_DRILL_PILOT_REPORT_PATH\" ;; *) printf 'BETA_SMOKE_PERSISTENCE_STATE_VERIFIED=passed\\nBETA_SMOKE_SOURCE_SHA=%s\\nBETA_SMOKE_BUILD_VERSION=%s\\nBETA_SMOKE_MODE=restore-verify\\n' \"$state_sha\" \"$PILOT_BUILD_VERSION\" >\"$RESTORE_DRILL_PILOT_REPORT_PATH\" ;; esac\nprintf 'RESTORE_DRILL_STATUS=passed\\nRESTORE_DRILL_BACKEND_IMAGE=%s\\nRESTORE_DRILL_BACKEND_IMAGE_ID=sha256:installed\\nRESTORE_DRILL_IMAGE_REVISION=%s\\nRESTORE_DRILL_BUILD_VERSION=%s\\n' \"$RUSTSHARE_BACKEND_IMAGE\" \"$PILOT_SOURCE_SHA\" \"$PILOT_BUILD_VERSION\" >\"$DRILL_REPORT_DIR/1-restore-drill.env\"\nif [ \"$RESTORE_DRILL_GROUP_ACCEPTANCE\" = true ]; then test \"$ADMIN_EMAIL\" = admin@localhost && test \"$ADMIN_PASSWORD\" = fixture-admin-password || exit 24; printf 'GROUP_MEMBERSHIP_ACCESS=passed\\nGROUP_MEMBERSHIP_REVOCATION=passed\\n' >\"$DRILL_REPORT_DIR/group-acceptance.env\"; echo groups-after-restore >>\"$CALLS\"; fi\n",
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
            docker.write_text("#!/bin/sh\nif [ \"$1\" = image ] && [ \"$2\" = inspect ]; then echo sha256:installed; exit 0; fi\nexit 0\n")
            docker.chmod(0o755)
            evidence = root / "evidence"
            result = subprocess.run(
                [str(ROOT / "scripts/run-installed-release-acceptance.sh"), str(archive), str(evidence)],
                env=os.environ | {
                    "PATH": f"{bindir}:{os.environ['PATH']}",
                    "CALLS": str(marker),
                    "ADMIN_EMAIL": "admin@localhost",
                    "ADMIN_PASSWORD": "fixture-admin-password",
                },
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertNotIn("fixture-admin-password", result.stdout + result.stderr)
            self.assertNotIn("fixture#viewer-password", result.stdout + result.stderr)
            calls = marker.read_text().splitlines()
            self.assertEqual(calls, ["elembra-init", "elembra-up", "smoke", "persistence", "groups", "backup", "verify-backup", "restore", "groups-after-restore"])
            self.assertIn("INSTALLED_ACCEPTANCE_STATUS=passed", (evidence / "installed-acceptance.env").read_text())
            self.assertNotIn(
                "fixture-admin-password",
                "".join(path.read_text(errors="ignore") for path in evidence.rglob("*") if path.is_file()),
            )
            self.assertNotIn(
                "fixture#viewer-password",
                "".join(path.read_text(errors="ignore") for path in evidence.rglob("*") if path.is_file()),
            )
            self.assertIn("GROUP_MEMBERSHIP_REVOCATION=passed", (evidence / "restore/group-acceptance.env").read_text())
            self.assertNotIn("docker build", (ROOT / "scripts/run-installed-release-acceptance.sh").read_text())
            for case in ("missing", "altered", "incomplete"):
                failed = subprocess.run(
                    [str(ROOT / "scripts/run-installed-release-acceptance.sh"), str(archive), str(root / f"evidence-{case}")],
                    env=os.environ | {"PATH": f"{bindir}:{os.environ['PATH']}", "CALLS": str(marker), "RESTORE_CASE": case},
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(failed.returncode, 0, case)
            missing_viewer_calls = root / "calls-missing-viewer"
            missing_viewer = subprocess.run(
                [str(ROOT / "scripts/run-installed-release-acceptance.sh"), str(archive), str(root / "evidence-missing-viewer")],
                env=os.environ | {
                    "PATH": f"{bindir}:{os.environ['PATH']}",
                    "CALLS": str(missing_viewer_calls),
                    "INSTALL_VIEWER_PASSWORD": "",
                },
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(missing_viewer.returncode, 0)
            self.assertIn("Missing required RUSTSHARE_DEMO_VIEWER_PASSWORD", missing_viewer.stderr)
            self.assertNotIn("elembra-up", missing_viewer_calls.read_text())

    def test_group_acceptance_uses_installed_bundle_script(self):
        runner = (ROOT / "scripts/run-installed-release-acceptance.sh").read_text()
        groups = (ROOT / "scripts/run-installed-group-acceptance.sh").read_text()
        self.assertIn("run-installed-group-acceptance.sh", runner)
        self.assertIn("/organization-admin/groups", groups)
        self.assertIn("/share/group", groups)
        self.assertIn("GROUP_MEMBERSHIP_REVOCATION=passed", groups)
        self.assertIn('/administrators/$org_id', groups)
        self.assertNotIn('/administrators/$member_id', groups)

    def test_installed_acceptance_requires_representative_restore_state_and_identity(self):
        runner = (ROOT / "scripts/run-installed-release-acceptance.sh").read_text()
        drill = (ROOT / "scripts/run-restore-drill.sh").read_text()
        for required in (
            'RESTORE_DRILL_STATE_FILE="$PILOT_REPORT_PATH"',
            'RESTORE_DRILL_PILOT_REPORT_PATH="$restore_report"',
            "BETA_SMOKE_PERSISTENCE_STATE_VERIFIED=passed",
            "RESTORE_DRILL_BACKEND_IMAGE_ID=",
            "RESTORE_DRILL_IMAGE_REVISION=$source_sha",
            "RESTORE_DRILL_BUILD_VERSION=$version",
        ):
            self.assertIn(required, runner)
        self.assertIn("RESTORE_DRILL_GROUP_ACCEPTANCE=true", runner)
        self.assertIn('VIEWER_PASSWORD="$viewer_password"', runner)
        self.assertIn('BASE_URL="${DRILL_BASE_URL}"', drill)
        self.assertIn('PILOT_IMAGE_ID="${DRILL_BACKEND_IMAGE_ID}"', drill)
        self.assertLess(
            drill.index('"${PROJECT_ROOT}/scripts/run-installed-group-acceptance.sh"'),
            drill.rindex("if ! cleanup; then"),
        )


if __name__ == "__main__":
    unittest.main()
