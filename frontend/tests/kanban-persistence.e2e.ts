import { expect, test } from '@playwright/test';

const email = process.env.ADMIN_EMAIL ?? '';
const password = process.env.ADMIN_PASSWORD ?? '';

test('Kanban card edits, assignee, and checklist persist after reload', async ({ page }) => {
	test.skip(!email || !password, 'ADMIN_EMAIL and ADMIN_PASSWORD are required');
	test.setTimeout(90_000);

	await page.goto('/login');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill(password);
	await page.getByRole('button', { name: 'Sign in with password' }).click();
	await page.waitForURL('**/files');
	const csrf = (await page.context().cookies()).find(
		(cookie) => cookie.name === 'rustshare_csrf_token'
	)?.value;
	expect(csrf).toBeTruthy();
	const headers = { 'X-Rustshare-Csrf': decodeURIComponent(csrf!) };
	const api = page.context().request;
	const enabled = await api.post('/api/v1/admin/applications/io.elembra.kanban/enable', {
		headers
	});
	expect(enabled.ok()).toBeTruthy();
	const suffix = crypto.randomUUID();
	const boardResponse = await api.post('/api/v1/applications/kanban/boards', {
		headers,
		data: { title: `H63 ${suffix}` }
	});
	expect(boardResponse.ok()).toBeTruthy();
	const board = await boardResponse.json();
	const cardResponse = await api.post(`/api/v1/applications/kanban/boards/${board.id}/cards`, {
		headers,
		data: { title: `Card ${suffix}`, column_id: board.columns[0].id, content: 'Initial content' }
	});
	expect(cardResponse.ok()).toBeTruthy();
	const card = await cardResponse.json();
	try {
		const usersResponse = await api.get('/api/v1/applications/kanban/assignable-users', {
			headers
		});
		expect(usersResponse.ok()).toBeTruthy();
		const users = await usersResponse.json();
		expect(users.length).toBeGreaterThan(0);
		await page.goto('/apps/kanban');
		await page.getByText(board.title, { exact: true }).click();
		await page.getByRole('button', { name: card.title }).click();
		const titleInput = page.getByPlaceholder('Card Title');
		await titleInput.fill(`Edited ${suffix}`);
		await page.getByRole('button', { name: 'Assign' }).click();
		await page.getByRole('button', { name: new RegExp(users[0].display_name) }).click();
		const checklistInput = page.getByPlaceholder('+ Add an item');
		await checklistInput.fill(`Persist ${suffix}`);
		await checklistInput.press('Enter');
		await page.getByRole('button', { name: 'Save Changes' }).click();
		await expect(page.getByText('Saved')).toBeVisible();
		await page.reload();
		await page.getByText(board.title, { exact: true }).click();
		await page.getByRole('button', { name: `Edited ${suffix}` }).click();
		await expect(page.getByPlaceholder('Card Title')).toHaveValue(`Edited ${suffix}`);
		await expect(page.getByText(users[0].display_name, { exact: true })).toBeVisible();
		await expect(page.getByText(`Persist ${suffix}`, { exact: true })).toBeVisible();
	} finally {
		const deleted = await api.delete(`/api/v1/applications/kanban/cards/${card.id}`, { headers });
		expect(deleted.ok()).toBeTruthy();
		const archived = await api.post(`/api/v1/applications/kanban/boards/${board.id}/archive`, {
			headers
		});
		expect(archived.ok()).toBeTruthy();
	}
});
