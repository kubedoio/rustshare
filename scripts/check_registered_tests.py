#!/usr/bin/env python3

import argparse
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path


def check_registered_tests(root: Path) -> int:
    root = root.resolve()
    server_dir = root / "backend/server"
    manifest = tomllib.loads((server_dir / "Cargo.toml").read_text())
    declared = {
        (server_dir / item["path"]).resolve()
        for item in manifest.get("test", [])
    }

    missing = [path for path in declared if not path.is_file()]
    if missing:
        for path in sorted(missing):
            print(
                f"Declared integration test file is missing: {path.relative_to(root)}",
                file=sys.stderr,
            )
        return 1

    scanned = []
    for directory in (root / "backend/tests", server_dir / "tests"):
        scanned.extend(
            path for path in sorted(directory.glob("*.rs")) if not path.name.startswith(".")
        )
    orphans = [path for path in scanned if path.resolve() not in declared]
    if orphans:
        for path in orphans:
            print(
                f"Unregistered integration test file: {path.relative_to(root)}",
                file=sys.stderr,
            )
        return 1

    print("All top-level integration test files are registered in Cargo.toml")
    return 0


def self_test() -> int:
    script = Path(__file__).resolve()
    with tempfile.TemporaryDirectory() as temporary_directory:
        root = Path(temporary_directory)
        (root / "backend/server/tests").mkdir(parents=True)
        (root / "backend/tests/common").mkdir(parents=True)
        manifest = root / "backend/server/Cargo.toml"
        manifest.write_text(
            '[package]\nname="fixture"\nversion="0.1.0"\nautotests=false\n'
            '[[test]]\nname="a_test"\npath="../tests/a_test.rs"\n'
            '[[test]]\nname="b_test"\npath="tests/b_test.rs"\n'
        )
        (root / "backend/tests/a_test.rs").write_text("")
        (root / "backend/tests/common/mod.rs").write_text("")
        (root / "backend/server/tests/b_test.rs").write_text("")

        def run() -> subprocess.CompletedProcess[str]:
            return subprocess.run(
                [sys.executable, str(script), "--root", str(root)],
                capture_output=True,
                text=True,
            )

        result = run()
        if result.returncode != 0:
            print(result.stdout + result.stderr, file=sys.stderr)
            raise SystemExit(1)

        orphan = root / "backend/tests/orphan_test.rs"
        orphan.write_text("")
        result = run()
        if result.returncode != 1 or "orphan_test.rs" not in result.stdout + result.stderr:
            print(result.stdout + result.stderr, file=sys.stderr)
            raise SystemExit(1)

        orphan.unlink()
        with manifest.open("a") as manifest_file:
            manifest_file.write(
                '[[test]]\nname="missing_test"\npath="../tests/missing_test.rs"\n'
            )
        result = run()
        if result.returncode != 1 or "missing_test.rs" not in result.stdout + result.stderr:
            print(result.stdout + result.stderr, file=sys.stderr)
            raise SystemExit(1)

        (root / "backend/tests/missing_test.rs").write_text("")
        result = run()
        if result.returncode != 0:
            print(result.stdout + result.stderr, file=sys.stderr)
            raise SystemExit(1)

    print("registered-test guard self-test passed")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parents[1],
    )
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    return check_registered_tests(args.root)


if __name__ == "__main__":
    raise SystemExit(main())
