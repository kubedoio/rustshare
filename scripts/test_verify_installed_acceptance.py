import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('verify-installed-acceptance.py')
spec = importlib.util.spec_from_file_location('acceptance_evidence', SCRIPT)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class EvidenceContractTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.expected = {
            'version': '0.8.0-alpha.9',
            'source_commit': 'a' * 40,
            'source_tree': 'b' * 40,
            'qualification_run_id': 123,
            'qualification_attempt': 2,
            'bundle_sha256': 'c' * 64,
            'backend_image': 'ghcr.io/kubedoio/rustshare-backend@sha256:' + 'd' * 64,
            'observer_image': 'ghcr.io/kubedoio/rustshare-chat-observer@sha256:' + 'e' * 64,
        }
        self.qualification_run = {
            'id': 123, 'run_attempt': 2, 'name': 'Release', 'path': '.github/workflows/release.yml@refs/heads/main',
            'event': 'workflow_dispatch',
            'status': 'completed', 'conclusion': 'success', 'head_branch': 'main',
            'head_sha': self.expected['source_commit'],
        }
        self.acceptance_run = {
            'id': 456, 'run_attempt': 1, 'path': '.github/workflows/candidate-qualification.yml@refs/heads/main',
            'status': 'completed', 'conclusion': 'success', 'head_branch': 'main',
            'head_sha': 'f' * 40,
        }
        self.record = {
            'schema_version': 1,
            'qualification': {
                'run_id': 123, 'attempt': 2, 'workflow': 'Release', 'event': 'workflow_dispatch',
                'qualification_only': True, 'conclusion': 'success',
                'source_commit': self.expected['source_commit'], 'source_tree': self.expected['source_tree'],
            },
            'producer': {
                'run_id': 456, 'attempt': 1, 'workflow_path': '.github/workflows/candidate-qualification.yml',
            },
            'candidate': {key: self.expected[key] for key in (
                'version', 'source_commit', 'source_tree', 'bundle_sha256', 'backend_image', 'observer_image')},
            'results': {name: 'PASS' for name in module.RESULTS},
        }
        self.write_fixtures()

    def tearDown(self):
        self.temp.cleanup()

    def write_fixtures(self):
        self.evidence = self.root / 'acceptance.json'
        self.checksum = self.root / 'acceptance.sha256'
        self.evidence.write_text(json.dumps(self.record))
        self.checksum.write_text(hashlib.sha256(self.evidence.read_bytes()).hexdigest() + '  acceptance.json\n')
        self.qualification_path = self.root / 'qualification-run.json'
        self.acceptance_path = self.root / 'acceptance-run.json'
        self.expected_path = self.root / 'expected.json'
        self.qualification_path.write_text(json.dumps(self.qualification_run))
        self.acceptance_path.write_text(json.dumps(self.acceptance_run))
        self.expected_path.write_text(json.dumps(self.expected))

    def verify(self):
        return module.verify(self.evidence, self.checksum, self.qualification_run,
                             self.acceptance_run, self.expected)

    def test_accepts_complete_exact_candidate_evidence(self):
        self.assertEqual(self.verify()['candidate']['version'], '0.8.0-alpha.9')

    def test_rejects_missing_or_corrupt_artifact(self):
        self.evidence.unlink()
        with self.assertRaises((OSError, ValueError)):
            self.verify()
        self.write_fixtures()
        self.evidence.write_text(self.evidence.read_text() + ' ')
        with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
            self.verify()

    def test_rejects_candidate_identity_mismatch(self):
        self.record['candidate']['backend_image'] = 'ghcr.io/kubedoio/rustshare-backend@sha256:' + 'f' * 64
        self.write_fixtures()
        with self.assertRaisesRegex(ValueError, 'candidate identity mismatch'):
            self.verify()

    def test_rejects_unqualified_workflow_or_wrong_source(self):
        self.qualification_run['conclusion'] = 'failure'
        with self.assertRaisesRegex(ValueError, 'successful protected-main'):
            self.verify()
        self.qualification_run['conclusion'] = 'success'
        self.qualification_run['head_sha'] = 'f' * 40
        with self.assertRaisesRegex(ValueError, 'successful protected-main'):
            self.verify()

    def test_rejects_incomplete_or_failed_mandatory_result(self):
        del self.record['results']['public_share_browser_result']
        self.write_fixtures()
        with self.assertRaisesRegex(ValueError, 'failed or incomplete'):
            self.verify()
        self.record['results']['public_share_browser_result'] = 'FAIL'
        self.write_fixtures()
        with self.assertRaisesRegex(ValueError, 'failed or incomplete'):
            self.verify()

    def test_rejects_untrusted_acceptance_producer(self):
        self.acceptance_run['conclusion'] = 'skipped'
        with self.assertRaisesRegex(ValueError, 'producer identity'):
            self.verify()


if __name__ == '__main__':
    unittest.main()
