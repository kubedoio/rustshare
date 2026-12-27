import tempfile
import unittest
from pathlib import Path

import check_security_claims as checker


class SecurityClaimsCheckerTests(unittest.TestCase):
    def setUp(self):
        self.temporary_directory = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary_directory.name)
        (self.root / "docs/security").mkdir(parents=True)
        (self.root / "scripts").mkdir()
        (self.root / "tests").mkdir()
        (self.root / "tests/claims.rs").write_text(
            "#[tokio::test]\nasync fn cookie_flags_are_set() {}\n"
        )
        (self.root / "docs/security-model.md").write_text(
            "## Browser Sessions (Primary)\n\n"
            "<!-- security-claims:start -->\n"
            "| ID | Claim | Status | Evidence |\n"
            "| --- | --- | --- | --- |\n"
            "| SEC-COOKIE | Cookies use secure flags | verified | "
            "[tests/claims.rs::cookie_flags_are_set](../tests/claims.rs) |\n"
            "<!-- security-claims:end -->\n"
        )
        self.write_registry()

    def tearDown(self):
        self.temporary_directory.cleanup()

    def write_registry(self, *, status="verified", evidence='["tests/claims.rs::cookie_flags_are_set"]'):
        (self.root / "docs/security/claims.toml").write_text(
            "[[claim]]\n"
            'id = "SEC-COOKIE"\n'
            'doc = "security-model.md#browser-sessions-primary"\n'
            'claim = "Cookies use secure flags"\n'
            f'status = "{status}"\n'
            f"evidence = {evidence}\n"
            'last_reviewed = "2026-12-27"\n'
        )

    def test_valid_registry_and_docs_pass(self):
        self.assertEqual(checker.check(self.root), [])

    def test_verified_claim_requires_evidence(self):
        self.write_registry(evidence="[]")
        self.assertTrue(any("requires evidence" in error for error in checker.check(self.root)))

    def test_missing_evidence_test_fails(self):
        self.write_registry(evidence='["tests/claims.rs::missing_test"]')
        self.assertTrue(any("missing_test" in error for error in checker.check(self.root)))

    def test_missing_document_anchor_fails(self):
        path = self.root / "docs/security/claims.toml"
        path.write_text(path.read_text().replace("browser-sessions-primary", "missing-heading"))
        self.assertTrue(any("anchor does not exist" in error for error in checker.check(self.root)))

    def test_docs_registry_mismatch_fails(self):
        (self.root / "docs/security-model.md").write_text("no generated claims table\n")
        self.assertTrue(any("table" in error for error in checker.check(self.root)))

    def test_malformed_registry_fails_closed(self):
        (self.root / "docs/security/claims.toml").write_text("[[claim]\nid = [")
        self.assertTrue(any("invalid claims registry" in error for error in checker.check(self.root)))


if __name__ == "__main__":
    unittest.main()
