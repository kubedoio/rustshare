# Issue #316 — Mail App Data Visibility: Design Proposal & Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the mail application landing on an empty mailbox after a successful IMAP setup (issue #316), and onboard the user to their mail data — entirely in the frontend, no backend changes.

**Architecture:** Root cause is frontend state handling: a forced `remote → saved` mailbox-view switch is persisted to `sessionStorage` as if it were a user choice, and the app never invalidates the `['mail-accounts']` query after settings changes, so a freshly configured account does not unblock the UI. The fix (1) only persists user-initiated view choices and reverts the forced switch in-session when an account appears, (2) invalidates the accounts query from the settings panel, (3) adds a success-state call-to-action after the IMAP test and a helpful empty state in the Saved mailbox.

**Tech Stack:** Svelte 5 runes (`$state`, `$effect`), TanStack Query via `$lib/query-compat`, Vitest + Testing Library. Backend (Axum/SQLx) is untouched.

> **Status:** Verified against main 2026-12-14 — checkboxes below are ticked where the current code proves the step; the TDD fail-first run and the manual smoke could not be re-verified and remain unticked.

---

## Background: comprehensive analysis

### Issue #316 (root cause, verified in production DB/logs)

1. `MailApplicationView.svelte:268-274` — when the accounts query resolves with **zero** accounts, an effect force-switches `mailboxView` from `'remote'` to `'saved'`.
2. `MailApplicationView.svelte:147-160` — a separate effect persists `{ mailboxView, selectedAccountId, selectedFolder, search }` to `sessionStorage` (`rustshare:mail-module:list-state`) on **every** reactive change, so the forced switch is persisted.
3. On next mount, `onMount` (lines 124-145) restores `mailboxView: 'saved'` even though an account now exists. The user lands on the **Saved to RustShare** mailbox, which is empty because nothing has been imported.
4. Nothing is ever imported automatically: account creation (`mail_service.rs:1197-1257`) is a pure DB insert + `MailAccountCreated` event; the import worker (`mail_import_worker.rs`) only claims jobs created by explicit import (`POST /api/v1/mail/accounts/{id}/import`) or archive (`POST /api/v1/mail/accounts/{id}/archive-jobs`) calls. The "Saved" view (`GET /api/v1/mail/messages`) therefore stays empty until the user discovers Save/Archive.

Secondary finding: `MailSettingsPanel.svelte` manages accounts through its own `loadMailAccounts()` fetches and never invalidates the TanStack `['mail-accounts']` query, so the mail view's `accountsQuery` is stale until a remount/refetch.

