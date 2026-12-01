#!/usr/bin/env python3
"""Check DCO trailers and narrowly scoped append-only attestations in a Git range."""

from __future__ import annotations

import re
import subprocess
import sys

ATTESTATION_RE = re.compile(r"^DCO-Attestation: ([0-9a-fA-F]{40})$")
SIGNOFF_RE = re.compile(r"^Signed-off-by: (.+) <([^<>\s]+@[^<>\s]+)>$")
ONE_TIME_ATTESTATION = {
    "c97a778fce6eea8687f817514bc36ba63b8d8d30": ("Zoorpha", "aaron@kubedo.com"),
}


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], text=True, stderr=subprocess.PIPE).strip()


def commit_identity(commit: str) -> tuple[str, str, str]:
    name, email, message = git("show", "-s", "--format=%an%x00%ae%x00%B", commit).split("\x00", 2)
    return name, email, message


def attestation_identity_error(
    target: str,
    target_identity: tuple[str, str],
    attestor_identity: tuple[str, str],
    signed_off_identities: set[tuple[str, str]],
    pull_request_author: str | None,
) -> str | None:
    expected = ONE_TIME_ATTESTATION.get(target)
    if expected is None:
        return "target is not eligible for retroactive attestation"
    if target_identity != expected:
        return "target author does not match the one-time attestation identity"
    if attestor_identity != expected or expected not in signed_off_identities:
        return "author and Signed-off-by must match Zoorpha <aaron@kubedo.com>"
    if pull_request_author is not None and pull_request_author != "zoorpha":
        return "attestation PR must be authored by zoorpha"
    return None


def attestation_targets(
    commits: list[str], head: str, pull_request_author: str | None
) -> tuple[set[str], list[str]]:
    """Return the one eligible historical target with a valid author attestation."""
    targets: set[str] = set()
    errors: list[str] = []
    for attestation_commit in commits:
        _, _, message = commit_identity(attestation_commit)
        candidates = [line for line in message.splitlines() if line.startswith("DCO-Attestation:")]
        if not candidates:
            continue
        if len(candidates) != 1:
            errors.append(f"{attestation_commit}: expected exactly one DCO-Attestation trailer")
            continue
        match = ATTESTATION_RE.fullmatch(candidates[0])
        if not match:
            errors.append(f"{attestation_commit}: DCO-Attestation must name a full 40-character commit SHA")
            continue

        target = match.group(1).lower()
        try:
            resolved_target = git("rev-parse", "--verify", f"{target}^{{commit}}").lower()
            attestation_name, attestation_email, attestation_message = commit_identity(attestation_commit)
            target_name, target_email, _ = commit_identity(resolved_target)
        except subprocess.CalledProcessError:
            errors.append(f"{attestation_commit}: attested commit does not exist")
            continue

        if resolved_target != target:
            errors.append(f"{attestation_commit}: attestation does not use the exact full target SHA")
            continue
        if subprocess.run(
            ["git", "merge-base", "--is-ancestor", resolved_target, attestation_commit],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        ).returncode:
            errors.append(f"{attestation_commit}: attested commit is not an ancestor of the attestation")
            continue
        if subprocess.run(
            ["git", "merge-base", "--is-ancestor", attestation_commit, head],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        ).returncode:
            errors.append(f"{attestation_commit}: attestation is not an ancestor of the checked head")
            continue

        signoffs = [SIGNOFF_RE.fullmatch(line) for line in attestation_message.splitlines()]
        signed_off_identities = {
            (item.group(1), item.group(2)) for item in signoffs if item is not None
        }
        identity_error = attestation_identity_error(
            target,
            (target_name, target_email),
            (attestation_name, attestation_email),
            signed_off_identities,
            pull_request_author,
        )
        if identity_error:
            errors.append(f"{attestation_commit}: {identity_error}")
            continue
        targets.add(resolved_target)
    return targets, errors


def main() -> int:
    if len(sys.argv) not in (3, 5) or (len(sys.argv) == 5 and sys.argv[3] != "--pr-author"):
        print(f"usage: {sys.argv[0]} BASE HEAD [--pr-author LOGIN]", file=sys.stderr)
        return 2

    base, head = sys.argv[1:3]
    pull_request_author = sys.argv[4] if len(sys.argv) == 5 else None
    try:
        if subprocess.run(
            ["git", "merge-base", "--is-ancestor", base, head],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        ).returncode:
            print(f"ERROR: base {base} is not an ancestor of {head}", file=sys.stderr)
            return 1

        commits = git("rev-list", "--topo-order", f"{base}..{head}").splitlines()
        attested, attestation_errors = attestation_targets(commits, head, pull_request_author)
        for error in attestation_errors:
            print(f"ERROR: invalid DCO attestation: {error}", file=sys.stderr)
        for target in sorted(attested):
            print(f"Accepted append-only DCO attestation for {target}")

        missing = bool(attestation_errors)
        for commit in commits:
            parents = git("rev-list", "--parents", "-n", "1", commit).split()
            if len(parents) > 2:
                print(f"Skipping merge commit {commit}")
                continue

            author = git("show", "-s", "--format=%an", commit)
            if author == "dependabot[bot]":
                continue

            message = git("show", "-s", "--format=%B", commit)
            if "Signed-off-by:" not in message and commit not in attested:
                subject = git("show", "-s", "--format=%s", commit)
                print(f"ERROR: Commit {commit} is missing DCO sign-off: {subject}", file=sys.stderr)
                missing = True

        if missing:
            print("Every commit must include a DCO sign-off. Use: git commit -s", file=sys.stderr)
            return 1
        print("All commits have DCO sign-off or a valid append-only attestation")
        return 0
    except subprocess.CalledProcessError as error:
        print(f"ERROR: could not inspect Git commit range ({error.returncode})", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
