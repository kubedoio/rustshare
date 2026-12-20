import unittest
from pathlib import Path


TEST = (Path(__file__).resolve().parents[1] / "frontend/tests/kanban-persistence.e2e.ts").read_text()


class KanbanPersistenceCleanupTest(unittest.TestCase):
    def test_setup_is_inside_cleanup_scope_and_partial_setup_is_tracked(self):
        self.assertLess(TEST.index("\ttry {"), TEST.index("await page.goto('/login')"))
        self.assertLess(TEST.index("boardId = board.id"), TEST.index("/cards`, {"))
        self.assertIn("let cardId: string | undefined", TEST)
        self.assertIn("let boardId: string | undefined", TEST)

    def test_cleanup_is_independent_bounded_and_does_not_replace_primary_failure(self):
        self.assertIn("const attemptCleanup = async", TEST)
        self.assertNotIn("failed ||=", TEST)
        self.assertEqual(TEST.count("timeout: 5_000"), 2)
        self.assertLess(
            TEST.index("await attemptCleanup", TEST.index("finally {")),
            TEST.index("if (boardId)", TEST.index("finally {")),
        )
        self.assertIn("if (failed && primaryError) console.error('Kanban fixture cleanup failed')", TEST)
        self.assertIn("else expect(failed, 'Kanban fixture cleanup').toBe(false)", TEST)

    def test_assignee_selection_is_unique_and_scoped_to_the_open_card_dialog(self):
        self.assertLess(
            TEST.index("await page.getByRole('button', { name: card.title }).click()"),
            TEST.index("const cardDialog = page.getByRole('dialog')"),
        )
        self.assertIn("const cardDialog = page.getByRole('dialog')", TEST)
        self.assertIn("cardDialog.getByRole('button', { name: 'Assign', exact: true }).click()", TEST)
        self.assertIn("const assigneeMenu = cardDialog.locator('.assignee-menu')", TEST)
        self.assertIn("await expect(assigneeOption).toHaveCount(1)", TEST)
        self.assertIn("await expect(assigneeOption).toBeVisible()", TEST)


if __name__ == "__main__":
    unittest.main()
