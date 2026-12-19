import unittest
from pathlib import Path


WORKFLOW = (Path(__file__).resolve().parents[1] / ".github/workflows/release.yml").read_text()


class ReleaseManifestWorkflowTest(unittest.TestCase):
    def test_assets_are_attested_before_promotion(self):
        prepare = WORKFLOW.index("  prepare-release-assets:")
        promote = WORKFLOW.index("  promote-verified-images:")
        release = WORKFLOW.index("  create-release:")
        self.assertLess(prepare, promote)
        self.assertLess(promote, release)
        promote_job = WORKFLOW[promote:release]
        self.assertIn("prepare-release-assets", promote_job.split("    runs-on:", 1)[0])
        self.assertIn("needs.prepare-release-assets.result == 'success'", promote_job)
        self.assertIn("needs.validate-tag.outputs.qualification_only == 'true'", promote_job)

    def test_release_revalidates_uploaded_manifest_before_attachment(self):
        release = WORKFLOW[WORKFLOW.index("  create-release:"):]
        download = release.index("Download prepared release assets")
        verify = release.index("Verify prepared release asset manifest")
        attach = release.index("      - name: Create GitHub Release")
        self.assertLess(download, verify)
        self.assertLess(verify, attach)
        self.assertIn("--verify-manifest ./artifacts/release-manifest.json", release)
        self.assertIn("prepared-release-assets-${{ github.run_id }}-${{ github.run_attempt }}", release)


if __name__ == "__main__":
    unittest.main()
