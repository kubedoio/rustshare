import unittest
from pathlib import Path


RUNNER = (Path(__file__).resolve().parent / "run-public-share-installed-acceptance.sh").read_text()
SPEC = (Path(__file__).resolve().parents[1] / "frontend/tests/public-share-installed.e2e.ts").read_text()


class PublicShareInstalledRunnerTest(unittest.TestCase):
    def test_build_uses_base_compose_but_stack_uses_restore_drill_ports(self):
        self.assertIn('"$ROOT/docker-compose.yml" -f "$ROOT/docker-compose.restore-drill.yml" build backend', RUNNER)
        self.assertIn('"$ROOT/docker-compose.restore-drill.yml" -f "$OVERRIDE_FILE" up -d --wait', RUNNER)
        self.assertIn('"$ROOT/docker-compose.restore-drill.yml" -f "$OVERRIDE_FILE" down -v --remove-orphans', RUNNER)
        self.assertIn('RUSTSHARE_OBJECT_STORE_AUTO_CREATE_BUCKET: "true"', RUNNER)
        self.assertIn('PUBLIC_SHARE_COMPOSE_OVERRIDE="$OVERRIDE_FILE"', RUNNER)
        self.assertIn("process.env.PUBLIC_SHARE_COMPOSE_OVERRIDE", SPEC)
        self.assertNotIn('"$ROOT/docker-compose.yml" -f "$ROOT/docker-compose.restore-drill.yml" up', RUNNER)

    def test_rustfs_service_and_backend_use_matching_disposable_credentials(self):
        self.assertIn("'RUSTFS_ROOT_PASSWORD': rustfs_password", RUNNER)
        self.assertIn("'AWS_SECRET_ACCESS_KEY': rustfs_password", RUNNER)
        self.assertIn("base64.b64encode(secrets.token_bytes(32)).decode()", RUNNER)

    def test_expiry_fixture_uses_only_the_isolated_restore_drill_database(self):
        self.assertIn("'docker-compose.restore-drill.yml'", SPEC)
        self.assertNotIn("'docker-compose.yml'", SPEC)

    def test_failed_compose_cleanup_preserves_recovery_files_without_printing_secrets(self):
        self.assertIn('if (( cleanup_status == 0 )); then', RUNNER)
        self.assertIn('Synthetic stack teardown failed; recovery files: %s (Compose project: %s)', RUNNER)
        self.assertIn('"$RUN_DIR" "$PROJECT" >&2', RUNNER)


if __name__ == "__main__":
    unittest.main()
