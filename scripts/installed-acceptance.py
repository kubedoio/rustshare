#!/usr/bin/env python3
"""Focused acceptance on an explicitly supplied disposable installed deployment."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time
import urllib.error
import urllib.request


def actionable(alert):
    return (alert.get('status') == 'firing'
            and alert.get('labels', {}).get('alertname') == 'ElembraBackendDown'
            and alert.get('labels', {}).get('severity') == 'critical'
            and 'Check container state and backend logs' in alert.get('annotations', {}).get('description', ''))


def fetch(url, payload=None):
    data = None if payload is None else json.dumps(payload).encode()
    request = urllib.request.Request(url, data=data, headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(request, timeout=10) as response:
        return json.load(response)


def wait_ready(base):
    for _ in range(60):
        try:
            fetch(base + '/health/ready')
            return
        except (OSError, ValueError):
            time.sleep(2)
    raise RuntimeError('Installed backend did not become ready')


def browser(root, report, base):
    from verify_pilot_image_evidence import read_env
    state = read_env(report / 'canonical-smoke.env')
    env = dict(os.environ, E2E_BASE_URL=base,
               PILOT_FILE_NAME=state['SMOKE_FILE_NAME'], PILOT_NOTE_ID=state['SMOKE_NOTE_ID'],
               PILOT_NOTE_TITLE=state['SMOKE_NOTE_TITLE'],
               PLAYWRIGHT_JSON_OUTPUT_NAME=str(report / 'installed-browser.json'))
    subprocess.run(['npm', 'run', 'test:e2e', '--', 'tests/pilot.e2e.ts',
                    '--grep', 'pilot administrator uses Files', '--reporter=line,json'],
                   cwd=root / 'frontend', env=env, check=True)
    results = json.loads((report / 'installed-browser.json').read_text())
    if results['stats'] != dict(results['stats'], expected=1, skipped=0, unexpected=0, flaky=0):
        raise RuntimeError('Installed browser journey skipped, retried or failed')
    (report / 'installed-browser.env').write_text('INSTALLED_BROWSER_H1_INDEPENDENCE=passed\n')



def recovery(root, report, base):
    import secrets
    import tempfile
    old = os.environ['ADMIN_PASSWORD']
    email = os.environ['ADMIN_EMAIL']
    fetch(base + '/api/v1/auth/login', {'email': email, 'password': old})
    password = secrets.token_urlsafe(32)
    with tempfile.NamedTemporaryFile(mode='w') as handle:
        handle.write(password + '\n')
        handle.flush()
        subprocess.run([str(root / 'scripts/elembra.sh'), 'admin-recover-sole-enabled', handle.name], check=True)
    wait_ready(base)
    fetch(base + '/api/v1/auth/login', {'email': email, 'password': password})
    try:
        fetch(base + '/api/v1/auth/login', {'email': email, 'password': old})
    except urllib.error.HTTPError as error:
        if error.code not in (401, 403):
            raise
    else:
        raise RuntimeError('Old administrator password remained valid after recovery')
    (report / 'admin-recovery.env').write_text('ADMIN_RECOVERY=passed\nOLD_PASSWORD_REJECTED=passed\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode', choices=['browser', 'recovery'])
    parser.add_argument('--root', type=Path, default=Path.cwd())
    parser.add_argument('--report-dir', type=Path, required=True)
    parser.add_argument('--base-url', required=True)
    args = parser.parse_args()
    args.report_dir.mkdir(parents=True, exist_ok=True)
    globals()[args.mode](args.root.resolve(), args.report_dir.resolve(), args.base_url.rstrip('/'))
