import { expect, test } from '@playwright/test';

const email = process.env.ADMIN_EMAIL ?? '';
const password = process.env.ADMIN_PASSWORD ?? '';

test('Files upload, restore an exact version, and recover a trashed file', async ({ page }) => {
	test.skip(!email || !password, 'ADMIN_EMAIL and ADMIN_PASSWORD are required');
	test.setTimeout(90_000);
	const suffix = crypto.randomUUID();
	const original = `original ${suffix}`;
	let fileId: string | undefined;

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
	const filename = `h63-${suffix}.txt`;

	try {
		const uploaded = await api.post('/api/v1/files/upload', {
			headers,
			multipart: {
				name: filename,
				file: { name: filename, mimeType: 'text/plain', buffer: Buffer.from(original) }
			}
		});
		expect(uploaded.ok()).toBeTruthy();
		fileId = (await uploaded.json()).id;
		const updated = await api.put(`/api/v1/files/${fileId}`, {
			headers: { ...headers, 'If-Match': '1' },
			multipart: {
				file: { name: filename, mimeType: 'text/plain', buffer: Buffer.from(`changed ${suffix}`) }
			}
		});
		expect(updated.ok()).toBeTruthy();

		await page.goto('/files');
		const fileRow = page.getByRole('row').filter({ hasText: filename });
		await expect(fileRow).toBeVisible();
		await fileRow.getByRole('button', { name: 'Actions' }).click();
		await page.getByRole('menu').getByRole('button', { name: 'Version history' }).click();
		await expect(page.getByRole('heading', { name: `Version History: ${filename}` })).toBeVisible();
		const versionOne = page.locator('tr').filter({ hasText: 'v1' });
		await versionOne.getByRole('button', { name: 'Restore' }).click();
		await page.getByRole('button', { name: 'Restore Version' }).click();
		await expect(page.getByRole('heading', { name: `Version History: ${filename}` })).toHaveCount(
			0
		);
		const restoredContent = await api.get(`/api/v1/files/${fileId}/content`, { headers });
		expect(restoredContent.ok()).toBeTruthy();
		expect(await restoredContent.text()).toBe(original);

		await fileRow.getByRole('button', { name: 'Actions' }).click();
		await page.getByRole('menu').getByRole('button', { name: 'Delete' }).click();
		await page.getByRole('button', { name: 'Delete', exact: true }).last().click();
		await expect(fileRow).toHaveCount(0);
		await page.goto('/files?filter=deleted');
		const trashedRow = page.getByRole('row').filter({ hasText: filename });
		await expect(trashedRow).toBeVisible();
		await trashedRow.getByRole('button', { name: 'Actions' }).click();
		await page.getByRole('menu').getByRole('button', { name: 'Restore', exact: true }).click();
		await expect(trashedRow).toHaveCount(0);
		await page.goto('/files');
		await expect(page.getByRole('row').filter({ hasText: filename })).toBeVisible();
	} finally {
		if (fileId) {
			const trashed = await api.delete(`/api/v1/files/${fileId}`, { headers });
			const purged = await api.delete(`/api/v1/files/${fileId}/permanent`, { headers });
			expect(trashed.ok() || trashed.status() === 404).toBeTruthy();
			expect(purged.ok()).toBeTruthy();
		}
	}
});
