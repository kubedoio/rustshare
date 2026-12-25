#!/usr/bin/env python3
import argparse
import re
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path


SHA_RE = re.compile(r"^[0-9a-f]{40}$")
USES_RE = re.compile(r"^\s*(?:-\s+)?[\"']?uses[\"']?\s*:\s*(.*)$")
STEPS_RE = re.compile(r"^([ \t]*)[\"']?steps[\"']?:[ \t]*(?:#.*)?$")
STEP_DASH_RE = re.compile(r"^([ \t]*)-(?:[ \t]+|$)")
STEP_KEY_PREFIX_RE = re.compile(r"^([ \t]*(?:-[ \t]+)?)")
WITH_RE = re.compile(r"^([ \t]*)[\"']?with[\"']?:[ \t]*(.*)$")
KEY_RE = re.compile(r"^([ \t]*)[\"']?([A-Za-z_][A-Za-z0-9_-]*)[\"']?:[ \t]*(.*)$")
MERGE_KEY_RE = re.compile(r"^[ \t]*(?:-[ \t]+)?[\"']?<<[\"']?:")
BLOCK_SCALAR_RE = re.compile(
    r"^([ \t]*)(?:- )?[\"']?([A-Za-z0-9_-]+)[\"']?:[ \t]*[|>](?:[1-9][+-]?|[+-][1-9]?)?"
    r"(?:[ \t]+#.*)?[ \t]*$"
)
NULL_VALUES = {"null", "Null", "NULL", "~"}


@dataclass
class Step:
    text: str
    line: int


def iter_code_lines(lines):
    block_indent = None
    scalar_indent = None
    for index, line in enumerate(lines):
        indent = len(line) - len(line.lstrip())
        if block_indent is not None:
            if not line.strip():
                continue
            if indent > block_indent:
                if scalar_indent is None:
                    scalar_indent = indent
                if indent >= scalar_indent:
                    continue
            block_indent = None
            scalar_indent = None
        match = BLOCK_SCALAR_RE.match(line)
        if match:
            block_indent = match.start(2)
            scalar_indent = None
        yield index, line


def strip_comments(text):
    result = []
    quote = None
    i = 0
    while i < len(text):
        character = text[i]
        if quote == "'":
            result.append(character)
            if character == "'":
                if i + 1 < len(text) and text[i + 1] == "'":
                    result.append("'")
                    i += 1
                else:
                    quote = None
        elif quote == '"':
            result.append(character)
            if character == "\\" and i + 1 < len(text):
                result.append(text[i + 1])
                i += 1
            elif character == '"':
                quote = None
        elif character in "'\"":
            quote = character
            result.append(character)
        elif character == "#" and (
            i == 0 or text[i - 1] == "\n" or text[i - 1] in " \t"
        ):
            while i < len(text) and text[i] != "\n":
                i += 1
            continue
        else:
            result.append(character)
        i += 1
    return "".join(result)


def parse_scalar(value):
    value = strip_comments(value).strip()
    if re.fullmatch(r"'(?:[^']|'')*'", value, re.DOTALL):
        return value[1:-1].replace("''", "'").strip()
    if re.fullmatch(r'"(?:[^"\\]|\\.)*"', value, re.DOTALL):
        return value[1:-1].strip()
    return value


def parse_input_value(value):
    raw = strip_comments(value).strip()
    if raw.startswith(("{", "[", "*", "&", "!", "|", ">")) or "\n" in raw:
        return ""
    if raw.startswith('"') and (
        "\\" in raw or not re.fullmatch(r'"(?:[^"\\]|\\.)*"', raw, re.DOTALL)
    ):
        return ""
    if raw.startswith("'") and not re.fullmatch(r"'(?:[^']|'')*'", raw):
        return ""
    parsed = parse_scalar(raw)
    return "" if parsed in NULL_VALUES else parsed


def split_top_level(text, delimiter, maxsplit=None):
    parts = []
    start = 0
    depth = 0
    quote = None
    i = 0
    while i < len(text):
        character = text[i]
        if quote == "'":
            if character == "'":
                if i + 1 < len(text) and text[i + 1] == "'":
                    i += 1
                else:
                    quote = None
        elif quote == '"':
            if character == "\\":
                i += 1
            elif character == '"':
                quote = None
        elif character in "'\"":
            quote = character
        elif character in "{[":
            depth += 1
        elif character in "}]":
            depth = max(0, depth - 1)
        elif character == delimiter and depth == 0 and (
            maxsplit is None or len(parts) < maxsplit
        ):
            parts.append(text[start:i])
            start = i + 1
        i += 1
    parts.append(text[start:])
    return parts


