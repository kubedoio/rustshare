"""Check Docker build inputs and Cargo commands in CI."""
import json
import os
import re
import shlex
import sys
import unittest
from pathlib import Path
from urllib.parse import urlparse

ROOT = Path(__file__).resolve().parents[1]
PIN = re.compile(r"[^\s@]+@sha256:[0-9a-f]{64}")
NPM_COMMAND = re.compile(r"\$\(([^()]*)\)|`([^`]*)`")
DYNAMIC_VALUE = re.compile(r"\$(?:\{[^}]+\}|[A-Za-z_][A-Za-z0-9_]*|[0-9]+|[@*?#$!_-])")
NPM_VALUE_OPTIONS = {
    "--prefix", "-C", "--workspace", "-w", "--registry", "--cache", "--userconfig",
    "--globalconfig", "--loglevel", "--tag", "--otp", "--fetch-retries", "--script-shell",
    "--scope", "--before", "--location", "--install-strategy", "--install-links",
    "--workspaces-update", "--save-prefix", "--auth-type", "--omit", "--include",
}
NPM_BOOLEAN_OPTIONS = {
    "--ignore-scripts", "--no-ignore-scripts", "--global", "-g", "--no-audit", "--no-fund",
    "--force", "--offline", "--prefer-offline", "--yes", "-y", "--dry-run",
    "--install-links", "--workspaces-update",
}
NPM_DEPENDENCY_COMMANDS = {
    "ci", "clean-install", "ic", "install-clean", "i", "in", "ins", "inst", "insta",
    "instal", "install", "add", "install-ci-test", "it", "install-test", "update", "up",
    "upgrade", "link", "ln", "dedupe", "ddp", "uninstall", "un", "remove", "rm", "prune",
}
NPM_REBUILD_COMMANDS = {"rebuild", "rb", "rbn"}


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


def shell_segments(command):
    quote = None
    escaped = False
    start = 0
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
        elif char in ";&|":
            yield command[start:index]
            start = index + 1
    yield command[start:]


