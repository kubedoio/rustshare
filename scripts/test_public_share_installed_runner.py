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

    def test_candidate_mode_requires_digest_and_exact_oci_identity_without_build_fallback(self):
        self.assertIn('PUBLIC_SHARE_CANDIDATE_IMAGE:?Set a digest-pinned backend image', RUNNER)
        self.assertIn('^[^[:space:]@]+@sha256:[0-9a-f]{64}$', RUNNER)
        self.assertIn('org.opencontainers.image.revision', RUNNER)
        self.assertIn('org.opencontainers.image.version', RUNNER)
        self.assertIn('if [[ "$QUALIFICATION_MODE" != "true" ]]; then', RUNNER)
        self.assertIn('RUNNING_IMAGE_ID" == "$IMAGE_ID"', RUNNER)
        self.assertIn('candidate_backend_digest', SPEC)
        self.assertIn('candidate_source_sha', SPEC)
        self.assertIn('candidate_version', SPEC)

    def test_candidate_mode_fails_closed_when_artifact_or_identity_is_missing(self):
        self.assertIn('PUBLIC_SHARE_EXPECTED_SOURCE_SHA:?Set the expected source revision', RUNNER)
        self.assertIn('PUBLIC_SHARE_EXPECTED_VERSION:?Set the expected image version', RUNNER)
        self.assertIn('Candidate backend image digest or OCI identity mismatch', RUNNER)
        self.assertIn('Running backend image identity mismatch', RUNNER)

    def test_unknown_mode_is_rejected_instead_of_building_locally(self):
        self.assertIn('QUALIFICATION_MODE" == true || "$QUALIFICATION_MODE" == false', RUNNER)
        self.assertIn('PUBLIC_SHARE_QUALIFICATION_MODE must be exactly true or false', RUNNER)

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

    def test_synthetic_resources_are_soft_deleted_before_permanent_deletion(self):
        cleanup = SPEC[SPEC.index("\t\tif (fileId) {", SPEC.index("finally {")):]
        for resource, identifier in (("files", "fileId"), ("files", "nestedFileId"), ("folders", "folderId")):
            soft = cleanup.index(f".delete(`/api/v1/{resource}/${{{identifier}}}`, {{ headers }})")
            permanent = cleanup.index(f".delete(`/api/v1/{resource}/${{{identifier}}}/permanent`, {{ headers }})")
            self.assertLess(soft, permanent)
            guard = cleanup.index("if (softDelete?.status() === 204) {", soft)
            guard_end = cleanup.index("\n\t\t\t\t}", guard)
            self.assertLess(guard, permanent)
            self.assertLess(permanent, guard_end)

    def test_owner_ui_share_verifies_and_refreshes_the_root_file_listing(self):
        self.assertIn("adminApi.get('/api/v1/folders/root/contents')", SPEC)
        self.assertIn("file.id === fileId", SPEC)
        self.assertIn("listedFile.effective_permission ?? 'Admin'", SPEC)
        self.assertIn("response.url().endsWith('/api/v1/folders/root/contents')", SPEC)
        self.assertIn("await page.reload();", SPEC)
        self.assertIn("await expect(menu).toBeVisible();", SPEC)
        self.assertIn("await expect(shareAction).toBeVisible();", SPEC)

    def test_expiry_acceptance_covers_long_and_few_hour_owner_recipient_views(self):
        self.assertIn("48 * 60 * 60 * 1000", SPEC)
        self.assertIn("3 * 60 * 60 * 1000", SPEC)
        self.assertIn("Expires: ${ownerExpiry}", SPEC)
        self.assertIn("page.getByText('3h left', { exact: true })", SPEC)
        self.assertIn("few_hours_expiry_owner_and_recipient_views", SPEC)


if __name__ == "__main__":
    unittest.main()