def flow_entries(raw):
    values = {}
    inner = strip_comments(raw.strip()[1:-1])
    for entry in split_top_level(inner, ","):
        pair = split_top_level(entry, ":", maxsplit=1)
        if len(pair) != 2:
            continue
        key = parse_scalar(pair[0])
        if key:
            values[key] = pair[1].strip()
    return values


def flow_input_values(raw):
    return {key: parse_input_value(value) for key, value in flow_entries(raw).items()}


def flow_mappings(text):
    mappings = []
    starts = []
    quote = None
    comment = False
    i = 0
    while i < len(text):
        character = text[i]
        if comment:
            if character == "\n":
                comment = False
        elif quote == "'":
            if character == "'":
                if i + 1 < len(text) and text[i + 1] == "'":
                    i += 1
                else:
                    quote = None
        elif quote == '"':
            if character == "\\":
                i += 1
            elif character == '"':
                quote = None
        elif character in "'\"":
            quote = character
        elif character == "#" and (
            i == 0 or text[i - 1] == "\n" or text[i - 1] in " \t"
        ):
            comment = True
        elif character == "{":
            starts.append(i)
        elif character == "}" and starts:
            start = starts.pop()
            mappings.append((start, i + 1, text[start : i + 1]))
        i += 1
    return mappings


def split_steps(text):
    lines = text.splitlines()
    code_lines = dict(iter_code_lines(lines))
    steps = []
    i = 0
    while i < len(lines):
        match = STEPS_RE.match(lines[i]) if i in code_lines else None
        if not match:
            i += 1
            continue

        steps_indent = len(match.group(1))
        end = len(lines)
        dash_indent = None
        start = None
        j = i + 1
        while j < len(lines):
            if j not in code_lines:
                j += 1
                continue
            line = lines[j]
            if not line.strip() or line.lstrip().startswith("#"):
                j += 1
                continue
            indent = len(line) - len(line.lstrip(" \t"))
            dash = STEP_DASH_RE.match(line)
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


def step_key_indent(lines):
    indents = []
    for _, line in iter_code_lines(lines):
        if not line.strip() or line.strip() == "-" or line.lstrip().startswith("#"):
            continue
        prefix = STEP_KEY_PREFIX_RE.match(line)
        if prefix:
            indents.append(len(prefix.group(1)))
    return min(indents) if indents else 0


def with_values(step_text):
    lines = step_text.splitlines()
    key_indent = step_key_indent(lines)
    for i, line in iter_code_lines(lines):
        match = WITH_RE.match(line)
        if not match or len(match.group(1)) != key_indent:
            continue
        value = strip_comments(match.group(2)).strip()
        if value.startswith("{") and value.endswith("}"):
            return flow_input_values(value)
        if value:
            return {}
        entries = []
        for _, child in iter_code_lines(lines[i + 1 :]):
            if not child.strip() or child.lstrip().startswith("#"):
                continue
            indent = len(child) - len(child.lstrip(" \t"))
            if indent <= key_indent:
                break
            key = KEY_RE.match(child)
            if key:
                entries.append((len(key.group(1)), key.group(2), key.group(3)))
        if not entries:
            return {}
        child_indent = min(entry[0] for entry in entries)
        return {
            key: parse_input_value(value)
            for indent, key, value in entries
            if indent == child_indent
        }
    return {}


def iter_uses(text):
    lines = text.splitlines()
    code_lines = dict(iter_code_lines(lines))
    masked_text = "\n".join(code_lines.get(index, "") for index in range(len(lines)))
    mappings = flow_mappings(masked_text)
    found = []

    for start, end, raw in sorted(mappings):
        values = flow_entries(raw)
        if "uses" not in values:
            continue
        value = parse_scalar(values["uses"])
        with_value = values.get("with", "")
        inputs = (
            flow_input_values(with_value)
            if with_value.startswith("{") and with_value.endswith("}")
            else {}
        )
        start_line = masked_text.count("\n", 0, start)
        found.append((start_line, value, inputs))

    step_inputs = {}
    for step in split_steps(text):
        values = with_values(step.text)
        for offset in range(len(step.text.splitlines())):
            step_inputs[step.line + offset] = values

    line_offsets = []
    offset = 0
    for line in masked_text.splitlines():
        line_offsets.append(offset)
        offset += len(line) + 1

    for index, line in iter_code_lines(lines):
        stripped = line.lstrip()
        if not stripped or stripped.startswith("#"):
            continue
        match = USES_RE.match(line)
        if not match:
            continue
        position = line_offsets[index] + match.start()
        if any(start <= position < end for start, end, _ in mappings):
            continue
        value = parse_scalar(match.group(1))
        found.append((index, value, step_inputs.get(index)))

    yield from sorted(found, key=lambda item: item[0])


