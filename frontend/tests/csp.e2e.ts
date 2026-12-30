import { expect, test } from '@playwright/test';

test('login renders under the static CSP without cross-origin requests or violations', async ({
	page
}) => {
	const cspViolations: string[] = [];
	const crossOriginRequests: string[] = [];
	const appOrigin = new URL(process.env.E2E_BASE_URL ?? 'http://localhost:4173').origin;
	page.on('console', (message) => {
		if (message.type() === 'error' && /content security policy|refused to/i.test(message.text())) {
			cspViolations.push(message.text());
		}
	});
	page.on('request', (request) => {
		if (new URL(request.url()).origin !== appOrigin) {
			crossOriginRequests.push(request.url());
		}
	});
	await page.addInitScript(() => {
		window.addEventListener('securitypolicyviolation', (event) => {
			(window as Window & { __cspViolations?: string[] }).__cspViolations ??= [];
			(window as Window & { __cspViolations?: string[] }).__cspViolations?.push(
				`${event.violatedDirective}: ${event.blockedURI}`
			);
		});
	});

	await page.goto('/login', { waitUntil: 'domcontentloaded' });
	await expect(page.getByRole('button', { name: 'Sign in with password' })).toBeVisible();
	const documentPolicy = await page
		.locator('meta[http-equiv]')
		.evaluateAll((metas) =>
			metas
				.find(
					(meta) => meta.getAttribute('http-equiv')?.toLowerCase() === 'content-security-policy'
				)
				?.getAttribute('content')
		);
	expect(documentPolicy).toMatch(/script-src[^;]*'sha256-/);
	expect(documentPolicy).toContain("style-src-attr 'unsafe-inline'");
	expect(
		await page.evaluate(
			() => (window as Window & { __cspViolations?: string[] }).__cspViolations ?? []
		)
	).toEqual([]);
	expect(cspViolations).toEqual([]);
	expect(crossOriginRequests).toEqual([]);
});

test('same-origin WebSocket connections are permitted by connect-src self', async ({ page }) => {
	const violations: string[] = [];
	await page.addInitScript(() => {
		window.addEventListener('securitypolicyviolation', (event) => {
			(window as Window & { __wsPolicyViolations?: string[] }).__wsPolicyViolations ??= [];
			(window as Window & { __wsPolicyViolations?: string[] }).__wsPolicyViolations?.push(
				`${event.violatedDirective}: ${event.blockedURI}`
			);
		});
	});
	await page.goto('/login');
	await page.evaluate(() => {
		const url = `${location.protocol === 'https:' ? 'wss:' : 'ws:'}//${location.host}/__csp_ws_probe`;
		const socket = new WebSocket(url);
		socket.addEventListener('open', () => socket.close());
	});
	await page.waitForTimeout(100);
	violations.push(
		...(await page.evaluate(
			() => (window as Window & { __wsPolicyViolations?: string[] }).__wsPolicyViolations ?? []
		))
	);
	expect(violations).toEqual([]);
});
