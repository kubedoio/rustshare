#!/usr/bin/env python3
"""Disposable CI webhook receiver; record only the actionable backend outage alert."""
import argparse
import importlib.util
import json
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

spec = importlib.util.spec_from_file_location('acceptance', Path(__file__).with_name('installed-acceptance.py'))
acceptance = importlib.util.module_from_spec(spec)
spec.loader.exec_module(acceptance)


def accepted(payload):
    return [alert for alert in payload.get('alerts', []) if acceptance.actionable(alert)]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--port', type=int, default=19094)
    args = parser.parse_args()

    class Receiver(BaseHTTPRequestHandler):
        def do_POST(self):
            size = int(self.headers.get('Content-Length', 0))
            if not 0 < size <= 1024 * 1024:
                self.send_error(413)
                return
            try:
                alerts = accepted(json.loads(self.rfile.read(size)))
            except (ValueError, AttributeError, TypeError):
                self.send_error(400)
                return
            if alerts:
                args.output.write_text(json.dumps(alerts))
            self.send_response(200)
            self.end_headers()

        def log_message(self, *_):
            pass

    HTTPServer(('0.0.0.0', args.port), Receiver).serve_forever()