Server side verified healthy during diagnosis: `GET /mail/accounts/{id}/folders` and `GET /mail/accounts/{id}/messages?folder=INBOX` return live IMAP data (INBOX: 9,467 messages on the reporter's account).

### Current mail implementation map (analysis summary)

**Frontend** (`frontend/src/lib/components/apps/MailApplicationView.svelte`, 1379 lines)

- `MailboxView = 'remote' | 'drafts' | 'saved'`, default `'remote'` (line 67). User-switches go through `selectMailbox()` (lines 522-528); the account `<select>` onchange also sets `'remote'` (lines 728-731). Only the zero-account effect writes `mailboxView` outside user actions.
- Queries: `accountsQuery` (always on), `importJobsQuery` (always on, 3 s polling), `importedMessagesQuery` (fires once on mount, then gated to `mailboxView === 'saved'`), plus account/folder/draft/body/archive-job queries gated on selection.
- Saved-view empty state is a bare "No saved mail." (lines 1030-1032).
- Account setup lives in `frontend/src/lib/settings/MailSettingsPanel.svelte`: `handleAddMailAccount` (224-245), `handleTestImap` (315-327). Neither invalidates `['mail-accounts']`; neither offers a next step after success.
- Tests: `MailApplicationView.test.ts` mocks `$lib/api/mail` entirely and uses the real `queryClient` singleton; covers the zero-account Saved rendering (598-631) and persistence/restore (641-695) — but **no test pins the forced-switch side effect**, which is exactly the bug.

**Backend** (unchanged by this plan)

- Job modes: `imap_selected` (one-shot, ≤1000 UIDs, terminal-on-failure) and `imap_archive` (recurring folder rescan with UID watermark, optional date range, optional retention). Both store to `/Workspace/Mail/…` folders and surface in `GET /api/v1/mail/messages`.
- All import/archive endpoints already exist and work; nothing about the bug requires backend changes.

### Design decisions

| Decision | Choice | Rejected alternative | Why |
|---|---|---|---|
| Persisted state | Only user-initiated `mailboxView` changes are persisted; the forced zero-account switch never reaches `sessionStorage` | Version/migrate the stored shape | More moving parts for a 4-field object; explicit-write is smaller and provable |
| In-session revert | When an account appears and the view was force-switched, revert to `'remote'` | Leave the user on Saved | The forced state is not a user choice; keeping it repeats the bug within a session |
| First sync | CTA after successful IMAP test ("Open mail" + link to archive panel); **no** automatic archive job on account creation | Auto-create an `imap_archive` job at setup | Auto-pulling a whole mailbox (9k+ messages in the reporter's case) without explicit consent touches the connectors/imports safety boundary (AGENTS.md) and can hammer the IMAP server; opt-in CTA gives the same result with consent |
| Continuous sync | Out of scope | New sync mode / account-level cursor | Real feature (new account-level `last_uid` cursor, worker changes, ADR); not needed to fix #316 |

## File structure

- Modify: `frontend/src/lib/components/apps/MailApplicationView.svelte` — view-switch persistence, in-session revert, Saved empty-state copy
- Modify: `frontend/src/lib/components/apps/MailApplicationView.test.ts` — regression tests
- Modify: `frontend/src/lib/settings/MailSettingsPanel.svelte` — query invalidation, post-test CTA
- Modify: `CHANGELOG.md` — user-visible fix entry

## Task 1: Stop persisting the forced mailbox-view switch (+ in-session revert)

**Files:**
- Modify: `frontend/src/lib/components/apps/MailApplicationView.svelte` (state near line 67; persistence effect 147-160; zero-account effect 268-274; `selectMailbox` 522-528)
- Test: `frontend/src/lib/components/apps/MailApplicationView.test.ts`

- [x] **Step 1: Write the failing tests**

Add to `MailApplicationView.test.ts`, inside `describe('MailApplicationView', …)` (after the existing `'restores the list context from sessionStorage on mount'` test, ~line 695):

```ts
it('does not persist the forced saved view when no account is configured', async () => {
	mocks.listAccounts.mockResolvedValue([]);
	mocks.listMessagesPage.mockResolvedValue({
		messages: [],
		next_cursor_at: null,
		next_cursor_id: null
	});
	render(MailApplicationView, { module: testModule });

	// The forced switch still happens for this session…
	expect(await screen.findByRole('button', { name: 'Saved to RustShare' })).toBeTruthy();

	// …but it must not be persisted (issue #316).
	await waitFor(() => {
		const raw = sessionStorage.getItem('rustshare:mail-module:list-state');
		if (raw) {
			const saved = JSON.parse(raw!);
			expect(saved.mailboxView).not.toBe('saved');
		}
	});
});

it('returns to the remote mailbox in-session when an account appears after the forced switch', async () => {
	mocks.listAccounts.mockResolvedValue([]);
	render(MailApplicationView, { module: testModule });
	expect(await screen.findByRole('button', { name: 'Saved to RustShare' })).toBeTruthy();
	expect(screen.getByText(/No mail account configured/)).toBeTruthy();

	mocks.listAccounts.mockResolvedValue([account]);
	await queryClient.invalidateQueries({ queryKey: ['mail-accounts'] });

	// The forced switch is reverted once an account exists.
	expect(await screen.findByLabelText('Mail account')).toBeTruthy();
	expect(screen.getByRole('button', { name: /Inbox/ })).toBeTruthy();
});
```

- [ ] **Step 2: Run tests to verify they fail**

```bash
cd frontend && npx vitest run src/lib/components/apps/MailApplicationView.test.ts -t 'forced'
```

Expected: both new tests FAIL — the first sees `mailboxView: 'saved'` persisted; the second never leaves the Saved view.

- [x] **Step 3: Implement the fix in MailApplicationView.svelte**

(a) Add a flag next to the other `$state` declarations (after line 73, `let search = $state('');`):

```ts
	// Tracks whether the current 'saved' view came from the forced zero-account
	// switch rather than a user choice, so we can revert it and never persist it
	// (issue #316).
	let forcedSavedMailboxView = false;
```

(b) Replace the zero-account effect (lines 268-274) with a bidirectional version:

```ts
	$effect(() => {
		// With zero IMAP accounts the remote mailbox is unusable; land on the
		// Saved to RustShare mailbox so imported mail stays reachable. This is a
		// forced, non-persisted state: when an account appears we return to the
		// remote mailbox (issue #316).
		if ($accountsQuery.data && $accountsQuery.data.length === 0 && mailboxView === 'remote') {
			mailboxView = 'saved';
			forcedSavedMailboxView = true;
		} else if (
			$accountsQuery.data &&
			$accountsQuery.data.length > 0 &&
			forcedSavedMailboxView &&
			mailboxView === 'saved'
		) {
			mailboxView = 'remote';
			forcedSavedMailboxView = false;
		}
	});
```

(c) Make `mailboxView` persistence explicit: only user-initiated switches write it. Replace the persistence effect (lines 147-160) with:

```ts
	$effect(() => {
		if (!browser) return;
		const state: PersistedMailListState = {
			mailboxView,
			selectedAccountId,
			selectedFolder,
			search
		};
		try {
			// Preserve the user-chosen mailbox view: the forced zero-account
			// switch above must never be persisted (issue #316).
			const raw = sessionStorage.getItem(MAIL_LIST_STATE_KEY);
			const prev = raw ? (JSON.parse(raw) as Partial<PersistedMailListState>) : {};
			sessionStorage.setItem(
				MAIL_LIST_STATE_KEY,
				JSON.stringify({ ...state, mailboxView: prev.mailboxView ?? 'remote' })
			);
		} catch {
			// Persistence is best-effort (private mode / quota).
		}
	});
```

(d) Persist explicit user choices. In `selectMailbox` (lines 522-528), add one line; and update the account-`<select>` onchange (lines 728-731):

```ts
	function selectMailbox(view: MailboxView, folder: string | null = selectedFolder) {
		mailboxView = view;
		forcedSavedMailboxView = false;
		persistMailboxView(view);
		selectedFolder = folder;
		selectedMessage = null;
		selectedUids = [];
		mobilePane = 'list';
	}

	// Persists only user-chosen mailbox views; the forced zero-account switch
	// never reaches storage (issue #316).
	function persistMailboxView(view: MailboxView) {
		if (!browser) return;
		try {
			const raw = sessionStorage.getItem(MAIL_LIST_STATE_KEY);
			const prev = raw ? JSON.parse(raw) : {};
			sessionStorage.setItem(
				MAIL_LIST_STATE_KEY,
				JSON.stringify({ ...prev, mailboxView: view })
			);
		} catch {
			// Persistence is best-effort.
		}
	}
```

and in the template:

```svelte
						<select
							class="select-bordered select w-full select-sm"
							aria-label="Mail account"
							bind:value={selectedAccountId}
							onchange={() => {
								selectedFolder = null;
								mailboxView = 'remote';
								forcedSavedMailboxView = false;
								persistMailboxView('remote');
							}}
						>
```

- [x] **Step 4: Run the component tests**

```bash
cd frontend && npx vitest run src/lib/components/apps/MailApplicationView.test.ts
```

Expected: all tests PASS, including the two new ones and the pre-existing `'persists the list context to sessionStorage'` (it clicks "Saved to RustShare" → `selectMailbox` persists `'saved'` — unchanged behavior) and `'restores the list context from sessionStorage on mount'` (restore path untouched).

- [x] **Step 5: Commit**

```bash
git add frontend/src/lib/components/apps/MailApplicationView.svelte frontend/src/lib/components/apps/MailApplicationView.test.ts
git commit -s -m "fix(mail): stop persisting forced saved-mailbox view switch

Opening the mail module with no IMAP account force-switched the mailbox
view to 'saved' and persisted it, so after configuring an account the
app kept reopening on the empty Saved mailbox (issue #316).

Only user-initiated view changes are persisted now, and the forced
switch is reverted in-session once an account exists."
```

## Task 2: Refresh the mail view's account list after settings changes

**Files:**
- Modify: `frontend/src/lib/settings/MailSettingsPanel.svelte` (imports; `handleAddMailAccount` 224-245; `handleTestImap` 315-327)
- Test: `frontend/src/lib/settings/MailSettingsPanel.test.ts` (exists — extend if a natural case presents itself; otherwise the existing suite must stay green)

- [x] **Step 1: Implement invalidation**

At the top of `frontend/src/lib/settings/MailSettingsPanel.svelte`, add the import (keep imports sorted per existing style):

```ts
	import { queryClient } from '$lib/query-client';
```

In `handleAddMailAccount`, after `await selectMailAccount(account.id);` add:

```ts
			// The mail module caches ['mail-accounts']; a stale cache keeps the
			// zero-account state alive after setup (issue #316).
			await queryClient.invalidateQueries({ queryKey: ['mail-accounts'] });
```

In `handleTestImap`, after `await loadMailAccounts();` (line 321) add the same line.

- [x] **Step 2: Verify**

```bash
cd frontend && npm run check && npx vitest run src/lib/settings/MailSettingsPanel.test.ts
```

Expected: `npm run check` clean; `MailSettingsPanel.test.ts` passes. Note: the invalidation line is best-effort async after the existing `loadMailAccounts()`; existing tests mock `$lib/api/mail` and do not assert TanStack cache state, so no test changes are required in this step.

- [x] **Step 3: Commit**

```bash
git add frontend/src/lib/settings/MailSettingsPanel.svelte
git commit -s -m "fix(mail): invalidate mail-accounts query after account setup"
```

## Task 3: Onboarding — post-test CTA and Saved empty-state hint

**Files:**
- Modify: `frontend/src/lib/settings/MailSettingsPanel.svelte` (success path of `handleTestImap`; template near the test button)
- Modify: `frontend/src/lib/components/apps/MailApplicationView.svelte` (Saved empty state, lines 1030-1032)

- [x] **Step 1: Add the post-test call-to-action**

In `MailSettingsPanel.svelte`, extend `handleTestImap`'s success path:

```ts
	async function handleTestImap() {
		if (!selectedMailAccountId) return;
		testingImap = true;
		try {
			await mailApi.testAccount(selectedMailAccountId);
			toastStore.show('Incoming mail (IMAP) connection successful', 'success');
			imapTestSucceeded = true;
			await loadMailAccounts();
			await queryClient.invalidateQueries({ queryKey: ['mail-accounts'] });
		} catch (error) {
			toastStore.show(error instanceof Error ? error.message : 'IMAP connection failed', 'error');
		} finally {
			testingImap = false;
		}
	}
```

Add the state (with the other `let … = $state(…)` declarations near the top of the script):

```ts
	let imapTestSucceeded = $state(false);
```

and reset it when switching accounts — find the existing `selectMailAccount` function and add `imapTestSucceeded = false;` as its first statement.

Then render the CTA. In the sticky action footer, immediately after the "Test incoming mail" button (the `<button … onclick={handleTestImap}>…Test incoming mail</button>` block ending at `MailSettingsPanel.svelte:907`), insert:

```svelte
				{#if imapTestSucceeded}
					<div class="flex w-full flex-wrap items-center gap-2 text-sm" role="status">
						<span class="text-success">Connection works.</span>
						<a class="btn btn-primary btn-sm" href="/apps/mail">Open mail</a>
						<span class="text-base-content/60">
							Your mail loads in the Remote mailbox. To keep copies inside RustShare, use
							Archive below or Save messages from the app.
						</span>
					</div>
				{/if}
```

- [x] **Step 2: Improve the Saved empty state**

In `MailApplicationView.svelte`, replace the bare empty state (lines 1030-1032):

```svelte
								{:else}<p class="p-8 text-center text-sm text-base-content/50">
									No saved mail.
								</p>{/each}
```

with:

```svelte
								{:else}<div class="p-8 text-center text-sm text-base-content/50">
									<p>No saved mail.</p>
									<p class="mt-1">
										Open the Remote mailbox and use Save on a message, or archive a folder
										from the mail settings, to keep copies here.
									</p>
								</div>{/each}
```

- [x] **Step 3: Run checks**

```bash
cd frontend && npm run check && npx vitest run src/lib/components/apps/MailApplicationView.test.ts
```

Expected: type check clean; component tests pass (the zero-account test asserts `getByText(/No mail account configured/)` and Saved rendering — the empty-state change only alters the zero-results branch, which that test does not hit because it mocks one saved message).

- [x] **Step 4: Commit**

```bash
git add frontend/src/lib/settings/MailSettingsPanel.svelte frontend/src/lib/components/apps/MailApplicationView.svelte
git commit -s -m "feat(mail): guide users to their mail after IMAP setup

After a successful connection test, offer an 'Open mail' action and
explain where mail appears. The Saved mailbox empty state now explains
how to populate it (issue #316)."
```

## Task 4: Full frontend baseline + CHANGELOG

**Files:**
- Modify: `CHANGELOG.md`

- [x] **Step 1: Add the changelog entry**

Under `[Unreleased]` → `### Fixed` (the `### Fixed` heading already exists at `CHANGELOG.md:41`), add as the first entry:

```markdown
- Fixed: mail module no longer reopens on the empty Saved mailbox after IMAP
  account setup; the forced view switch is no longer persisted and reverts
  once an account exists (#316)
```

- [x] **Step 2: Run the full frontend baseline**

```bash
cd frontend && npm install && npm run check && npm run lint && npm run test && npm run build
```

Expected: all green.

- [ ] **Step 3: Manual smoke (local stack)**

With `docker compose up -d` running, verify against the live deployment:

1. In a private/incognito window: open the mail module with no account → Saved view shows, no errors in browser console.
2. Configure the IMAP account in settings → test succeeds → "Connection works. Open mail" appears → click it → Remote mailbox shows INBOX with messages.
3. Reload the mail module → still lands on Remote (previously it would land on empty Saved).

- [x] **Step 4: Commit**

```bash
git add CHANGELOG.md
git commit -s -m "docs: changelog for issue #316 mail view fix"
```

## Out of scope (documented for follow-up)

- **Automatic first archive** (auto-create an `imap_archive` job on account creation): rejected — pulls the entire mailbox without explicit consent; touches connectors/imports safety boundary.
- **Continuous background sync** (account-level UID cursor + recurring lightweight sync): real feature requiring backend design (new account cursor columns or sync-mode job), an ADR, and security review. File separately if desired.