def executes_downloaded_script(line):
    outputs = set()
    pipeline = []
    current = []
    groups = []
    quote = None
    escaped = False
    index = 0
    while index < len(line):
        char = line[index]
        if escaped:
            current.append(char)
            escaped = False
        elif char == "\\" and quote != "'":
            current.append(char)
            escaped = True
        elif quote:
            current.append(char)
            if char == quote:
                quote = None
        elif char in "'\"":
            quote = char
            current.append(char)
        elif char in "|;&":
            if current:
                pipeline.append("".join(current).strip())
                current = []
            if char == "|" and (index + 1 == len(line) or line[index + 1] != "|"):
                pass
            else:
                if pipeline:
                    groups.append(pipeline)
                    pipeline = []
                if index + 1 < len(line) and line[index + 1] == char:
                    index += 1
        else:
            current.append(char)
        index += 1
    if current:
        pipeline.append("".join(current).strip())
    if pipeline:
        groups.append(pipeline)

    for segment in shell_segments(line):
        try:
            tokens = shlex.split(segment, comments=True)
        except ValueError:
            continue
        for index, token in enumerate(tokens[:-2]):
            if os.path.basename(token) == "env" and tokens[index + 1] in {"-S", "--split-string"}:
                if executes_downloaded_script(tokens[index + 2]):
                    return True

    for group in groups:
        commands = []
        downloaded = False
        for segment in group:
            try:
                tokens = shlex.split(segment, comments=True)
            except ValueError:
                continue
            env_index = 1 if tokens and tokens[0].upper() == "RUN" else 0
            if len(tokens) > env_index and os.path.basename(tokens[env_index]) == "env":
                split = next((index for index, token in enumerate(tokens[:-1]) if token in {"-S", "--split-string"}), None)
                if split is not None:
                    nested = tokens[split + 1]
                    if executes_downloaded_script(nested):
                        return True
                    try:
                        tokens = shlex.split(nested, comments=True)
                    except ValueError:
                        continue
                    segment = shlex.join(tokens)
            commands.append((segment, tokens))
            command = command_executable(tokens)
            if command in {"curl", "wget"} or any(re.match(r"<\((?:/\S*/)?(?:curl|wget)\b", token) for token in tokens):
                downloaded = True
                for index, token in enumerate(tokens):
                    if token in {"-o", "--output", "--output-document", ">", ">>"}:
                        if index + 1 < len(tokens):
                            outputs.add(normalize_output_path(tokens[index + 1]))
                    elif token == "-O" and command == "curl" and index + 1 < len(tokens):
                        outputs.add(normalize_output_path(Path(urlparse(tokens[index + 1]).path).name))
                    elif token in {"-O", "--output-document"} and index + 1 < len(tokens):
                        outputs.add(normalize_output_path(tokens[index + 1]))
                    elif token.startswith("--output=") or token.startswith("--output-document="):
                        outputs.add(normalize_output_path(token.split("=", 1)[1]))
                    elif token.startswith(">") and len(token) > 1:
                        outputs.add(normalize_output_path(token.lstrip(">")))
                    elif token.startswith(("-o", "-O")) and len(token) > 2:
                        outputs.add(normalize_output_path(token[2:].lstrip("=")))
                if command == "wget" and not any(token in {"-O", "--output-document"} or token.startswith("--output-document=") for token in tokens):
                    outputs.update(normalize_output_path(Path(urlparse(token).path).name) for token in tokens if token.startswith(("http://", "https://")))
            if command == "dd":
                outputs.update(normalize_output_path(token.split("=", 1)[1]) for token in tokens[1:] if token.startswith("of="))
            elif command == "tee":
                outputs.update(normalize_output_path(token) for token in tokens[1:] if not token.startswith("-"))
        if (downloaded or outputs.intersection(normalize_output_path(token) for _, tokens in commands for token in tokens)) and len(commands) > 1 and any(is_script_interpreter(segment) for segment, _ in commands[1:]):
            return True
        if downloaded and any(is_shell_invocation(segment) and any(token.startswith("<(") for token in tokens) for segment, tokens in commands):
            return True
        for segment, tokens in commands:
            if not outputs.intersection(normalize_output_path(token) for token in tokens) and not any(output in segment for output in outputs):
                continue
            if is_shell_invocation(segment) or invokes_downloaded_path(tokens, outputs):
                return True
            if command_executable(tokens) in {"cp", "mv", "install", "ln"} and len(tokens) > 1:
                outputs.add(normalize_output_path(tokens[-1]))
            if ">" in tokens or any(token.startswith(">") and len(token) > 1 for token in tokens):
                redirect = next((token.lstrip(">") for token in tokens if token.startswith(">") and len(token) > 1), None)
                if redirect is None:
                    redirect_index = tokens.index(">")
                    redirect = tokens[redirect_index + 1] if redirect_index + 1 < len(tokens) else None
                if redirect:
                    outputs.add(normalize_output_path(redirect))
    return False


def normalize_output_path(path):
    return os.path.normpath(path) if path and path != "-" and not path.startswith(("http://", "https://")) else path


def command_executable(tokens):
    tokens = list(tokens)
    if tokens and tokens[0].upper() == "RUN":
        tokens.pop(0)
    while tokens and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", tokens[0]):
        tokens.pop(0)
    wrappers = {"sudo", "env", "nohup", "command", "exec", "busybox", "nice", "time", "timeout"}
    while tokens and os.path.basename(tokens[0]) in wrappers:
        wrapper = os.path.basename(tokens.pop(0))
        while tokens and tokens[0].startswith("-"):
            option = tokens.pop(0)
            if wrapper == "sudo" and sudo_option_takes_value(option) and tokens:
                tokens.pop(0)
        if wrapper == "timeout" and tokens:
            tokens.pop(0)
        if wrapper == "env":
            while tokens and "=" in tokens[0]:
                tokens.pop(0)
    return os.path.basename(tokens[0]) if tokens else ""


