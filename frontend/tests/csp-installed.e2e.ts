import { expect, test } from '@playwright/test';

const email = process.env.ADMIN_EMAIL ?? '';
const password = process.env.ADMIN_PASSWORD ?? '';

test.skip(!email || !password, 'requires the isolated disposable stack credentials');

test('enforcing CSP supports login, Notes editing, diagram tools, and same-origin WebSocket', async ({
	page
}) => {
	test.setTimeout(90_000);
	const cspViolations: string[] = [];
	const browserErrors: string[] = [];
	const externalFontRequests: string[] = [];
	let websocketConnected = false;
	let noteId: string | null = null;
	await page.addInitScript(() => {
		window.addEventListener('securitypolicyviolation', (event) => {
			(window as Window & { __cspViolations?: string[] }).__cspViolations ??= [];
			(window as Window & { __cspViolations?: string[] }).__cspViolations?.push(
				`${event.violatedDirective}: ${event.blockedURI}`
			);
		});
	});
	page.on('console', (message) => {
		if (message.type() === 'error') browserErrors.push(message.text());
		if (message.type() === 'error' && /content security policy|refused to/i.test(message.text())) {
			cspViolations.push(message.text());
		}
		if (message.text().includes('[WebSocket] Connected')) websocketConnected = true;
	});
	page.on('request', (request) => {
		if (
			request.resourceType() === 'font' &&
			new URL(request.url()).origin !== new URL(page.url()).origin
		) {
			externalFontRequests.push(request.url());
		}
	});
	const wsHandshake = page.waitForEvent('websocket', (socket) => {
		return new URL(socket.url()).pathname.endsWith('/api/ws');
	});

	await page.goto('/login');
	await page.getByLabel('Email').fill(email);
	await page.getByLabel('Password').fill(password);
	await page.getByRole('button', { name: 'Sign in with password' }).click();
	await page.waitForURL('**/files');
	await wsHandshake;
	await expect.poll(() => websocketConnected, { timeout: 15_000 }).toBe(true);
	await expect(page.getByRole('heading', { name: 'My Files' })).toBeVisible();

	const api = page.context().request;
	const csrf = (await page.context().cookies()).find(
		(cookie) => cookie.name === 'rustshare_csrf_token'
	)?.value;
	expect(csrf).toBeTruthy();
	const headers = { 'X-Rustshare-Csrf': decodeURIComponent(csrf!) };
	const title = `CSP smoke ${crypto.randomUUID()}`;
	const content = `# ${title}\n\nOriginal text.\n\n| Column A | Column B |\n| --- | --- |\n| one | two |\n\n- [ ] CSP task\n\n![CSP pixel](data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l2cAAAAASUVORK5CYII=)`;
	try {
		const created = await api.post('/api/v1/notes', { headers, data: { title, content } });
		expect(created.ok()).toBeTruthy();
		noteId = (await created.json()).id;
		await page.goto(`/apps/notes/${noteId}`);
		const editor = page.locator('.ProseMirror');
		await expect(editor).toBeVisible();
		await expect(editor.locator('table')).toBeVisible();
		await expect(editor.locator('ul[data-type="taskList"] li')).toHaveCount(1);
		await expect(editor.locator('img[src^="data:image/png"]')).toBeVisible();

		await editor.getByText('Original text.').click();
		await page.keyboard.press('End');
		await page.keyboard.type(' Edited under CSP.');
		const saved = page.waitForResponse(
			(response) =>
				response.url().endsWith(`/api/v1/notes/${noteId}`) && response.request().method() === 'PUT'
		);
		await page.getByRole('button', { name: 'Read', exact: true }).click();
		expect((await saved).ok()).toBeTruthy();

		await page.getByRole('button', { name: 'Edit', exact: true }).click();
		await editor.click();
		await page.keyboard.press('Control+End');
		await page.keyboard.press('Enter');
		await page.keyboard.type('/');
		const sketchOption = page.getByRole('option', { name: /Sketch Draw a hand-drawn diagram/ });
		await expect(sketchOption).toBeVisible();
		await sketchOption.dispatchEvent('click');
		await expect(page.getByRole('listbox', { name: 'Insert block' })).toHaveCount(0);
		try {
			await expect(page.locator('.excalidraw')).toBeVisible({ timeout: 15_000 });
		} catch (error) {
			throw new Error(`${error}\nBrowser errors: ${browserErrors.join('\n')}`, { cause: error });
		}

		await page.getByTestId('dropdown-menu-button').click({ timeout: 5_000 });
		await page.getByRole('button', { name: 'Mermaid to Excalidraw' }).click({ timeout: 5_000 });
		await expect(page.getByText('Mermaid Syntax')).toBeVisible({ timeout: 5_000 });
		const syntax = page.getByPlaceholder('Write Mermaid diagram defintion here...');
		await syntax.fill('flowchart TD\n  A[Start] --> B[Finish]');
		await expect(page.locator('.ttd-dialog-output-canvas-container canvas')).toBeVisible({
			timeout: 15_000
		});
	} finally {
		if (noteId) {
			const deleted = await api.delete(`/api/v1/notes/${noteId}`, { headers, timeout: 5_000 });
			if (!deleted.ok() && deleted.status() !== 404) {
				console.warn(`CSP smoke note cleanup returned HTTP ${deleted.status()}`);
			}
		}
	}

	await expect(
		page.evaluate(() => (window as Window & { __cspViolations?: string[] }).__cspViolations ?? [])
	).resolves.toEqual([]);
	expect(cspViolations).toEqual([]);
	expect(externalFontRequests).toEqual([]);
});