def merge_key_lines(text):
    lines = text.splitlines()
    result = {
        index + 1 for index, line in iter_code_lines(lines) if MERGE_KEY_RE.match(line)
    }
    code_lines = dict(iter_code_lines(lines))
    masked_text = "\n".join(code_lines.get(i, "") for i in range(len(lines)))
    for start, _, raw in flow_mappings(masked_text):
        if "<<" in flow_entries(raw):
            result.add(masked_text.count("\n", 0, start) + 1)
    return sorted(result)


def unsupported_key_lines(text):
    lines = text.splitlines()
    code_lines = dict(iter_code_lines(lines))
    result = set()
    for index, line in code_lines.items():
        stripped = line.lstrip()
        body = re.sub(r"^-\s+", "", stripped)
        if (
            body.startswith("?") and (len(body) == 1 or body[1] in " \t")
            or body.startswith(("!", "&", "*"))
            or re.match(r'^"[^"\n]*\\[^"\n]*"\s*:', body)
        ):
            result.add(index + 1)
    masked_text = "\n".join(code_lines.get(i, "") for i in range(len(lines)))
    for start, _, raw in flow_mappings(masked_text):
        for entry in split_top_level(strip_comments(raw[1:-1]), ","):
            pair = split_top_level(entry, ":", maxsplit=1)
            if len(pair) != 2:
                continue
            key_part = pair[0].strip()
            if (
                key_part.startswith(("?", "!", "&", "*"))
                or (key_part.startswith('"') and "\\" in key_part)
            ):
                line = masked_text.count("\n", 0, start) + 1 + raw[: raw.find(entry)].count("\n")
                result.add(line)
    return sorted(result)


def check_files(paths):
    errors = []
    for path in sorted(paths):
        text = path.read_text()
        for line in merge_key_lines(text):
            errors.append(f"{path}:{line} YAML merge key '<<' is not allowed")
        for line in unsupported_key_lines(text):
            errors.append(f"{path}:{line} unsupported YAML mapping key syntax")
        for index, value, values in iter_uses(text):
            if value.startswith("./") or value.startswith("docker://"):
                continue
            if "\\" in value or "\n" in value or value.startswith(("&", "!")):
                errors.append(f"{path}:{index + 1} unsupported escaped uses value")
                continue
            action, separator, ref = value.partition("@")
            location = f"{path}:{index + 1}"
            if not separator or not SHA_RE.fullmatch(ref):
                errors.append(f"{location} non-SHA uses: {value}")
            action_lower = action.casefold()
            inputs = values or {}
            if action_lower == "dtolnay/rust-toolchain" and not inputs.get("toolchain"):
                errors.append(f"{location} dtolnay/rust-toolchain requires with.toolchain")
            if action_lower == "taiki-e/install-action" and not inputs.get("tool"):
                errors.append(f"{location} taiki-e/install-action requires with.tool")
    return errors


def check_root(root):
    workflows = root / ".github" / "workflows"
    return check_files([*workflows.glob("*.yml"), *workflows.glob("*.yaml")])


WORKFLOW_PREFIX = (
    "name: test\n"
    "on: push\n"
    "jobs:\n"
    "  test:\n"
    "    runs-on: ubuntu-latest\n"
    "    steps:\n"
)


