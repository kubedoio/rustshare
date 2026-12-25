#!/usr/bin/env python3
import argparse
import re
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path


SHA_RE = re.compile(r"^[0-9a-f]{40}$")
USES_RE = re.compile(r"^\s*(?:-\s+)?uses:\s*(\S+)")
STEPS_RE = re.compile(r"^([ \t]*)steps:[ \t]*(?:#.*)?$")
WITH_RE = re.compile(r"^([ \t]*)with:[ \t]*(?:#.*)?$")
KEY_RE = re.compile(r"^([ \t]*)([A-Za-z_][A-Za-z0-9_-]*):[ \t]*(.*)$")


@dataclass
class Step:
    text: str
    line: int


def split_steps(text):
    lines = text.splitlines()
    steps = []
    i = 0
    while i < len(lines):
        match = STEPS_RE.match(lines[i])
        if not match:
            i += 1
            continue

        steps_indent = len(match.group(1))
        end = len(lines)
        dash_indent = None
        start = None
        j = i + 1
        while j < len(lines):
            line = lines[j]
            if not line.strip() or line.lstrip().startswith("#"):
                j += 1
                continue
            indent = len(line) - len(line.lstrip(" \t"))
            dash = re.match(r"^([ \t]*)- ", line)
            if indent < steps_indent or (indent == steps_indent and not dash):
                end = j
                break
            if dash:
                current_indent = len(dash.group(1))
                if dash_indent is None:
                    dash_indent = current_indent
                if current_indent == dash_indent:
                    if start is not None:
                        steps.append(Step("\n".join(lines[start:j]), start))
                    start = j
            j += 1
        if start is not None:
            steps.append(Step("\n".join(lines[start:end]), start))
        i = end
    return steps


def with_values(step_text):
    lines = step_text.splitlines()
    for i, line in enumerate(lines):
        match = WITH_RE.match(line)
        if not match:
            continue
        with_indent = len(match.group(1))
        entries = []
        for child in lines[i + 1 :]:
            if not child.strip() or child.lstrip().startswith("#"):
                continue
            indent = len(child) - len(child.lstrip(" \t"))
            if indent <= with_indent:
                break
            key = KEY_RE.match(child)
            if key:
                entries.append((len(key.group(1)), key.group(2), key.group(3)))
        if not entries:
            return {}
        child_indent = min(entry[0] for entry in entries)
        return {
            key: value.split("#", 1)[0].strip()
            for indent, key, value in entries
            if indent == child_indent
        }
    return {}


def check_files(paths):
    errors = []
    for path in sorted(paths):
        text = path.read_text()
        for step in split_steps(text):
            for offset, line in enumerate(step.text.splitlines()):
                match = USES_RE.match(line)
                if not match:
                    continue
                value = match.group(1)
                if value.startswith("./") or value.startswith("docker://"):
                    continue
                action, separator, ref = value.partition("@")
                ref = ref.split("#", 1)[0]
                location = f"{path}:{step.line + offset + 1}"
                if not separator or not SHA_RE.fullmatch(ref):
                    errors.append(f"{location} non-SHA uses: {value}")
                values = with_values(step.text)
                if action.startswith("dtolnay/rust-toolchain") and not values.get(
                    "toolchain"
                ):
                    errors.append(f"{location} dtolnay/rust-toolchain requires with.toolchain")
                if action.startswith("taiki-e/install-action") and not values.get("tool"):
                    errors.append(f"{location} taiki-e/install-action requires with.tool")
    return errors


def check_root(root):
    workflows = root / ".github" / "workflows"
    return check_files([*workflows.glob("*.yml"), *workflows.glob("*.yaml")])


def self_test():
    sha = "a" * 40
    prefix = (
        "name: test\n"
        "on: push\n"
        "jobs:\n"
        "  test:\n"
        "    runs-on: ubuntu-latest\n"
        "    steps:\n"
    )
    cases = [
        (
            "valid required inputs and local action",
            f"      - uses: dtolnay/rust-toolchain@{sha}\n"
            "        with:\n"
            "          toolchain: 1.97.1\n"
            "      - uses: ./local-action\n",
            0,
            None,
        ),
        ("tag ref", "      - uses: actions/checkout@v7\n", 1, "workflow.yml:7"),
        (
            "missing toolchain",
            f"      - uses: dtolnay/rust-toolchain@{sha}\n",
            1,
            "toolchain",
        ),
        (
            "next step with block must not bleed",
            f"      - uses: dtolnay/rust-toolchain@{sha}\n"
            f"      - uses: actions/checkout@{sha}\n"
            "        with:\n"
            "          toolchain: 1.97.1\n",
            1,
            "toolchain",
        ),
        (
            "missing install tool",
            f"      - uses: taiki-e/install-action@{sha}\n",
            1,
            "with.tool",
        ),
        (
            "valid install tool",
            f"      - uses: taiki-e/install-action@{sha}\n"
            "        with:\n"
            "          tool: cargo-llvm-cov\n",
            0,
            None,
        ),
    ]
    with tempfile.TemporaryDirectory() as tmp:
        for index, (name, body, expected_code, expected_error) in enumerate(cases):
            root = Path(tmp) / str(index)
            workflows = root / ".github" / "workflows"
            workflows.mkdir(parents=True)
            (workflows / "workflow.yml").write_text(prefix + body)
            result = subprocess.run(
                [sys.executable, __file__, "--root", str(root)],
                capture_output=True,
                text=True,
                check=False,
            )
            output = result.stdout + result.stderr
            failed = result.returncode == 0 if expected_code else result.returncode != 0
            if failed or (expected_error and expected_error not in output):
                print(f"self-test failed: {name}\n{output}", file=sys.stderr)
                return 1
    print("action-pin guard self-test passed")
    return 0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    errors = check_root(args.root)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("All GitHub Actions are pinned to commit SHAs with required inputs")
    return 0


if __name__ == "__main__":
    sys.exit(main())
