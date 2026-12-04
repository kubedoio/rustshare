#!/usr/bin/env python3
"""Admission rejects changed evidence and preserves registry identity."""
import importlib.util
import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("stage", Path(__file__).with_name("stage-qualified-pilot.py"))
stage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stage)


class AdmissionTests(unittest.TestCase):
    def test_digest_preserving_copy_and_registry_check(self):
        raw = b'{"manifests":[]}'
        digest = "sha256:" + hashlib.sha256(raw).hexdigest()
        metadata = {"WORKFLOW_RUN_ID": "123", "WORKFLOW_RUN_ATTEMPT": "1", "ARCHIVE_ROOT_DIGEST": digest}
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("tested-image.env", "rustshare-backend-pilot.tar"):
                (root / name).write_bytes(b"fixture")
            with patch.object(stage, "read_env", return_value=metadata), patch.object(stage, "verify") as verify, patch.object(stage, "verify_attestation"), patch.object(stage.subprocess, "run") as run, patch.object(stage.subprocess, "check_output", side_effect=["a" * 40, "b" * 40, "[]", "[]", raw]):
                self.assertEqual(stage.stage(root, root, "registry.example/private/backend:alpha8"), "registry.example/private/backend@" + digest)
                verify.assert_called_once()
                self.assertEqual(run.call_args.args[0][:4], ["skopeo", "copy", "--all", "--preserve-digests"])
            with patch.object(stage, "read_env", return_value=metadata), patch.object(stage, "verify", side_effect=ValueError("changed archive")), patch.object(stage.subprocess, "check_output", side_effect=["a" * 40, "b" * 40]), patch.object(stage.subprocess, "run") as run:
                with self.assertRaises(ValueError):
                    stage.stage(root, root, "registry.example/private/backend:alpha8")
                run.assert_not_called()
            with patch.object(stage, "read_env", return_value=metadata), patch.object(stage, "verify"), patch.object(stage, "verify_attestation"), patch.object(stage.subprocess, "run"), patch.object(stage.subprocess, "check_output", side_effect=["a" * 40, "b" * 40, "[]", "[]", b"changed"]):
                with self.assertRaisesRegex(ValueError, "root differs"):
                    stage.stage(root, root, "registry.example/private/backend:alpha8")

    def test_publication_uses_preserved_archive_without_rebuild(self):
        workflow = (Path(__file__).parents[1] / ".github/workflows/pilot-release.yml").read_text()
        push = workflow.split("      - name: Push image\n", 1)[1].split("      - name: Upload publication evidence", 1)[0]
        self.assertIn("scripts/stage-qualified-pilot.py", push)
        self.assertIn("--source-root qualified-source", push)
        self.assertIn("skopeo copy --all --preserve-digests", push)
        self.assertNotIn("docker push", push)
        self.assertNotIn("docker build", push)

    def test_credentials_rejected(self):
        with self.assertRaises(ValueError):
            stage.stage(Path("."), Path("."), "user:password@registry.example/backend:tag")


if __name__ == "__main__":
    unittest.main()