def invokes_downloaded_path(tokens, outputs):
    while tokens and os.path.basename(tokens[0]) in {"sudo", "env", "nohup", "command", "exec", "busybox", "nice", "time", "timeout"}:
        wrapper = os.path.basename(tokens.pop(0))
        while tokens and tokens[0].startswith("-"):
            option = tokens.pop(0)
            if wrapper == "sudo" and sudo_option_takes_value(option) and tokens:
                tokens.pop(0)
        if wrapper == "timeout" and tokens:
            tokens.pop(0)
        if wrapper == "env":
            while tokens and "=" in tokens[0]:
                tokens.pop(0)
    return bool(tokens and (normalize_output_path(tokens[0]) in outputs or tokens[0] in {".", "source"} and len(tokens) > 1 and normalize_output_path(tokens[1]) in outputs
                            or os.path.basename(tokens[0]) in {"python", "python3", "node", "perl", "ruby", "zsh"} and len(tokens) > 1 and normalize_output_path(tokens[1]) in outputs))


def sudo_option_takes_value(option):
    if option in {"-u", "--user", "-g", "--group", "-p", "--prompt"}:
        return True
    if option.startswith("--"):
        return False
    return option.startswith("-") and any(letter in option[1:] for letter in "ugp") and option[-1] in "ugp"


def is_script_interpreter(command):
    if is_shell_invocation(command):
        return True
    try:
        tokens = shlex.split(command, comments=True)
    except ValueError:
        return False
    while tokens and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", tokens[0]):
        tokens.pop(0)
    return bool(tokens and os.path.basename(tokens[0]) in {"python", "python3", "node", "perl", "ruby", "zsh"})


def is_shell_invocation(command):
    try:
        tokens = shlex.split(command, comments=True)
    except ValueError:
        return False
    if tokens and tokens[0].upper() == "RUN":
        tokens.pop(0)
    while tokens and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", tokens[0]):
        tokens.pop(0)
    if tokens:
        tokens[0] = tokens[0].lstrip("(").rstrip(")")
    while tokens and os.path.basename(tokens[0]) in {"sudo", "env", "nohup", "command", "busybox", "nice", "time", "timeout"}:
        wrapper = os.path.basename(tokens.pop(0))
        while tokens and tokens[0].startswith("-"):
            option = tokens.pop(0)
            if wrapper == "sudo" and sudo_option_takes_value(option) and tokens:
                tokens.pop(0)
        if wrapper == "timeout" and tokens:
            tokens.pop(0)
        if wrapper == "env":
            while tokens and "=" in tokens[0]:
                tokens.pop(0)
    return bool(tokens and os.path.basename(tokens[0]) in {"sh", "bash", "dash", "zsh"})


def has_heredoc_operator(command):
    quote = None
    escaped = False
    index = 0
    while index < len(command):
        char = command[index]
        if escaped:
            escaped = False
        elif char == "\\" and quote != "'":
            escaped = True
        elif quote:
            if char == quote:
                quote = None
        elif char in "'\"":
            quote = char
        elif command.startswith("<<", index) and not command.startswith("<<<", index) and (index == 0 or command[index - 1] != "<"):
            return True
        index += 1
    return False


def docker_run_command(line):
    command = re.sub(r"^RUN\s+", "", line, count=1, flags=re.I)
    if not command.startswith("["):
        return line
    try:
        argv = json.loads(command)
    except json.JSONDecodeError:
        return line
    if not isinstance(argv, list) or not all(isinstance(value, str) for value in argv):
        return line
    for index, value in enumerate(argv[:-1]):
        if os.path.basename(value) not in {"sh", "bash", "dash", "zsh"}:
            continue
        command = next((position for position in range(index + 1, len(argv)) if argv[position] == "-c" or argv[position].startswith("-") and "c" in argv[position][1:]), None)
        if command is not None and command + 1 < len(argv):
            return "RUN " + argv[command + 1]
    return "RUN " + shlex.join(argv)


