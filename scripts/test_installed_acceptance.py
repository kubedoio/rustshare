import importlib.util
from pathlib import Path
import unittest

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


if __name__ == '__main__':
    unittest.main()
