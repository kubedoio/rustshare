import { expect, test } from '@playwright/test';

test.use({ locale: 'en-US', timezoneId: 'Europe/Berlin' });

for (const resourceType of ['file', 'folder'] as const) {
	test(`${resourceType} public share stays gated and reuses its session after reload`, async ({
		page
	}) => {
		const token = `synthetic-password-${resourceType}-share`;
		const correctPassword = '  exact password  ';
		const expiresAt = '2030-01-01T23:30:00.000Z';
		const resourceName =
			resourceType === 'file' ? 'Synthetic private document' : 'Synthetic private folder';
		let sessionRequests = 0;
		let authorizedInfoRequests = 0;
		let folderContentsRequests = 0;
		const unexpectedRequests: string[] = [];
		await page.clock.install({ time: new Date('2030-01-01T23:00:00.000Z') });

		await page.route('**/api/v1/public/share/**', async (route) => {
			const url = new URL(route.request().url());
			if (url.pathname.endsWith('/session') && route.request().method() === 'POST') {
				sessionRequests += 1;
				const password = (route.request().postDataJSON() as { password?: string }).password;
				if (password !== correctPassword) {
					await route.fulfill({ status: 401, json: { error: 'Unauthorized' } });
					return;
				}
				await route.fulfill({
					json: {
						session_token: 'synthetic-session',
						expires_at: expiresAt,
						permissions: 'View',
						upload_only: false
					}
				});
				return;
			}

			if (
				url.pathname === `/api/v1/public/share/${token}/info/session` &&
				route.request().method() === 'GET'
			) {
				expect(route.request().headers().authorization).toBe('Bearer synthetic-session');
				authorizedInfoRequests += 1;
				await route.fulfill({
					json: {
						resource_id: 'synthetic-file',
						resource_type: resourceType,
						name: resourceName,
						permissions: 'View',
						upload_only: false,
						file_size: resourceType === 'file' ? 10 : null,
						mime_type: resourceType === 'file' ? 'text/plain' : null,
						password_protected: true,
						expires_at: expiresAt
					}
				});
				return;
			}
			if (
				url.pathname === `/api/v1/public/share/${token}/folder/contents` &&
				route.request().method() === 'GET'
			) {
				expect(route.request().headers().authorization).toBe('Bearer synthetic-session');
				folderContentsRequests += 1;
				await route.fulfill({
					json: {
						folders: [],
						files: [],
						root_folder_id: 'synthetic-folder',
						current_folder_id: 'synthetic-folder',
						current_folder_name: resourceName,
						path: `/${resourceName}`
					}
				});
				return;
			}

			unexpectedRequests.push(url.pathname);
			await route.fulfill({ status: 404, json: { error: 'Unexpected public-share request' } });
		});

		await page.goto(`/share/${token}`);
		await expect(page.getByText('This share is password protected')).toBeVisible();
		await expect(page.getByText(resourceName)).toHaveCount(0);
		await expect(page.getByRole('button', { name: 'Download File' })).toHaveCount(0);
		await expect.poll(() => sessionRequests).toBe(1);
		await expect.poll(() => authorizedInfoRequests).toBe(0);
		await expect.poll(() => folderContentsRequests).toBe(0);

		await page.getByPlaceholder('Enter password').fill('wrong password');
		await page.getByRole('button', { name: 'Unlock Share' }).click();
		await expect(page.getByText('Unauthorized')).toBeVisible();
		await expect.poll(() => sessionRequests).toBe(2);
		await expect.poll(() => authorizedInfoRequests).toBe(0);

		await page.getByPlaceholder('Enter password').fill(correctPassword);
		await page.getByRole('button', { name: 'Unlock Share' }).click();
		await expect(page.getByRole('heading', { name: resourceName })).toBeVisible();
		if (resourceType === 'file') {
			await expect(page.getByRole('button', { name: 'Download File' })).toBeVisible();
		} else {
			await expect(page.getByText('Shared folder')).toBeVisible();
			await expect.poll(() => folderContentsRequests).toBe(1);
		}
		const expectedExpiry = await page.evaluate((date) => {
			return new Date(date).toLocaleDateString(undefined, {
				year: 'numeric',
				month: 'long',
				day: 'numeric',
				hour: '2-digit',
				minute: '2-digit'
			});
		}, expiresAt);
		await expect(page.getByText(/Expires on/)).toContainText(expectedExpiry);

		await page.reload();
		await expect(page.getByRole('heading', { name: resourceName })).toBeVisible();
		await expect.poll(() => sessionRequests).toBe(3);
		await expect.poll(() => authorizedInfoRequests).toBe(2);
		if (resourceType === 'folder') {
			await expect.poll(() => folderContentsRequests).toBe(2);
		}
		expect(unexpectedRequests).toEqual([]);
	});
}
