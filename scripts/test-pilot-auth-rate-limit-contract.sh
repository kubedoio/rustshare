#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# Dependency-free on purpose: CI runner images are not guaranteed to ship
# PyYAML, so this mirrors the text-marker style used by
# scripts/test-pilot-upgrade-rollback-contract.sh.
python3 - "${ROOT}/.github/workflows/pilot-release.yml" "${ROOT}/docker-compose.yml" <<'PY'
from pathlib import Path
import re
import sys

workflow = Path(sys.argv[1]).read_text(encoding="utf-8")
compose = Path(sys.argv[2]).read_text(encoding="utf-8")

variable = "RUSTSHARE_RATE_LIMIT_AUTH_LOGIN_PER_MINUTE"
steps = ("Validate pilot compose profile", "Boot pilot stack")


def step_block(name: str) -> str:
    marker = f"      - name: {name}\n"
    start = workflow.find(marker)
    if start == -1:
        raise SystemExit(f"Pilot workflow is missing the {name!r} step")
    next_step = workflow.find("\n      - name: ", start + len(marker))
    return workflow[start:] if next_step == -1 else workflow[start:next_step]


quotas = {}
for name in steps:
    match = re.search(rf'^[ \t]+{variable}:[ \t]*"?(\d+)"?[ \t]*$', step_block(name), re.MULTILINE)
    if not match:
        raise SystemExit(
            f"Pilot step {name!r} must set {variable} so the synthetic UI suite does "
            "not exhaust the shared per-IP auth-login bucket"
        )
    quotas[name] = int(match.group(1))

if len(set(quotas.values())) != 1:
    raise SystemExit(
        "Pilot compose validation and boot must agree on the auth-login quota, "
        f"otherwise CONFIG_ID does not describe the running stack: {quotas}"
    )
if next(iter(quotas.values())) <= 10:
    raise SystemExit(
        f"Pilot qualification quota must exceed the production default of 10/min: {quotas}"
    )

expected_default = f"{variable}: ${{{variable}:-10}}"
if expected_default not in compose:
    raise SystemExit(
        "The production compose default for the auth-login quota must stay 10/min; "
        f"expected line not found: {expected_default!r}"
    )

print("Pilot auth-login rate-limit contract passed.")
PY
