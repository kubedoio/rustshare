import { expect, test } from '@playwright/test';

test('password protected public share stays gated and reuses its session after reload', async ({
	page
}) => {
	const token = 'synthetic-password-share';
	const correctPassword = '  exact password  ';
	const expiresAt = new Date(Date.now() + 4 * 60 * 60 * 1000).toISOString();
	let sessionRequests = 0;
	let authorizedInfoRequests = 0;

	await page.route('**/api/v1/public/share/**', async (route) => {
		const url = new URL(route.request().url());
		if (url.pathname.endsWith('/session') && route.request().method() === 'POST') {
			sessionRequests += 1;
			const password = (route.request().postDataJSON() as { password?: string }).password;
			if (password !== correctPassword) {
				await route.fulfill({ status: 401, json: { error: 'Invalid password' } });
				return;
			}
			await route.fulfill({ json: { session_token: 'synthetic-session', expires_at: expiresAt } });
			return;
		}

		if (url.pathname.endsWith('/info/session')) {
			expect(route.request().headers().authorization).toBe('Bearer synthetic-session');
			authorizedInfoRequests += 1;
			await route.fulfill({
				json: {
					resource_id: 'synthetic-file',
					resource_type: 'file',
					name: 'Synthetic private document',
					permissions: 'View',
					upload_only: false,
					file_size: 10,
					mime_type: 'text/plain',
					password_protected: true,
					expires_at: expiresAt
				}
			});
			return;
		}

		await route.fulfill({ status: 404, json: { error: 'Unexpected public-share request' } });
	});

	await page.goto(`/share/${token}`);
	await expect(page.getByText('This share is password protected')).toBeVisible();
	await expect(page.getByText('Synthetic private document')).toHaveCount(0);
	await expect(page.getByRole('button', { name: 'Download File' })).toHaveCount(0);
	await expect.poll(() => sessionRequests).toBe(1);
	await expect.poll(() => authorizedInfoRequests).toBe(0);

	await page.getByPlaceholder('Enter password').fill('wrong password');
	await page.getByRole('button', { name: 'Unlock Share' }).click();
	await expect(page.getByText('Invalid password')).toBeVisible();
	await expect.poll(() => authorizedInfoRequests).toBe(0);

	await page.getByPlaceholder('Enter password').fill(correctPassword);
	await page.getByRole('button', { name: 'Unlock Share' }).click();
	await expect(page.getByText('Synthetic private document')).toBeVisible();
	await expect(page.getByRole('button', { name: 'Download File' })).toBeVisible();
	await expect(page.getByText(/Expires on/)).toContainText(
		new Date(expiresAt).toLocaleDateString(undefined, {
			year: 'numeric',
			month: 'long',
			day: 'numeric',
			hour: '2-digit',
			minute: '2-digit'
		})
	);

	await page.reload();
	await expect(page.getByText('Synthetic private document')).toBeVisible();
	await expect.poll(() => sessionRequests).toBe(3);
	await expect.poll(() => authorizedInfoRequests).toBe(2);
});
