#!/usr/bin/env python3
"""Lexically check reviewed build selectors against rust-toolchain.toml (Python 3.11+)."""

import argparse
import re
import subprocess
import sys
import tomllib
from pathlib import Path


def logical_lines(text: str):
    """Join ordinary shell/Docker continuations, retaining the first source line."""
    pending = ""
    start = 1
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if not pending:
            start = number
        pending += line
        if pending.endswith("\\"):
            pending = pending[:-1]
            continue
        yield start, pending
        pending = ""
    if pending:
        yield start, pending


def strip_shell_comment(line: str) -> str:
    quote = None
    escaped = False
    in_word = False
    for index, character in enumerate(line):
        if escaped:
            escaped = False
            in_word = True
        elif quote == "'":
            if character == "'":
                quote = None
            in_word = True
        elif quote == '"':
            if character == "\\":
                escaped = True
            elif character == '"':
                quote = None
            in_word = True
        elif character in "'\"":
            quote = character
            in_word = True
        elif character == "\\":
            escaped = True
            in_word = True
        elif character.isspace():
            in_word = False
        elif character == "#" and not in_word:
            return line[:index]
        else:
            in_word = True
    return line


def check(root: Path) -> list[str]:
    channel = tomllib.loads((root / "rust-toolchain.toml").read_text())["toolchain"][
        "channel"
    ]
    errors = []
    if not re.fullmatch(r"\d+\.\d+\.\d+", channel):
        errors.append("rust-toolchain.toml: build compiler must be an exact release")
        return errors
    msrv = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"][
        "rust-version"
    ]
    if tuple(map(int, msrv.split("."))) > tuple(map(int, channel.split("."))):
        errors.append(f"Cargo.toml: MSRV {msrv} exceeds build compiler {channel}")

    # Use tracked paths so submodules, build output and local artifacts stay out.
    paths = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        cwd=root,
    ).decode().split("\0")
    # shortcut: explicit selectors only, extend checks/fixtures for new build syntax.
    action_selector = r"dtolnay/rust-toolchain@([^\s#\"'{}\[\],]+)"
    toolchain_selector = r"\btoolchain[\"']?\s*:\s*[\"']?([^\s#\"'{}\[\],]+)"
    selectors = (
        action_selector,
        toolchain_selector,
        r"\b(?:cargo|cross|rustc|rustfmt|clippy-driver)\s+\+([^\s;\\]+)",
        r"\b(?:RUSTUP_TOOLCHAIN|RUST_TOOLCHAIN|RUST_VERSION)(?:[\"']?\s*[:=]\s*|\s+)([^\s;\\]+)",
        r"\brustup\s+(?:toolchain\s+(?:install|link)|default|override\s+set|run)\s+([^\s;\\]+)",
        r"--toolchain[=\s]+([^\s;\\]+)",
        r"--default-toolchain[=\s]+([^\s;\\]+)",
    )
    for name in paths:
        path = Path(name)
        if path.name in {"rust-toolchain", "rust-toolchain.toml"} and name != "rust-toolchain.toml":
            errors.append(f"{name}: nested toolchain overrides the canonical compiler")
        workflow = name.startswith(".github/workflows/") and path.suffix in {".yml", ".yaml"}
        dockerfile = "Dockerfile" in path.name
        build_script = path.suffix == ".sh" or (".cargo" in path.parts and (path.suffix == ".toml" or path.name == "config"))
        if not (workflow or dockerfile or build_script):
            continue
        continued_image = False
        untagged_rust = r"(?:(?:docker.io|index.docker.io)/)?(?:library/)?rust(?=[\s\"'@},\]]|$)"
        lines = list(logical_lines((root / path).read_text()))
        for index, (number, line) in enumerate(lines):
            if workflow:
                for flags in re.findall(
                    r"\bcargo(?:\s+\+[^\s]+)?\s+install\b([^;&|]*)",
                    strip_shell_comment(line),
                ):
                    flags = flags.replace('"', "").replace("'", "")
                    tool = re.search(r"(?:^|\s)(sqlx-cli|cargo-deny)(?=\s|@|$)", flags)
                    if not tool:
                        continue
                    version = re.search(r"(?:^|\s)--version(?:=|\s+)=?\d+\.\d+\.\d+(?:\s|$)", flags)
                    if "--locked" not in flags.split() or not version:
                        errors.append(f"{name}:{number}: install {tool[1]} with an exact --version and --locked")
            if workflow and continued_image and re.match(r"\s*[\"']?" + untagged_rust, line, re.IGNORECASE):
                errors.append(f"{name}:{number}: Rust base must select {channel}-bookworm explicitly")
            continued_image = workflow and bool(re.search(r"\b(?:image|container)[\"']?\s*:\s*(?:[>|][+-]?)?\s*(?:#.*)?$", line))
            if workflow and re.search(r"\btoolchain[\"']?\s*:\s*(?:#.*)?$", line):
                errors.append(f"{name}:{number}: toolchain must use an explicit same-line compiler")
            if re.search(r"\b(?:CARGO_BUILD_)?(?:RUSTC|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER)(?:[\"']?\s*[:=]|\s+)", line):
                errors.append(f"{name}:{number}: custom compiler/wrapper requires policy review")
            if re.search(r"\b(?:rustc|rustc-wrapper|rustc-workspace-wrapper)[\"']?\s*=", line):
                errors.append(f"{name}:{number}: Cargo compiler/wrapper override requires policy review")
            if re.search(r"(?:uses[\"']?\s*:\s*|uses\s*=\s*)[^\s]*?(?:setup-rust|rust-toolchain)", line) and "dtolnay/rust-toolchain@" not in line:
                errors.append(f"{name}:{number}: unsupported Rust installer requires policy review")
            for pattern in selectors:
                for match in re.finditer(pattern, line):
                    selected = match[1].strip("\"'")
                    if pattern == action_selector and re.fullmatch(r"[0-9a-f]{40}", selected):
                        step = line[match.start() :]
                        if not re.search(r"\bsteps[\"']?\s*:\s*\[", line):
                            indent = len(line) - len(line.lstrip())
                            for _, following in lines[index + 1 :]:
                                following_indent = len(following) - len(following.lstrip())
                                if following_indent <= indent and re.match(
                                    r"\s*-\s+(?:uses|name|run)[\"']?\s*:", following
                                ):
                                    break
                                step += "\n" + following
                        if not re.search(toolchain_selector, step):
                            errors.append(
                                f"{name}:{number}: SHA-pinned dtolnay/rust-toolchain requires "
                                f"toolchain {channel} in the same step"
                            )
                        continue
                    if selected != channel:
                        errors.append(f"{name}:{number}: compiler selector {selected!r}; expected {channel}")
            if workflow or dockerfile:
                if re.search(r"(?:\bFROM\s+(?:--platform=\S+\s+)?|\b(?:image|container)[\"']?\s*:\s*[\"']?)" + untagged_rust, line, re.IGNORECASE):
                    errors.append(f"{name}:{number}: Rust base must select {channel}-bookworm explicitly")
                for match in re.finditer(r"\brust:([^\s\"'{}\[\],]+)", line):
                    # Exact image pins keep the bootstrap compiler aligned too;
                    # Bookworm is independently required for release glibc 2.36.
                    if match[1] != f"{channel}-bookworm":
                        errors.append(f"{name}:{number}: Rust base {match[1]!r}; expected {channel}-bookworm")

    dependabot = re.sub(
        r"(?m)(?:^\s*#.*$|[ \t]+#.*$)", "", (root / ".github/dependabot.yml").read_text()
    )
    for ecosystem, dependency in (("github-actions", "dtolnay/rust-toolchain"), ("docker", "rust")):
        blocks = re.split(r"(?m)^  - package-ecosystem:", dependabot)[1:]
        matching = [block for block in blocks if block.lstrip().startswith(f'"{ecosystem}"')]
        for block in matching:
            ignore = re.search(r"(?ms)^    ignore:\n(.*?)(?=^    \S|\Z)", block)
            entries = re.split(r"(?m)^      - dependency-name:", ignore[1] if ignore else "")[1:]
            if not any(entry.strip() in {f'"{dependency}"', f"'{dependency}'", dependency} for entry in entries):
                errors.append(f".github/dependabot.yml: {ecosystem} must ignore all {dependency} updates")
        if not matching:
            errors.append(f".github/dependabot.yml: missing {ecosystem} update policy")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    try:
        errors = check(args.root)
    except (KeyError, ValueError, OSError, subprocess.CalledProcessError) as error:
        print(f"Toolchain policy could not be checked: {error}", file=sys.stderr)
        return 1
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("Rust build selectors match rust-toolchain.toml; MSRV is independent.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
