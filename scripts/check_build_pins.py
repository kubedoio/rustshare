"""Check Docker build inputs and Cargo commands in CI."""
import json
import os
import re
import shlex
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PIN = re.compile(r"[^\s@]+@sha256:[0-9a-f]{64}")
NPM_COMMAND = re.compile(r"\$\(([^()]*)\)|`([^`]*)`")


def npm_invocations(command):
    """Return npm command tokens from simple shell statements and substitutions."""
    try:
        tokens = shlex.split(command, comments=True)
    except ValueError:
        yield None
        return
    while tokens and tokens[0] in {"RUN", "if", "then", "do", "!", "{", "("}:
        tokens.pop(0)
    if tokens and tokens[0].startswith(("{", "(")):
        tokens[0] = tokens[0].lstrip("{(")
    while tokens and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", tokens[0]):
        tokens.pop(0)
    while tokens and os.path.basename(tokens[0]) in {"env", "command", "exec", "sudo", "nice", "npx", "eval"}:
        wrapper = tokens.pop(0)
        option_values = {"-u", "--user", "-g", "--group", "-h", "--host", "-p", "--prompt",
                         "-C", "--close-from", "-T", "--command-timeout", "-R", "--chroot",
                         "-D", "--chdir", "-r", "--role", "-t", "--type", "-n", "--adjustment",
                         "--package", "-c", "--call"}
        if os.path.basename(wrapper) == "npx":
            call_index = next((index for index, value in enumerate(tokens)
                               if value in {"-c", "--call"}), None)
            if call_index is not None and call_index + 1 < len(tokens):
                yield from npm_invocations(tokens[call_index + 1])
                return
        if os.path.basename(wrapper) == "eval":
            yield from npm_invocations(" ".join(tokens))
            return
        while tokens and tokens[0].startswith("-"):
            raw_option = tokens.pop(0)
            option = raw_option.split("=", 1)[0]
            if "=" not in raw_option and option in option_values and tokens:
                tokens.pop(0)
        if wrapper == "env":
            while tokens and "=" in tokens[0] and not tokens[0].startswith("="):
                tokens.pop(0)
    if tokens and os.path.basename(tokens[0]) in {"sh", "bash", "dash"}:
        tokens.pop(0)
        command_index = next((index for index, value in enumerate(tokens)
                              if value == "--command" or value == "-c" or
                              (value.startswith("-") and not value.startswith("--") and "c" in value)), None)
        if command_index is not None and command_index + 1 < len(tokens):
            command = tokens[command_index + 1]
            if NPM_COMMAND.search(command):
                yield None
            else:
                yield from npm_invocations(command)
        return
    if tokens and os.path.basename(tokens[0]) == "npm":
        yield tokens
    for match in NPM_COMMAND.finditer(command):
        nested = match[1] or match[2]
        yield from npm_invocations(nested)


def violations(name, text, exceptions=None):
    docker = name.endswith("Dockerfile")
    builders = {}
    container_indent = None
    for number, raw in enumerate(text.replace("\\\n", " ").splitlines(), 1):
        line = raw.strip()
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
            if re.search(r"\bcargo\s+(?:\+\S+\s+)?build\b", command):
                try:
                    cargo_flags = shlex.split(command, comments=True)
                except ValueError:
                    yield f"{number}: invalid shell quoting"
                    continue
                if "--" in cargo_flags:
                    cargo_flags = cargo_flags[:cargo_flags.index("--")]
                if "--locked" not in cargo_flags:
                    yield f"{number}: cargo build requires --locked"
            if docker and re.search(r"\bnpm\b", command):
                invocations = list(npm_invocations(command))
                if None in invocations:
                    yield f"{number}: invalid shell quoting"
                    continue
                for flags in invocations:
                    if flags is None:
                        continue
                    npm_index = next(index for index, value in enumerate(flags)
                                     if os.path.basename(value) == "npm")
                    separator = flags.index("--", npm_index + 1) if "--" in flags[npm_index + 1:] else len(flags)
                    npm_args = [value.rstrip(")}") for value in flags[npm_index + 1:separator]]
                    subcommand_index = None
                    option_values = {"--prefix", "-C", "--workspace", "-w", "--registry", "--cache",
                                     "--userconfig", "--globalconfig", "--loglevel", "--tag", "--otp",
                                     "--fetch-retries", "--script-shell", "--scope", "--before"}
                    index = 0
                    while index < len(npm_args):
                        value = npm_args[index]
                        if value.startswith("-"):
                            index += 2 if "=" not in value and value in option_values else 1
                            continue
                        if value in {
                                                 "ci", "clean-install", "ic", "install-clean",
                                                 "i", "in", "ins", "inst", "insta", "instal",
                                                 "install", "add", "install-ci-test", "it",
                                                 "install-test", "rebuild",
                                         }:
                            subcommand_index = index
                        break
                    if subcommand_index is None:
                        continue
                    subcommand = npm_args[subcommand_index]
                    install = subcommand in {
                        "ci", "clean-install", "ic", "install-clean", "i", "in", "ins",
                        "inst", "insta", "instal", "install", "add", "install-ci-test",
                        "it", "install-test",
                    }
                    rebuild = subcommand == "rebuild"
                    if rebuild:
                        package = [value for index, value in enumerate(npm_args)
                                   if index != subcommand_index and not value.startswith("-")]
                        exception = package[0] if len(package) == 1 else None
                        if exception and (exceptions or {}).get(name, {}).get(exception, "").strip():
                            continue
                        yield f"{number}: npm rebuild requires an exact package-specific reason"
                    elif install:
                        args = [value for index, value in enumerate(npm_args)
                                if index != subcommand_index]
                        has_scripts_disabled = any(
                            flag == "--ignore-scripts" or flag == "--ignore-scripts=true"
                            for flag in args
                        )
                        overrides = any(
                            flag.startswith("--no-ignore-scripts")
                            or flag == "--ignore-scripts=false"
                            for flag in args
                        ) or any(
                            flag == "--ignore-scripts" and args[index + 1:index + 2] == ["false"]
                            for index, flag in enumerate(args)
                        )
                        scripts_disabled = has_scripts_disabled and not overrides
                        if not scripts_disabled or subcommand != "ci":
                            yield f"{number}: use npm ci --ignore-scripts or a reviewed package rebuild"


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        unittest.main(module="test_check_build_pins", argv=sys.argv[:1])
    exceptions = json.loads((ROOT / "scripts/build_pin_exceptions.json").read_text())
    paths = [*(ROOT / "docker").glob("*Dockerfile"), *(ROOT / ".github/workflows").glob("*.y*ml")]
    errors = [f"{path.relative_to(ROOT)}:{error}" for path in paths
              for error in violations(path.name, path.read_text(), exceptions)]
    for error in errors:
        print(error)
    sys.exit(bool(errors))
