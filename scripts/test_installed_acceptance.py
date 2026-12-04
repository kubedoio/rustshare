import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch
import tempfile
import urllib.error
import os

spec = importlib.util.spec_from_file_location('receiver', Path(__file__).with_name('installed-alert-receiver.py'))
receiver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(receiver)


class AlertTests(unittest.TestCase):
    def test_requires_firing_actionable_backend_outage(self):
        alert = {'status': 'firing', 'labels': {'alertname': 'ElembraBackendDown', 'severity': 'critical'},
                 'annotations': {'description': 'Check container state and backend logs.'}}
        self.assertEqual(receiver.accepted({'alerts': [alert]}), [alert])
        for field, value in [('status', 'resolved'), ('annotations', {}), ('labels', {'severity': 'critical'})]:
            self.assertEqual(receiver.accepted({'alerts': [dict(alert, **{field: value})]}), [])


class RecoveryTests(unittest.TestCase):
    def test_requires_old_password_rejection_and_records_no_secret(self):
        module = receiver.acceptance
        with tempfile.TemporaryDirectory() as directory:
            report = Path(directory)
            with patch.dict(os.environ, {'ADMIN_EMAIL': 'admin@example.invalid', 'ADMIN_PASSWORD': 'old'}), \
                    patch.object(module, 'wait_ready'), patch.object(module.subprocess, 'run') as command, \
                    patch.object(module, 'fetch', side_effect=[{}, {}, urllib.error.HTTPError('url', 401, 'denied', {}, None)]):
                module.recovery(report, report, 'http://localhost')
                self.assertEqual(command.call_args.args[0][1], 'admin-recover-sole-enabled')
                self.assertEqual((report / 'admin-recovery.env').read_text(), 'ADMIN_RECOVERY=passed\nOLD_PASSWORD_REJECTED=passed\n')
            with patch.dict(os.environ, {'ADMIN_EMAIL': 'admin@example.invalid', 'ADMIN_PASSWORD': 'old'}), \
                    patch.object(module, 'wait_ready'), patch.object(module.subprocess, 'run'), \
                    patch.object(module, 'fetch', return_value={}):
                with self.assertRaisesRegex(RuntimeError, 'Old administrator password'):
                    module.recovery(report, report, 'http://localhost')


if __name__ == '__main__':
    unittest.main()