def npm_invocations(command):
    """Return npm command tokens from simple shell statements and substitutions."""
    command = shell_without_comment(command)
    segments = list(shell_segments(command))
    if len(segments) > 1:
        for segment in segments:
            if segment.strip():
                yield from npm_invocations(segment)
        return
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
    while tokens and os.path.basename(tokens[0]) in {"env", "command", "exec", "sudo", "nice", "npx", "eval", "corepack", "time", "busybox", "timeout", "nohup", "xargs"}:
        wrapper = tokens.pop(0)
        wrapper_name = os.path.basename(wrapper)
        if wrapper_name == "xargs":
            yield None
            return
        option_values = {
            "sudo": {"-u", "--user", "-g", "--group", "-h", "--host", "-p", "--prompt", "-C", "--close-from", "-T", "--command-timeout", "-R", "--chroot", "-D", "--chdir", "-r", "--role", "-t", "--type"},
            "nice": {"-n", "--adjustment"},
            "npx": {"--package", "-p"},
            "time": {"-f", "--format", "-o", "--output"},
            "timeout": {"-k", "--kill-after", "-s", "--signal"},
            "env": {"-u", "--unset", "-C", "--chdir"},
        }.get(wrapper_name, set())
        if wrapper_name == "env" and tokens and tokens[0] in {"-S", "--split-string"}:
            if len(tokens) > 1:
                yield from npm_invocations(tokens[1])
            return
        if wrapper_name == "env" and tokens and tokens[0].startswith("--split-string="):
            yield from npm_invocations(tokens[0].split("=", 1)[1])
            return
        if wrapper_name == "npx":
            yield None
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
        if wrapper_name == "timeout" and tokens:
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
            if dynamic_command_value(command):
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
        if index < len(args) and args[index] in {"exec", "x"}:
            yield None
            return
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
        shell_line = shell_without_comment(line)
        docker_run = docker and re.match(r"RUN(?:\s|$)", line, re.I)
        if docker_run:
            shell_line = docker_run_command(shell_line)
        segments = list(shell_segments(shell_line))
        if docker_run and has_heredoc_operator(line):
            yield f"{number}: Docker RUN heredocs are not permitted in build instructions"
        if docker_run and executes_downloaded_script(shell_line):
            yield f"{number}: downloaded shell scripts are not permitted in build instructions"
        for command in segments:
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
                    all_npm_args = flags[npm_index + 1:]
                    if any(dynamic_command_value(value) for value in all_npm_args):
                        yield f"{number}: dynamic npm arguments are not allowed"
                        continue
                    separator = flags.index("--", npm_index + 1) if "--" in all_npm_args else len(flags)
                    npm_args = [value.rstrip(";)}") for value in flags[npm_index + 1:separator]]
                    subcommand_index = None
                    option_error = False
                    index = 0
                    while index < len(npm_args):
                        value = npm_args[index]
                        if value.startswith("-"):
                            if "=" in value or value in NPM_BOOLEAN_OPTIONS:
                                index += 1
                            elif value in NPM_VALUE_OPTIONS:
                                index += 2
                            else:
                                option_error = True
                                break
                            continue
                        if value in NPM_DEPENDENCY_COMMANDS | NPM_REBUILD_COMMANDS | {"exec", "x"}:
                            subcommand_index = index
                        break
                    if option_error:
                        yield f"{number}: unrecognized npm option before command"
                        continue
                    if subcommand_index is None:
                        continue
                    subcommand = npm_args[subcommand_index]
                    install = subcommand in NPM_DEPENDENCY_COMMANDS
                    rebuild = subcommand in NPM_REBUILD_COMMANDS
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
