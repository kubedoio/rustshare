#!/usr/bin/env python3
"""Check that security claim records match their docs and test evidence."""

import argparse
from datetime import date
import re
import sys
import tempfile
import tomllib
from pathlib import Path

REGISTRY = Path("docs/security/claims.toml")
DOCS = Path("docs/security-model.md")
START = "<!-- security-claims:start -->"
END = "<!-- security-claims:end -->"
STATUSES = {"verified", "being-hardened", "operator-responsibility"}
RUST_TEST = re.compile(
    r"#\[(?:tokio::)?test\]\s*(?:(?:#\[[^\]]+\])\s*)*"
    r"(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\("
)


def check(root: Path) -> list[str]:
    root = root.resolve()
    errors = []
    try:
        data = tomllib.loads((root / REGISTRY).read_text())
        claims = data["claim"]
        if not isinstance(claims, list):
            raise ValueError("claim must be an array of tables")
    except (OSError, KeyError, TypeError, ValueError, tomllib.TOMLDecodeError) as error:
        return [f"invalid claims registry: {error}"]

    records = {}
    for index, claim in enumerate(claims, 1):
        label = f"claim #{index}"
        if not isinstance(claim, dict):
            errors.append(f"{label} must be a table")
            continue
        required = {"id", "doc", "claim", "status", "evidence", "last_reviewed"}
        missing = required - claim.keys()
        if missing:
            errors.append(f"{label} missing fields: {', '.join(sorted(missing))}")
            continue
        claim_id = claim["id"]
        if not isinstance(claim_id, str) or not re.fullmatch(r"[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+", claim_id):
            errors.append(f"{label} has invalid id")
            continue
        if claim_id in records:
            errors.append(f"duplicate claim id: {claim_id}")
            continue
        records[claim_id] = claim
        if not isinstance(claim["status"], str) or claim["status"] not in STATUSES:
            errors.append(f"{claim_id}: invalid status {claim['status']!r}")
        if not isinstance(claim["claim"], str) or not claim["claim"].strip():
            errors.append(f"{claim_id}: claim must be non-empty text")
        if not isinstance(claim["doc"], str) or "#" not in claim["doc"]:
            errors.append(f"{claim_id}: doc must contain a file and anchor")
        else:
            doc_path, anchor = claim["doc"].split("#", 1)
            path = (root / "docs" / doc_path).resolve()
            if not path.is_relative_to(root) or not path.is_file():
                errors.append(f"{claim_id}: documentation file does not exist: {doc_path}")
            elif anchor not in markdown_anchors(path.read_text()):
                errors.append(f"{claim_id}: documentation anchor does not exist: {claim['doc']}")
        if not isinstance(claim["evidence"], list) or not all(
            isinstance(item, str) for item in claim["evidence"]
        ):
            errors.append(f"{claim_id}: evidence must be a list of test identifiers")
            continue
        if claim["status"] == "verified" and not claim["evidence"]:
            errors.append(f"{claim_id}: verified claim requires evidence")
        for reference in claim["evidence"]:
            if not evidence_exists(root, reference):
                errors.append(f"{claim_id}: evidence test does not exist: {reference}")
        reviewed = claim["last_reviewed"]
        if not isinstance(reviewed, str):
            errors.append(f"{claim_id}: last_reviewed must be an ISO date string")
        else:
            try:
                date.fromisoformat(reviewed)
            except ValueError:
                errors.append(f"{claim_id}: last_reviewed must be an ISO date string")

    errors.extend(check_table(root / DOCS, records))
    return errors


def markdown_anchors(content: str) -> set[str]:
    anchors = set(re.findall(r'<a\s+(?:id|name)="([^"]+)"', content, re.IGNORECASE))
    for heading in re.findall(r"^#{1,6}\s+(.+?)\s*#*\s*$", content, re.MULTILINE):
        heading = re.sub(r"`([^`]*)`", r"\1", heading)
        heading = re.sub(r"\[([^]]+)\]\([^)]*\)", r"\1", heading)
        slug = re.sub(r"[^\w -]", "", heading.lower(), flags=re.UNICODE).replace(" ", "-")
        anchors.add(slug)
    return anchors


def evidence_exists(root: Path, reference: str) -> bool:
    if "::" not in reference:
        return False
    filename, function = reference.rsplit("::", 1)
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", function):
        return False
    path = (root / filename).resolve()
    if not path.is_relative_to(root) or not path.is_file():
        return False
    source = path.read_text()
    if path.suffix == ".rs":
        return function in RUST_TEST.findall(source)
    if path.suffix == ".py":
        return re.search(rf"^\s*def\s+{re.escape(function)}\s*\(", source, re.MULTILINE) is not None
    return False


def check_table(path: Path, records: dict[str, dict]) -> list[str]:
    try:
        content = path.read_text()
    except OSError as error:
        return [f"security claims table document cannot be read: {error}"]
    if content.count(START) != 1 or content.count(END) != 1:
        return ["security claims table markers are missing or duplicated"]
    table = content.split(START, 1)[1].split(END, 1)[0]
    rows = {}
    for line in table.splitlines():
        if not line.startswith("|"):
            continue
        columns = [cell.strip() for cell in line.strip("|").split("|")]
        if len(columns) != 4 or columns[0] in {"ID", "---"} or set(columns[0]) <= {"-", ":"}:
            continue
        claim_id, claim_text, status, evidence_cell = columns
        links = re.findall(r"\[([^]]+)\]\(([^)]*)\)", evidence_cell)
        if claim_id in rows:
            return [f"security claims table has duplicate ID: {claim_id}"]
        rows[claim_id] = (claim_text, status, links)
    errors = []
    if rows.keys() != records.keys():
        missing = sorted(records.keys() - rows.keys())
        extra = sorted(rows.keys() - records.keys())
        if missing:
            errors.append(f"security claims table missing registry IDs: {', '.join(missing)}")
        if extra:
            errors.append(f"security claims table has unregistered IDs: {', '.join(extra)}")
    for claim_id in records.keys() & rows.keys():
        claim = records[claim_id]
        claim_text, status, links = rows[claim_id]
        if claim_text != claim["claim"] or status != claim["status"]:
            errors.append(f"security claims table disagrees with registry for {claim_id}")
        expected_links = [
            (reference, "../" + reference.rsplit("::", 1)[0])
            for reference in claim["evidence"]
        ]
        if links != expected_links:
            errors.append(f"security claims table evidence links disagree with registry for {claim_id}")
    return errors


def self_test() -> int:
    with tempfile.TemporaryDirectory() as temporary_directory:
        root = Path(temporary_directory)
        (root / "docs/security").mkdir(parents=True)
        (root / "tests").mkdir()
        (root / "tests/claims.rs").write_text("#[test]\nfn claim_is_checked() {}\n")
        (root / "docs/security-model.md").write_text(
            "## Example\n\n"
            f"{START}\n| ID | Claim | Status | Evidence |\n| --- | --- | --- | --- |\n"
            "| SEC-SELF | Example claim | verified | "
            "[tests/claims.rs::claim_is_checked](../tests/claims.rs) |\n"
            f"{END}\n"
        )
        (root / REGISTRY).write_text(
            '[[claim]]\nid="SEC-SELF"\ndoc="security-model.md#example"\n'
            'claim="Example claim"\nstatus="verified"\n'
            'evidence=["tests/claims.rs::claim_is_checked"]\nlast_reviewed="2026-12-27"\n'
        )
        if check(root):
            print("security claims checker self-test failed", file=sys.stderr)
            return 1
    print("security claims checker self-test passed")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    errors = check(args.root)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("Security claims registry, documentation table, and evidence are consistent")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
