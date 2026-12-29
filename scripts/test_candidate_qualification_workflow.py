import json
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = (ROOT / '.github/workflows/candidate-qualification.yml').read_text()
RELEASE = (ROOT / '.github/workflows/release.yml').read_text()


class CandidateQualificationWorkflowTests(unittest.TestCase):
    def test_candidate_workflow_requires_exact_qualified_run_and_bundle(self):
        for field in ('version', 'source_sha', 'source_tree', 'qualification_run_id', 'qualification_attempt'):
            self.assertIn(f'      {field}:', WORKFLOW)
        self.assertIn('status == "completed"', WORKFLOW)
        self.assertIn('conclusion == "success"', WORKFLOW)
        self.assertIn('head_branch == "main"', WORKFLOW)
        self.assertIn('head_sha == $sha', WORKFLOW)
        self.assertIn('sha256sum --check --strict', WORKFLOW)
        self.assertIn('scripts/verify-installed-release-bundle.sh', WORKFLOW)
        self.assertIn('.qualification.json', WORKFLOW)
        self.assertIn('.attestation.json', WORKFLOW)
        self.assertIn('.producer.env', WORKFLOW)
        self.assertIn("restore/group-acceptance.env", WORKFLOW)
        self.assertLess(WORKFLOW.index('gh attestation verify "${archive}"'),
                        WORKFLOW.index('source/scripts/verify-installed-release-bundle.sh'))

    def test_installed_acceptance_gets_masked_disposable_admin_credential(self):
        self.assertIn('password="$(openssl rand -hex 32)"', WORKFLOW)
        self.assertIn('echo "::add-mask::${password}"', WORKFLOW)
        self.assertIn('RUSTSHARE_ADMIN_PASSWORD: "${password}"', WORKFLOW)
        self.assertIn('ADMIN_PASSWORD: ${{ env.CANDIDATE_ADMIN_PASSWORD }}', WORKFLOW)
        self.assertIn('ELEMBRA_COMPOSE_EXTRA_FILE: ${{ env.CANDIDATE_ADMIN_COMPOSE_OVERRIDE }}', WORKFLOW)
        self.assertIn('Remove disposable installed admin override', WORKFLOW)
        self.assertIn('rm -f -- "${CANDIDATE_ADMIN_COMPOSE_OVERRIDE:-}"', WORKFLOW)
        self.assertIn('printf \'CANDIDATE_ADMIN_PASSWORD=\\nCANDIDATE_ADMIN_COMPOSE_OVERRIDE=\\n\' >>"$GITHUB_ENV"', WORKFLOW)

    def test_installed_acceptance_supplies_its_own_viewer(self):
        setup = WORKFLOW.split('Configure disposable installed admin credentials', 1)[1].split(
            'Install Playwright browser dependencies', 1
        )[0]
        self.assertIn('viewer_password="$(openssl rand -hex 32)"', setup)
        self.assertIn('echo "::add-mask::${viewer_password}"', setup)
        self.assertIn('RUSTSHARE_DEMO_VIEWER_USERNAME: viewer', setup)
        self.assertIn('RUSTSHARE_DEMO_VIEWER_EMAIL: viewer@localhost', setup)
        self.assertIn('RUSTSHARE_DEMO_VIEWER_PASSWORD: "${viewer_password}"', setup)
        self.assertIn('RUSTSHARE_DEMO_VIEWER_PASSWORD: ${{ env.CANDIDATE_VIEWER_PASSWORD }}', setup)
        self.assertIn('CANDIDATE_VIEWER_PASSWORD=\\n', setup)

    def test_candidate_workflow_accepts_only_the_release_workflow_path(self):
        match = re.search(
            r"jq -e --arg sha .*? '([\s\S]*?)'\s+candidate/qualification-run\.json",
            WORKFLOW,
        )
        self.assertIsNotNone(match)
        predicate = match.group(1)
        run = {
            'name': 'Release',
            'event': 'workflow_dispatch',
            'status': 'completed',
            'conclusion': 'success',
            'head_branch': 'main',
            'head_sha': '8fb9dd6090ad68a93ba9aafe45d5360761f87599',
            'run_attempt': 1,
        }
        for path, accepted in (
            ('.github/workflows/release.yml', True),
            ('.github/workflows/other.yml', False),
            ('.github/workflows/release.yml@refs/heads/main', False),
        ):
            with self.subTest(path=path):
                result = subprocess.run(
                    [
                        'jq', '-e', '--arg', 'sha', run['head_sha'],
                        '--argjson', 'attempt', str(run['run_attempt']), predicate,
                    ],
                    input=json.dumps({**run, 'path': path}),
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(result.returncode == 0, accepted, result.stderr)

    def test_installed_public_share_uses_digest_mode_and_retains_sanitized_evidence(self):
        self.assertIn('scripts/run-installed-release-acceptance.sh', WORKFLOW)
        self.assertIn('PUBLIC_SHARE_QUALIFICATION_MODE: "true"', WORKFLOW)
        self.assertIn('scripts/run-public-share-installed-acceptance.sh', WORKFLOW)
        self.assertIn('candidate_backend_digest', (ROOT / 'frontend/tests/public-share-installed.e2e.ts').read_text())
        self.assertIn('actions/attest-build-provenance@', WORKFLOW)
        self.assertIn('# v4', WORKFLOW)
        self.assertIn('candidate-installed-${{ github.run_id }}-${{ github.run_attempt }}', WORKFLOW)
        self.assertNotIn('trace', WORKFLOW.lower())

    def test_sanitized_acceptance_evidence_can_verify_github_attestation(self):
        evidence_step = WORKFLOW.split(
            '- name: Create sanitized machine-verifiable acceptance evidence\n', 1
        )[1].split('\n      - name: Attest acceptance evidence', 1)[0]
        self.assertIn('GH_TOKEN: ${{ github.token }}', evidence_step)
        self.assertIn('gh attestation verify "$archive"', evidence_step)

    def test_release_promotion_requires_and_reuses_verified_acceptance_bundle(self):
        self.assertIn('acceptance_run_id:', RELEASE)
        self.assertIn('verify-installed-acceptance.result == \'success\'', RELEASE)
        self.assertIn('gh attestation verify acceptance/artifact/acceptance-evidence.json', RELEASE)
        self.assertIn('Reuse the accepted candidate deployment bundle', RELEASE)
        self.assertLess(RELEASE.index('jq -e --arg sha "${SOURCE_COMMIT}"'),
                        RELEASE.index('scripts/verify-installed-release-bundle.sh extracted'))

    def test_release_qualification_does_not_count_skipped_protected_workflows_as_pass(self):
        self.assertIn('verify_protected_main_workflows.py', RELEASE)
        self.assertIn('skipped runs do not count as passing', RELEASE)

    def test_attestation_job_has_one_package_permission(self):
        job = RELEASE.split('\n  attest-artifacts:', 1)[1].split('\n  prepare-candidate-bundle:', 1)[0]
        permissions = job.split('\n    steps:', 1)[0]
        self.assertEqual(permissions.count('packages:'), 1)


if __name__ == '__main__':
    unittest.main()
