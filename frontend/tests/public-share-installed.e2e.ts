import { expect, test, type BrowserContext } from '@playwright/test';
import { randomUUID, createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';

const email = process.env.ADMIN_EMAIL ?? '';
const password = process.env.ADMIN_PASSWORD ?? '';
test.use({ locale: 'en-US', timezoneId: 'Europe/Berlin' });

test('real public shares gate metadata, preserve sessions, expire, and revoke', async ({
	browser,
	page
}) => {
	if (!email || !password) test.skip(true, 'Requires the disposable installed public-share stack');
	test.setTimeout(180_000);
	const run = randomUUID();
	const fileName = `acceptance-${run}.txt`;
	const folderName = `acceptance-${run}`;
	const fileBytes = Buffer.from(`synthetic public share ${run}\n`);
	const secret = `  exact ${run} password  `;
	let fileId = '';
	let folderId = '';
	let nestedFileId = '';
	const shareIds: string[] = [];
	const readers: BrowserContext[] = [];
	const evidence: Record<string, string> = {};
	const adminApi = page.request;
	let reader: BrowserContext | undefined;
	try {
		await page.goto('/login');
		await page.getByLabel('Email').fill(email);
		await page.getByLabel('Password').fill(password);
		await page.getByRole('button', { name: 'Sign in with password' }).click();
		await page.waitForURL('**/files');
		const csrf = (await page.context().cookies()).find((c) => c.name === 'rustshare_csrf_token');
		expect(csrf).toBeTruthy();
		const headers = { 'X-Rustshare-Csrf': decodeURIComponent(csrf!.value) };
		const uploaded = await adminApi.post('/api/v1/files/upload', {
			headers,
			multipart: {
				file: { name: fileName, mimeType: 'text/plain', buffer: fileBytes },
				name: fileName
			}
		});
		expect(uploaded.ok()).toBeTruthy();
		fileId = (await uploaded.json()).id;
		const folder = await adminApi.post('/api/v1/folders', { headers, data: { name: folderName } });
		expect(folder.ok()).toBeTruthy();
		folderId = (await folder.json()).id;
		const nested = await adminApi.post('/api/v1/files/upload', {
			headers,
			multipart: {
				file: { name: fileName, mimeType: 'text/plain', buffer: fileBytes },
				name: fileName,
				parent_folder_id: folderId
			}
		});
		expect(nested.ok()).toBeTruthy();
		nestedFileId = (await nested.json()).id;

		const createShare = async (type: 'file' | 'folder', id: string, expires_at?: string) => {
			const response = await adminApi.post(
				`/api/v1/${type === 'file' ? 'files' : 'folders'}/${id}/shares`,
				{
					headers,
					data: { permissions: 'View', password: secret, ...(expires_at ? { expires_at } : {}) }
				}
			);
			expect(response.status()).toBe(201);
			const body = await response.json();
			if (expires_at)
				expect(new Date(body.expires_at).getTime()).toBe(new Date(expires_at).getTime());
			shareIds.push(body.id);
			return body.share_token as string;
		};
		const createFileShareFromOwnerUi = async (localExpiry: string) => {
			const rootContents = await adminApi.get('/api/v1/folders/root/contents');
			expect(rootContents.ok()).toBeTruthy();
			const listedFile = (await rootContents.json()).files.find(
				(file: { id: string; effective_permission?: string }) => file.id === fileId
			);
			expect(listedFile).toBeTruthy();
			expect(listedFile.effective_permission ?? 'Admin').toBe('Admin');
			const refreshed = page.waitForResponse(
				(response) =>
					response.url().endsWith('/api/v1/folders/root/contents') &&
					response.request().method() === 'GET'
			);
			await page.reload();
			await refreshed;
			const fileRow = page.getByRole('row').filter({ hasText: fileName });
			await expect(fileRow).toHaveCount(1);
			const actions = fileRow.getByRole('button', { name: 'Actions' });
			await expect(actions).toBeVisible();
			await actions.click({ timeout: 10_000 });
			const menu = page.getByRole('menu');
			await expect(menu).toBeVisible();
			const shareAction = menu.getByRole('button', { name: 'Share', exact: true });
			await expect(shareAction).toBeVisible();
			await shareAction.click({ timeout: 10_000 });
			await page.locator('#password').fill(secret);
			await page.locator('#expires-at').fill(localExpiry);
			const created = page.waitForResponse(
				(response) =>
					response.url().endsWith(`/api/v1/files/${fileId}/shares`) &&
					response.request().method() === 'POST'
			);
			await page.getByRole('button', { name: 'Generate Link' }).click();
			const response = await created;
			expect(response.status()).toBe(201);
			const body = await response.json();
			shareIds.push(body.id);
			const ownerExpiry = await page.evaluate((instant) => {
				return new Intl.DateTimeFormat('en-US', {
					year: 'numeric',
					month: 'short',
					day: 'numeric',
					hour: 'numeric',
					minute: '2-digit'
				}).format(new Date(instant));
			}, body.expires_at);
			await expect(page.getByText(`Expires: ${ownerExpiry}`, { exact: true })).toBeVisible();
			await page.getByRole('button', { name: 'Close', exact: true }).click();
			return { token: body.share_token as string, expires_at: body.expires_at as string };
		};
		const openReader = async (): Promise<BrowserContext> => {
			const context = await browser.newContext({ locale: 'en-US', timezoneId: 'Europe/Berlin' });
			await context.newPage();
			readers.push(context);
			return context;
		};
		const unlock = async (context: BrowserContext, token: string, resourceName: string) => {
			const recipient = context.pages()[0];
			await recipient.goto(`/share/${token}`);
			await expect(recipient.getByText('This share is password protected')).toBeVisible();
			await expect(recipient.getByRole('heading', { name: resourceName })).toHaveCount(0);
			await expect(recipient.getByText(resourceName, { exact: true })).toHaveCount(0);
			if (resourceName === folderName)
				await expect(recipient.getByRole('row').filter({ hasText: fileName })).toHaveCount(0);
			await recipient.getByPlaceholder('Enter password').fill('wrong');
			await recipient.getByRole('button', { name: 'Unlock Share' }).click();
			await expect(recipient.getByText('Unauthorized')).toBeVisible();
			await expect(recipient.getByText(resourceName, { exact: true })).toHaveCount(0);
			if (resourceName === folderName)
				await expect(recipient.getByRole('row').filter({ hasText: fileName })).toHaveCount(0);
			await recipient.getByPlaceholder('Enter password').fill(secret);
			await recipient.getByRole('button', { name: 'Unlock Share' }).click();
			return recipient;
		};

		const fileToken = await createShare('file', fileId);
		reader = await openReader();
		let recipient = await unlock(reader, fileToken, fileName);
		await expect(recipient.getByRole('heading', { name: fileName })).toBeVisible();
		const download = recipient.waitForEvent('download');
		await recipient.getByRole('button', { name: 'Download File' }).click();
		const downloaded = await download;
		const downloadPath = await downloaded.path();
		expect(downloadPath).toBeTruthy();
		const fs = await import('node:fs/promises');
		expect(
			createHash('sha256')
				.update(await fs.readFile(downloadPath!))
				.digest('hex')
		).toBe(createHash('sha256').update(fileBytes).digest('hex'));
		await recipient.reload();
		await expect(recipient.getByRole('heading', { name: fileName })).toBeVisible();
		evidence.file_password_reload_download = 'passed';
		await reader.close();
		reader = undefined;

		const folderToken = await createShare('folder', folderId);
		reader = await openReader();
		recipient = await unlock(reader, folderToken, folderName);
		await expect(recipient.getByRole('heading', { name: folderName })).toBeVisible();
		await expect(recipient.getByRole('row').filter({ hasText: fileName })).toBeVisible();
		evidence.folder_password_metadata = 'passed';
		await reader.close();
		reader = undefined;

		const selectedLocalTime = await page.evaluate(() => {
			const future = new Date(Date.now() + 48 * 60 * 60 * 1000);
			future.setSeconds(0, 0);
			const pad = (value: number) => String(value).padStart(2, '0');
			return `${future.getFullYear()}-${pad(future.getMonth() + 1)}-${pad(future.getDate())}T${pad(future.getHours())}:${pad(future.getMinutes())}`;
		});
		const expectedInstant = await page.evaluate(
			(local) => new Date(local).toISOString(),
			selectedLocalTime
		);
		const uiShare = await createFileShareFromOwnerUi(selectedLocalTime);
		expect(new Date(uiShare.expires_at).toISOString()).toBe(expectedInstant);
		reader = await openReader();
		recipient = await unlock(reader, uiShare.token, fileName);
		await expect(recipient.getByText(/Expires on/)).toBeVisible();
		const localExpiry = await recipient.evaluate((instant) => {
			return new Intl.DateTimeFormat('en-US', {
				year: 'numeric',
				month: 'long',
				day: 'numeric',
				hour: '2-digit',
				minute: '2-digit',
				timeZone: 'Europe/Berlin'
			}).format(new Date(instant));
		}, expectedInstant);
		await expect(recipient.getByText(/Expires on/)).toContainText(localExpiry);
		evidence.expiry_timezone_display = 'passed';
		await reader.close();
		reader = undefined;

		const fewHoursLocalTime = await page.evaluate(() => {
			const future = new Date(Date.now() + 3 * 60 * 60 * 1000);
			future.setSeconds(0, 0);
			const pad = (value: number) => String(value).padStart(2, '0');
			return `${future.getFullYear()}-${pad(future.getMonth() + 1)}-${pad(future.getDate())}T${pad(future.getHours())}:${pad(future.getMinutes())}`;
		});
		const fewHoursExpectedInstant = await page.evaluate(
			(local) => new Date(local).toISOString(),
			fewHoursLocalTime
		);
		const fewHoursShare = await createFileShareFromOwnerUi(fewHoursLocalTime);
		expect(new Date(fewHoursShare.expires_at).toISOString()).toBe(fewHoursExpectedInstant);
		const hoursRemaining = new Date(fewHoursShare.expires_at).getTime() - Date.now();
		expect(hoursRemaining).toBeGreaterThan(2 * 60 * 60 * 1000);
		expect(hoursRemaining).toBeLessThan(3 * 60 * 60 * 1000 + 60_000);
		reader = await openReader();
		recipient = await unlock(reader, fewHoursShare.token, fileName);
		await expect(recipient.getByRole('heading', { name: fileName })).toBeVisible();
		const fewHoursLocalExpiry = await recipient.evaluate((instant) => {
			return new Intl.DateTimeFormat('en-US', {
				year: 'numeric',
				month: 'long',
				day: 'numeric',
				hour: '2-digit',
				minute: '2-digit',
				timeZone: 'Europe/Berlin'
			}).format(new Date(instant));
		}, fewHoursExpectedInstant);
		await expect(recipient.getByText(/Expires on/)).toContainText(fewHoursLocalExpiry);
		await page.goto('/shares');
		await expect(page.getByText('3h left', { exact: true })).toBeVisible();
		evidence.few_hours_expiry_owner_and_recipient_views = 'passed';
		await reader.close();
		reader = undefined;

		const nearExpiry = new Date(Date.now() + 3_600_000).toISOString();
		const expiringToken = await createShare('file', fileId, nearExpiry);
		reader = await openReader();
		recipient = await unlock(reader, expiringToken, fileName);
		await expect(recipient.getByRole('heading', { name: fileName })).toBeVisible();
		const expiryInfoStatuses: number[] = [];
		recipient.on('response', (response) => {
			if (response.url().includes('/info/session')) expiryInfoStatuses.push(response.status());
		});
		const project = process.env.PUBLIC_SHARE_COMPOSE_PROJECT;
		const envFile = process.env.PUBLIC_SHARE_COMPOSE_ENV;
		const composeOverride = process.env.PUBLIC_SHARE_COMPOSE_OVERRIDE;
		const root = process.env.PUBLIC_SHARE_REPO_ROOT;
		expect(project).toBeTruthy();
		expect(envFile).toBeTruthy();
		expect(composeOverride).toBeTruthy();
		expect(root).toBeTruthy();
		const expiresShareId = shareIds.at(-1)!;
		expect(expiresShareId).toMatch(/^[0-9a-f-]{36}$/i);
		const expiryUpdate = execFileSync(
			'docker',
			[
				'compose',
				'-p',
				project!,
				'--env-file',
				envFile!,
				'-f',
				'docker-compose.restore-drill.yml',
				'-f',
				composeOverride!,
				'exec',
				'-T',
				'postgres',
				'psql',
				'-U',
				'rustshare',
				'-d',
				'rustshare',
				'-v',
				'ON_ERROR_STOP=1',
				'-c',
				`UPDATE shares SET expires_at = NOW() - INTERVAL '1 second' WHERE id = '${expiresShareId}' RETURNING id`
			],
			{ cwd: root, encoding: 'utf8' }
		);
		expect(expiryUpdate).toContain(expiresShareId);
		await recipient.reload();
		await expect.poll(() => expiryInfoStatuses.at(-1), { timeout: 15_000 }).toBe(410);
		await expect(recipient.getByRole('heading', { name: 'Share Expired' })).toBeVisible();
		await reader.close();
		reader = undefined;
		const expiryFresh = await openReader();
		await expiryFresh.pages()[0].goto(`/share/${expiringToken}`);
		await expect(
			expiryFresh.pages()[0].getByRole('heading', { name: 'Share Expired' })
		).toBeVisible();
		await expiryFresh.close();
		evidence.expiry_denial = 'passed';

		const revokeToken = await createShare('file', fileId);
		reader = await openReader();
		recipient = await unlock(reader, revokeToken, fileName);
		const revoke = await adminApi.delete(`/api/v1/shares/${shareIds.at(-1)}`, { headers });
		expect(revoke.status()).toBe(204);
		await recipient.reload();
		await expect(recipient.getByRole('heading', { name: 'Share Not Found' })).toBeVisible();
		const fresh = await openReader();
		await fresh.pages()[0].goto(`/share/${revokeToken}`);
		await expect(fresh.pages()[0].getByRole('heading', { name: 'Share Not Found' })).toBeVisible();
		await fresh.close();
		evidence.revocation_existing_and_fresh = 'passed';
	} finally {
		await Promise.all(readers.map((context) => context.close().catch(() => undefined)));
		let cleanupSucceeded = true;
		if (fileId || folderId) {
			const csrf = (await page.context().cookies()).find((c) => c.name === 'rustshare_csrf_token');
			const headers: Record<string, string> = csrf
				? { 'X-Rustshare-Csrf': decodeURIComponent(csrf.value) }
				: {};
			for (const id of shareIds) {
				const response = await adminApi
					.delete(`/api/v1/shares/${id}`, { headers })
					.catch(() => undefined);
				cleanupSucceeded &&= response?.status() === 204 || response?.status() === 404;
			}
			if (fileId) {
				const softDelete = await adminApi
					.delete(`/api/v1/files/${fileId}`, { headers })
					.catch(() => undefined);
				cleanupSucceeded &&= softDelete?.status() === 204 || softDelete?.status() === 404;
				if (softDelete?.status() === 204) {
					const response = await adminApi
						.delete(`/api/v1/files/${fileId}/permanent`, { headers })
						.catch(() => undefined);
					cleanupSucceeded &&= response?.status() === 204 || response?.status() === 404;
				}
			}
			if (nestedFileId) {
				const softDelete = await adminApi
					.delete(`/api/v1/files/${nestedFileId}`, { headers })
					.catch(() => undefined);
				cleanupSucceeded &&= softDelete?.status() === 204 || softDelete?.status() === 404;
				if (softDelete?.status() === 204) {
					const response = await adminApi
						.delete(`/api/v1/files/${nestedFileId}/permanent`, { headers })
						.catch(() => undefined);
					cleanupSucceeded &&= response?.status() === 204 || response?.status() === 404;
				}
			}
			if (folderId) {
				const softDelete = await adminApi
					.delete(`/api/v1/folders/${folderId}`, { headers })
					.catch(() => undefined);
				cleanupSucceeded &&= softDelete?.status() === 204 || softDelete?.status() === 404;
				if (softDelete?.status() === 204) {
					const response = await adminApi
						.delete(`/api/v1/folders/${folderId}/permanent`, { headers })
						.catch(() => undefined);
					cleanupSucceeded &&= response?.status() === 204 || response?.status() === 404;
				}
			}
		}
		evidence.synthetic_cleanup =
			fileId || folderId ? (cleanupSucceeded ? 'passed' : 'failed') : 'not_needed';
		// Evidence contains scenario outcomes only; never persist tokens, links, passwords, cookies, or response bodies.
		const evidencePath = process.env.PUBLIC_SHARE_EVIDENCE;
		if (evidencePath) {
			const imageIdentityPath = process.env.PUBLIC_SHARE_IMAGE_IDENTITY;
			if (imageIdentityPath) {
				const identity = JSON.parse(
					await (await import('node:fs/promises')).readFile(imageIdentityPath, 'utf8')
				);
				evidence.candidate_backend_digest = identity.backend_digest;
				evidence.candidate_source_sha = identity.source_sha;
				evidence.candidate_version = identity.version;
			}
			await (
				await import('node:fs/promises')
			).writeFile(evidencePath, JSON.stringify(evidence, null, 2) + '\n', { mode: 0o600 });
		}
		console.log(JSON.stringify({ scenarios: evidence }));
		expect(cleanupSucceeded).toBe(true);
	}
});
