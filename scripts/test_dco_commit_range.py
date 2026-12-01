"""Executable DCO range regressions using disposable Git histories."""

from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check_dco_commit_range.py").resolve()
REPOSITORY = SCRIPT.parents[1]
KNOWN_TARGET = "c97a778fce6eea8687f817514bc36ba63b8d8d30"
ZOORPHA = ("Zoorpha", "aaron@kubedo.com")
OTHER = ("Other Person", "other@example.invalid")


class DcoCommitRangeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.repo = Path(self.temp.name) / "repo"
        self.repo.mkdir()
        self.git("init", "-q")
        self.default_branch = self.git("branch", "--show-current")
        self.set_identity("Example Contributor", "example@example.invalid")
        (self.repo / "file.txt").write_text("base\n")
        self.git("add", "file.txt")
        self.git("commit", "-q", "-m", "base")
        self.base = self.git("rev-parse", "HEAD")

    def tearDown(self) -> None:
        self.temp.cleanup()

    def git(self, *args: str, cwd: Path | None = None) -> str:
        return subprocess.check_output(["git", *args], cwd=cwd or self.repo, text=True).strip()

    @staticmethod
    def set_identity_in(repo: Path, identity: tuple[str, str]) -> None:
        subprocess.run(["git", "config", "user.name", identity[0]], cwd=repo, check=True)
        subprocess.run(["git", "config", "user.email", identity[1]], cwd=repo, check=True)

    def set_identity(self, name: str, email: str) -> None:
        self.set_identity_in(self.repo, (name, email))

    @staticmethod
    def signoff(identity: tuple[str, str]) -> str:
        return f"\n\nSigned-off-by: {identity[0]} <{identity[1]}>"

    def commit(self, repo: Path, message: str, filename: str = "file.txt", content: str = "change\n") -> str:
        (repo / filename).write_text(content)
        subprocess.run(["git", "add", filename], cwd=repo, check=True)
        subprocess.run(["git", "commit", "-q", "-m", message], cwd=repo, check=True)
        return self.git("rev-parse", "HEAD", cwd=repo)

    def clone_with_c97(self, name: str) -> Path:
        clone = Path(self.temp.name) / name
        subprocess.run(
            ["git", "-c", "maintenance.auto=false", "clone", "--shared", "--no-checkout", str(REPOSITORY), str(clone)],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self.git("checkout", "-q", KNOWN_TARGET, cwd=clone)
        return clone

    def make_attestation(
        self, repo: Path, target: str, identity: tuple[str, str] = ZOORPHA, with_signoff: bool = True
    ) -> str:
        self.set_identity_in(repo, identity)
        (repo / "dco-attestation-test.txt").write_text("synthetic disposable DCO test fixture\n")
        subprocess.run(["git", "add", "dco-attestation-test.txt"], cwd=repo, check=True)
        message = f"Test DCO attestation\n\nDCO-Attestation: {target}"
        if with_signoff:
            message += self.signoff(ZOORPHA)
        subprocess.run(["git", "commit", "-q", "-m", message], cwd=repo, check=True)
        return self.git("rev-parse", "HEAD", cwd=repo)

    def check_range(
        self, repo: Path, base: str, head: str, pr_author: str | None = None
    ) -> subprocess.CompletedProcess[str]:
        command = ["python3", str(SCRIPT), base, head]
        if pr_author is not None:
            command.extend(["--pr-author", pr_author])
        return subprocess.run(command, cwd=repo, text=True, capture_output=True, env=os.environ.copy())

    def test_signed_source_commit_passes(self) -> None:
        head = self.commit(self.repo, "source change" + self.signoff(("Example Contributor", "example@example.invalid")))
        result = self.check_range(self.repo, self.base, head)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_rebase_preserved_signed_commit_passes(self) -> None:
        self.commit(self.repo, "rebased source change" + self.signoff(("Example Contributor", "example@example.invalid")))
        self.git("checkout", "-q", "-b", "target")
        self.commit(self.repo, "target change" + self.signoff(("Example Contributor", "example@example.invalid")), "target.txt", "target\n")
        self.git("checkout", "-q", self.default_branch)
        self.git("rebase", "-q", "target")
        head = self.git("rev-parse", "HEAD")
        result = self.check_range(self.repo, self.git("rev-parse", "target"), head)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_two_parent_merge_is_skipped_but_source_commits_are_checked(self) -> None:
        self.git("checkout", "-q", "-b", "source")
        self.commit(self.repo, "source change" + self.signoff(("Example Contributor", "example@example.invalid")))
        self.git("checkout", "-q", self.default_branch)
        self.commit(self.repo, "target change" + self.signoff(("Example Contributor", "example@example.invalid")), "target.txt", "target\n")
        self.git("merge", "--no-ff", "-q", "source", "-m", "Merge source")
        merge = self.git("rev-parse", "HEAD")
        result = self.check_range(self.repo, self.base, merge)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Skipping merge commit", result.stdout)

    def test_unsigned_source_in_merge_range_still_fails(self) -> None:
        self.git("checkout", "-q", "-b", "source")
        source = self.commit(self.repo, "unsigned source change")
        self.git("checkout", "-q", self.default_branch)
        self.commit(self.repo, "target change" + self.signoff(("Example Contributor", "example@example.invalid")), "target.txt", "target\n")
        self.git("merge", "--no-ff", "-q", "source", "-m", "Merge source")
        merge = self.git("rev-parse", "HEAD")
        result = self.check_range(self.repo, self.base, merge)
        self.assertEqual(result.returncode, 1)
        self.assertIn(source, result.stderr)

    def test_unsigned_squash_commit_fails(self) -> None:
        self.git("checkout", "-q", "-b", "source")
        self.commit(self.repo, "signed source" + self.signoff(("Example Contributor", "example@example.invalid")))
        self.git("checkout", "-q", self.default_branch)
        self.git("merge", "--squash", "-q", "source")
        self.git("commit", "-q", "-m", "Squash merge without source trailer")
        head = self.git("rev-parse", "HEAD")
        result = self.check_range(self.repo, self.base, head)
        self.assertEqual(result.returncode, 1)
        self.assertIn("missing DCO sign-off", result.stderr)

    def test_known_c97_ancestor_attestation_passes_only_for_zoorpha_pr(self) -> None:
        repo = self.clone_with_c97("known-c97")
        parent = self.git("rev-parse", f"{KNOWN_TARGET}^", cwd=repo)
        head = self.make_attestation(repo, KNOWN_TARGET)
        result = self.check_range(repo, parent, head, "zoorpha")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_arbitrary_sha_is_not_eligible_for_retroactive_attestation(self) -> None:
        repo = self.clone_with_c97("arbitrary-target")
        alternate = self.git("rev-parse", f"{KNOWN_TARGET}^", cwd=repo)
        parent = self.git("rev-parse", f"{KNOWN_TARGET}^", cwd=repo)
        head = self.make_attestation(repo, alternate)
        result = self.check_range(repo, parent, head, "zoorpha")
        self.assertEqual(result.returncode, 1)
        self.assertIn("target is not eligible", result.stderr)

    def test_forged_target_identity_is_rejected(self) -> None:
        repo = self.clone_with_c97("forged-identity")
        parent = self.git("rev-parse", f"{KNOWN_TARGET}^", cwd=repo)
        head = self.make_attestation(repo, KNOWN_TARGET, identity=OTHER)
        result = self.check_range(repo, parent, head, "zoorpha")
        self.assertEqual(result.returncode, 1)
        self.assertIn("author and Signed-off-by must match Zoorpha", result.stderr)

    def test_unsigned_attestation_commit_is_rejected(self) -> None:
        repo = self.clone_with_c97("unsigned-attestation")
        parent = self.git("rev-parse", f"{KNOWN_TARGET}^", cwd=repo)
        head = self.make_attestation(repo, KNOWN_TARGET, with_signoff=False)
        result = self.check_range(repo, parent, head, "zoorpha")
        self.assertEqual(result.returncode, 1)
        self.assertIn("author and Signed-off-by must match Zoorpha", result.stderr)

    def test_non_ancestor_attestation_is_rejected(self) -> None:
        repo = self.clone_with_c97("non-ancestor")
        parent = self.git("rev-parse", f"{KNOWN_TARGET}^", cwd=repo)
        self.git("checkout", "-q", parent, cwd=repo)
        head = self.make_attestation(repo, KNOWN_TARGET)
        result = self.check_range(repo, parent, head, "zoorpha")
        self.assertEqual(result.returncode, 1)
        self.assertIn("not an ancestor of the attestation", result.stderr)

    def test_attestation_pr_author_must_be_zoorpha(self) -> None:
        repo = self.clone_with_c97("wrong-pr-author")
        parent = self.git("rev-parse", f"{KNOWN_TARGET}^", cwd=repo)
        head = self.make_attestation(repo, KNOWN_TARGET)
        result = self.check_range(repo, parent, head, "attacker")
        self.assertEqual(result.returncode, 1)
        self.assertIn("attestation PR must be authored by zoorpha", result.stderr)


if __name__ == "__main__":
    unittest.main()
