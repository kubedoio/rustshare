#!/usr/bin/env python3
"""Require completed protected-main workflow runs; skipped is never a pass."""
import argparse
import json
from pathlib import Path
import sys

REQUIRED = (
    'CI', 'Integration Tests', 'Pilot Release', 'Frontend CI',
    'CodeQL', 'Vault Sync Compliance', 'DCO Check',
)


def verify(runs, commit):
    result = {}
    for name in REQUIRED:
        matching = [run for run in runs.get('workflow_runs', [])
                    if run.get('name') == name and run.get('head_sha') == commit
                    and run.get('head_branch') == 'main' and run.get('event') == 'push']
        if not matching:
            raise ValueError(f'missing protected-main workflow: {name}')
        run = max(matching, key=lambda item: (item.get('run_number', 0), item.get('run_attempt', 0)))
        if run.get('status') != 'completed' or run.get('conclusion') != 'success':
            raise ValueError(f'{name} must complete successfully; got {run.get("status")}/{run.get("conclusion")}')
        result[name] = {'run_id': run['id'], 'attempt': run.get('run_attempt', 1), 'conclusion': 'success'}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--runs', required=True)
    parser.add_argument('--commit', required=True)
    args = parser.parse_args()
    try:
        print(json.dumps(verify(json.loads(Path(args.runs).read_text()), args.commit), sort_keys=True))
    except (OSError, ValueError, KeyError, json.JSONDecodeError) as error:
        print(f'protected-main workflow gate failed: {error}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
