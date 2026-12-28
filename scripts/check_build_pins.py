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
DYNAMIC_VALUE = re.compile(r"\$(?:\{[^}]+\}|[A-Za-z_][A-Za-z0-9_]*|[0-9]+|[@*?#$!_-])")
NPM_VALUE_OPTIONS = {
    "--prefix", "-C", "--workspace", "-w", "--registry", "--cache", "--userconfig",
    "--globalconfig", "--loglevel", "--tag", "--otp", "--fetch-retries", "--script-shell",
    "--scope", "--before", "--location", "--install-strategy", "--install-links",
    "--workspaces-update", "--save-prefix",
}


def dynamic_command_value(value):
    return bool(DYNAMIC_VALUE.search(value) or "$((" in value or "$(" in value or "`" in value)


def shell_without_comment(command):
    quote = None
    escaped = False
    for index, char in enumerate(command):
        if escaped:
            escaped = False
        elif char == "\\" and quote != "'":
            escaped = True
        elif quote:
            if char == quote:
                quote = None
        elif char in "'\"":
            quote = char
        elif char == "#":
            return command[:index]
    return command


def call_command(args):
    for index, value in enumerate(args):
        if value in {"-c", "--call"} and index + 1 < len(args):
            return args[index + 1]
        if value.startswith("--call=") or value.startswith("-c="):
            return value.split("=", 1)[1]
    return None


def npm_invocations(command):
    """Return npm command tokens from simple shell statements and substitutions."""
    command = shell_without_comment(command)
    try:
        docker_run = re.match(r"\s*RUN\s+(\[.*\])\s*$", command)
        tokens = json.loads(docker_run[1]) if docker_run else shlex.split(command, comments=True)
        if not isinstance(tokens, list) or not all(isinstance(token, str) for token in tokens):
            yield None
            return
    except ValueError:
        yield None
        return
    while tokens and tokens[0] in {"RUN", "if", "then", "do", "!", "{", "("}:
        tokens.pop(0)
    if tokens and tokens[0].startswith(("{", "(")):
        tokens[0] = tokens[0].lstrip("{(")
    while tokens and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", tokens[0]):
        tokens.pop(0)
    while tokens and os.path.basename(tokens[0]) in {"env", "command", "exec", "sudo", "nice", "npx", "eval", "corepack", "time", "busybox"}:
        wrapper = tokens.pop(0)
        wrapper_name = os.path.basename(wrapper)
        option_values = {"-u", "--user", "-g", "--group", "-h", "--host", "-p", "--prompt",
                         "-C", "--close-from", "-T", "--command-timeout", "-R", "--chroot",
                         "-D", "--chdir", "-r", "--role", "-t", "--type", "-n", "--adjustment",
                         "--package", "-c", "--call", "-f", "--format", "-o", "--output"}
        if wrapper_name == "env" and tokens and tokens[0] in {"-S", "--split-string"}:
            if len(tokens) > 1:
                yield from npm_invocations(tokens[1])
            return
        if wrapper_name == "env" and tokens and tokens[0].startswith("--split-string="):
            yield from npm_invocations(tokens[0].split("=", 1)[1])
            return
        if wrapper_name == "npx":
            call = call_command(tokens)
            if call is not None:
                if dynamic_command_value(call):
                    yield None
                else:
                    yield from npm_invocations(call)
                return
        if wrapper_name == "eval":
            yield None
            return
        while tokens and tokens[0].startswith("-"):
            raw_option = tokens.pop(0)
            option = raw_option.split("=", 1)[0]
            if "=" not in raw_option and option in option_values and tokens:
                tokens.pop(0)
            if wrapper_name == "sudo" and len(raw_option) > 2 and raw_option.startswith("-") and not raw_option.startswith("--"):
                short = raw_option[1:]
                value_option = next((index for index, flag in enumerate(short)
                                     if flag in {"u", "g", "h", "p", "C", "T", "R", "D", "r", "t"}), None)
                if value_option is not None and value_option == len(short) - 1 and tokens:
                    tokens.pop(0)
        if wrapper_name == "env":
            while tokens and "=" in tokens[0] and not tokens[0].startswith("="):
                tokens.pop(0)
    if tokens and dynamic_command_value(tokens[0]):
        yield None
        return
    if tokens and os.path.basename(tokens[0]) in {"sh", "bash", "dash"}:
        tokens.pop(0)
        command_index = next((index for index, value in enumerate(tokens)
                              if value == "--command" or value == "-c" or
                              (value.startswith("-") and not value.startswith("--") and "c" in value)), None)
        if command_index is not None and command_index + 1 < len(tokens):
            command = tokens[command_index + 1]
            if NPM_COMMAND.search(command) or DYNAMIC_VALUE.search(command):
                yield None
            else:
                yield from npm_invocations(command)
        return
    if len(tokens) > 1 and os.path.basename(tokens[0]) == "node" and os.path.basename(tokens[1]) == "npm-cli.js":
        tokens = ["npm", *tokens[2:]]
    if tokens and os.path.basename(tokens[0]) == "npm":
        args = tokens[1:]
        index = 0
        while index < len(args):
            value = args[index]
            if value.startswith("-"):
                index += 2 if "=" not in value and value in NPM_VALUE_OPTIONS else 1
                continue
            if dynamic_command_value(value):
                yield None
                return
            break
        yield tokens
        exec_index = next((index for index, value in enumerate(args) if value in {"exec", "x"}), None)
        if exec_index is not None:
            exec_args = args[exec_index + 1:]
            call = call_command(exec_args)
            if call is not None:
                if dynamic_command_value(call):
                    yield None
                else:
                    yield from npm_invocations(call)
            else:
                separator = exec_args.index("--") if "--" in exec_args else None
                nested = exec_args[separator + 1:] if separator is not None else exec_args
                if nested and any(dynamic_command_value(value) for value in nested):
                    yield None
                elif nested:
                    yield from npm_invocations(" ".join(nested))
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
        for command in re.split(r"[;&|]", shell_without_comment(line)):
            docker_run = docker and re.match(r"RUN(?:\s|$)", line, re.I)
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
            if docker_run:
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
                    index = 0
                    while index < len(npm_args):
                        value = npm_args[index]
                        if value.startswith("-"):
                            index += 2 if "=" not in value and value in NPM_VALUE_OPTIONS else 1
                            continue
                        if value in {
                                                 "ci", "clean-install", "ic", "install-clean",
                                                 "i", "in", "ins", "inst", "insta", "instal",
                                                 "install", "add", "install-ci-test", "it",
                                                 "install-test", "rebuild", "rb", "rbn", "exec", "x",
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
                    rebuild = subcommand in {"rebuild", "rb", "rbn"}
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
                        scripts_disabled = None
                        index = 0
                        while index < len(args):
                            flag = args[index]
                            if flag.startswith("--no-ignore-scripts"):
                                scripts_disabled = False
                            elif flag.startswith("--ignore-scripts="):
                                scripts_disabled = flag.split("=", 1)[1].casefold() == "true"
                            elif flag == "--ignore-scripts":
                                value = args[index + 1:index + 2]
                                if value and value[0].casefold() in {"true", "false"}:
                                    scripts_disabled = value[0].casefold() == "true"
                                    index += 1
                                else:
                                    scripts_disabled = True
                            index += 1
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
