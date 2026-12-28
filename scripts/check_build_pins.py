"""Check Docker build inputs and Cargo commands in CI."""
import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PIN = re.compile(r"[^\s@]+@sha256:[0-9a-f]{64}")


def violations(name, text):
    docker = name.endswith("Dockerfile")
    builders = {}
    container_indent = None
    for number, raw in enumerate(text.replace("\\\n", " ").splitlines(), 1):
        line = raw.partition("#")[0].strip()
        image = None
        if docker:
            arg = re.match(r"ARG\s+(\w+_BUILDER_IMAGE)(?:=(.*))?$", line, re.I)
            base = re.match(r"FROM\s+(?:--platform=\S+\s+)?(\S+)", line, re.I)
            if arg:
                image = builders["${" + arg[1] + "}"] = arg[2] or ""
            if base:
                image = builders.get(base[1], base[1])
        elif name == "release.yml" and line:
            indent = len(raw) - len(raw.lstrip())
            if container_indent is not None and indent <= container_indent:
                container_indent = None
            if line.startswith("container:"):
                container_indent = indent
                image = line.partition(":")[2].strip().strip("\"'") or None
            elif container_indent is not None and line.startswith("image:"):
                image = line.partition(":")[2].strip().strip("\"'")
        if image is not None and not PIN.fullmatch(image):
            yield f"{number}: pin image by digest"
        for command in re.split(r"[;&|]", line):
            if re.search(r"\bcargo\s+(?:\+\S+\s+)?build\b", command) and "--locked" not in command.split():
                yield f"{number}: cargo build requires --locked"
            if docker and re.search(r"\bnpm\s+(?:ci|i|install)\b", command):
                if not re.search(r"\bnpm\s+ci\b", command) or "--ignore-scripts" not in command.split():
                    yield f"{number}: use npm ci --ignore-scripts"


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        unittest.main(module="test_check_build_pins", argv=sys.argv[:1])
    paths = [*(ROOT / "docker").glob("*Dockerfile"), *(ROOT / ".github/workflows").glob("*.y*ml")]
    errors = [f"{path.relative_to(ROOT)}:{error}" for path in paths
              for error in violations(path.name, path.read_text())]
    for error in errors:
        print(error)
    sys.exit(bool(errors))