def guard_cases():
    sha = "a" * 40
    return [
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
        (
            "block scalar header indentation must not hide sibling uses",
            "      - name: |\n"
            "            Checkout source\n"
            "        uses: actions/checkout@v7\n",
            1,
            "non-SHA uses: actions/checkout@v7",
        ),
        (
            "nested env.with decoy must not satisfy toolchain",
            f"      - uses: dtolnay/rust-toolchain@{sha}\n"
            "        env:\n"
            "          with:\n"
            "            toolchain: 1.97.1\n",
            1,
            "requires with.toolchain",
        ),
        (
            "null toolchain rejected",
            f"      - uses: dtolnay/rust-toolchain@{sha}\n"
            "        with:\n"
            "          toolchain: null\n",
            1,
            "requires with.toolchain",
        ),
        (
            "sequence toolchain rejected",
            f"      - uses: dtolnay/rust-toolchain@{sha}\n"
            "        with:\n"
            "          toolchain: [1.97.1]\n",
            1,
            "requires with.toolchain",
        ),
        (
            "uppercase action repository still requires toolchain",
            f"      - uses: DTOLNAY/RUST-TOOLCHAIN@{sha}\n",
            1,
            "requires with.toolchain",
        ),
        (
            "uppercase taiki action still requires tool",
            f"      - uses: TAIKI-E/INSTALL-ACTION@{sha}\n",
            1,
            "requires with.tool",
        ),
        (
            "merge alias hiding uses is rejected",
            f"      - &base\n"
            f"        uses: dtolnay/rust-toolchain@{sha}\n"
            "        with: { toolchain: 1.97.1 }\n"
            "      - <<: *base\n"
            "        with: {}\n",
            1,
            "merge key '<<'",
        ),
        (
            "flow step merge override rejected",
            f"      - {{ uses: dtolnay/rust-toolchain@{sha}, with: {{ toolchain: 1.97.1 }} }}\n"
            "      - { <<: *base, with: {} }\n",
            1,
            "merge key '<<'",
        ),
        (
            "escaped uses mapping key rejected",
            '      - "\\u0075ses": actions/checkout@v7\n',
            1,
            "unsupported YAML mapping key syntax",
        ),
        (
            "flow escaped uses mapping key rejected",
            '      - { "\\u0075ses": actions/checkout@v7 }\n',
            1,
            "unsupported YAML mapping key syntax",
        ),
        (
            "explicit mapping key rejected",
            "      - ? uses\n"
            "        : actions/checkout@v7\n",
            1,
            "unsupported YAML mapping key syntax",
        ),
        (
            "tagged mapping key rejected",
            "      - !!str uses: actions/checkout@v7\n",
            1,
            "unsupported YAML mapping key syntax",
        ),
        (
            "escaped whitespace toolchain rejected",
            f'      - uses: dtolnay/rust-toolchain@{sha}\n'
            '        with:\n'
            '          toolchain: "\\u0020"\n',
            1,
            "requires with.toolchain",
        ),
        (
            "multiline quoted whitespace toolchain rejected",
            f'      - uses: dtolnay/rust-toolchain@{sha}\n'
            "        with:\n"
            '          toolchain: "\n'
            '              "\n',
            1,
            "requires with.toolchain",
        ),
        (
            "anchored block uses key rejected",
            "      - &u uses: actions/checkout@v7\n",
            1,
            "unsupported YAML mapping key syntax",
        ),
        (
            "flow anchored uses key rejected",
            "      - { &u uses: actions/checkout@v7 }\n",
            1,
            "unsupported YAML mapping key syntax",
        ),
        (
            "anchored quoted uses key rejected",
            '      - &u "uses": actions/checkout@v7\n',
            1,
            "unsupported YAML mapping key syntax",
        ),
        (
            "anchored empty toolchain rejected",
            f'      - uses: dtolnay/rust-toolchain@{sha}\n'
            '        with:\n'
            '          toolchain: &empty ""\n',
            1,
            "requires with.toolchain",
        ),
        (
            "anchored null tool rejected",
            f"      - uses: taiki-e/install-action@{sha}\n"
            "        with:\n"
            "          tool: &empty\n",
            1,
            "requires with.tool",
        ),
        (
            "tagged null toolchain rejected",
            f'      - uses: dtolnay/rust-toolchain@{sha}\n'
            "        with:\n"
            '          toolchain: !!null ""\n',
            1,
            "requires with.toolchain",
        ),
        (
            "flow anchored empty tool rejected",
            f'      - {{ uses: taiki-e/install-action@{sha}, with: {{ tool: &empty "" }} }}\n',
            1,
            "requires with.tool",
        ),
    ]


def self_test():
    cases = guard_cases()
    with tempfile.TemporaryDirectory() as tmp:
        for index, (name, body, expected_code, expected_error) in enumerate(cases):
            root = Path(tmp) / str(index)
            workflows = root / ".github" / "workflows"
            workflows.mkdir(parents=True)
            (workflows / "workflow.yml").write_text(WORKFLOW_PREFIX + body)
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
