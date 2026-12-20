import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location('workflow_gate', Path(__file__).with_name('verify_protected_main_workflows.py'))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class ProtectedMainWorkflowGateTests(unittest.TestCase):
    def setUp(self):
        self.commit = 'a' * 40
        self.runs = {'workflow_runs': [
            {'id': index + 1, 'name': name, 'head_sha': self.commit, 'head_branch': 'main',
             'event': 'push', 'status': 'completed', 'conclusion': 'success',
             'run_number': 1, 'run_attempt': 1}
            for index, name in enumerate(module.REQUIRED)
        ]}

    def test_requires_each_named_main_workflow(self):
        self.assertEqual(len(module.verify(self.runs, self.commit)), len(module.REQUIRED))
        self.runs['workflow_runs'] = self.runs['workflow_runs'][1:]
        with self.assertRaisesRegex(ValueError, 'missing protected-main workflow'):
            module.verify(self.runs, self.commit)

    def test_skipped_failed_running_and_unrelated_runs_never_count(self):
        for status, conclusion in (('completed', 'skipped'), ('completed', 'failure'), ('in_progress', None)):
            runs = {'workflow_runs': [dict(run) for run in self.runs['workflow_runs']]}
            runs['workflow_runs'][0].update(status=status, conclusion=conclusion)
            with self.assertRaisesRegex(ValueError, 'must complete successfully'):
                module.verify(runs, self.commit)
        runs = {'workflow_runs': [dict(run, head_sha='b' * 40) for run in self.runs['workflow_runs']]}
        with self.assertRaisesRegex(ValueError, 'missing protected-main workflow'):
            module.verify(runs, self.commit)


if __name__ == '__main__':
    unittest.main()
