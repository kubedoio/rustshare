/**
 * Capture the README product screenshots from the production frontend build.
 *
 * Usage (from `frontend/`):
 *   VITE_API_URL=/api/v1 \
 *   VITE_BRANDING_NAME=Elembra \
 *   VITE_BRANDING_LOGO_URL=/branding/logo.svg \
 *   npm run build
 *   node scripts/readme-screenshots/capture.mjs
 *
 * The script serves `frontend/build` locally, intercepts every `/api/v1/**`
 * request with the fictional fixtures in `fixtures.mjs`, and writes polished
 * 1600×1000 PNGs to `docs/assets/screenshots/`. No backend, database, object
 * store, Docker daemon, or external service is involved.
 */

import { mkdir, readdir, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';
import { createStaticServer } from './serve.mjs';
import { fixtureContent, installApiFixtures } from './fixtures.mjs';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const frontendDir = path.resolve(scriptDir, '../..');
const repoDir = path.resolve(frontendDir, '..');
const buildDir = path.join(frontendDir, 'build');
const outputDir = path.join(repoDir, 'docs', 'assets', 'screenshots');
const PORT = 4174;
const HOST = 'app.northwind.demo';
const BASE_URL = `http://${HOST}:${PORT}`;
const VIEWPORT = { width: 1600, height: 1000 };
const MAX_PNG_BYTES = 600 * 1024;
// Freeze "now" for every page. Relative timestamps such as "17h ago" are
// rendered from the browser clock, so an unpinned clock silently changes the
// committed PNGs whenever the harness runs later. Timers keep running.
const CAPTURE_TIME = '2026-12-06T09:00:00Z';

const BUSY_SELECTORS =
	'.animate-spin,.loading-spinner,.skeleton,[aria-busy="true"],main .animate-pulse';
const BAD_TEXT =
	/Redirecting to login|Failed to load|Something went wrong|This page could not be found/i;
const GENERIC_404_CONSOLE_ERROR =
	/^Failed to load resource: the server responded with a status of 404/;

function urlFor(pathname) {
	return `${BASE_URL}${pathname}`;
}

async function assertBuildExists() {
	try {
		const info = await stat(path.join(buildDir, '200.html'));
		if (!info.isFile()) throw new Error('not a file');
	} catch {
		throw new Error(
			`Missing static build at ${buildDir}. Run \`npm run screenshots:readme\` from frontend/ first.`
		);
	}
}

async function removeStaleFailureShots() {
	const entries = await readdir(outputDir);
	await Promise.all(
		entries
			.filter((name) => name.endsWith('.failure.png'))
			.map((name) => rm(path.join(outputDir, name), { force: true }))
	);
}

async function assertElembraBranding(page) {
	// The dashboard copy also says "Ask Elembra", so plain text matching cannot
	// distinguish an Elembra build from the RustShare default. Anchor the check
	// to the sidebar brand link and its configured logo instead.
	const brand = page.locator('a[href="/dashboard"][aria-label="Elembra"]').first();
	await brand.waitFor({ state: 'visible' });
	await brand.locator('img[src="/branding/logo.svg"]').waitFor({ state: 'visible' });
}

async function waitForReady(page, expectedTexts = [], timeout = 30_000) {
	for (const text of expectedTexts) {
		await page.getByText(text, { exact: false }).first().waitFor({ state: 'visible', timeout });
	}

	await page.waitForFunction(
		({ busySelector, badTextSource }) => {
			const badText = new RegExp(badTextSource, 'i');
			if (badText.test(document.body.innerText)) return false;

			const busy = [...document.querySelectorAll(busySelector)].filter((element) => {
				const rect = element.getBoundingClientRect();
				const style = getComputedStyle(element);
				return (
					rect.width > 0 &&
					rect.height > 0 &&
					style.display !== 'none' &&
					style.visibility !== 'hidden' &&
					style.opacity !== '0'
				);
			});

			return busy.length === 0;
		},
		{ busySelector: BUSY_SELECTORS, badTextSource: BAD_TEXT.source },
		{ timeout }
	);

	await page.waitForTimeout(350);
}

function pngDimensions(buffer) {
	if (buffer.length < 24 || buffer.toString('ascii', 1, 4) !== 'PNG') return null;
	return {
		width: buffer.readUInt32BE(16),
		height: buffer.readUInt32BE(20)
	};
}

async function bodyExcerpt(page) {
	try {
		return (await page.evaluate(() => document.body.innerText)).replace(/\s+/g, ' ').slice(0, 1500);
	} catch {
		return '<page closed>';
	}
}

async function capture(page, name, prepare, expectedTexts) {
	try {
		await prepare(page);
		await waitForReady(page, expectedTexts);

		const buffer = await page.screenshot({
			animations: 'disabled',
			caret: 'hide',
			fullPage: false,
			scale: 'css'
		});
		const destination = path.join(outputDir, name);
		await writeFile(destination, buffer);

		const dimensions = pngDimensions(buffer);
		if (
			dimensions &&
			(dimensions.width !== VIEWPORT.width || dimensions.height !== VIEWPORT.height)
		) {
			throw new Error(
				`${name} captured at ${dimensions.width}×${dimensions.height}, expected ${VIEWPORT.width}×${VIEWPORT.height}`
			);
		}
		if (buffer.length > MAX_PNG_BYTES) {
			console.warn(
				`WARN ${name} is ${(buffer.length / 1024).toFixed(1)} KB, above the ${MAX_PNG_BYTES / 1024} KB target`
			);
		}

		return {
			name,
			bytes: buffer.length,
			width: dimensions?.width ?? VIEWPORT.width,
			height: dimensions?.height ?? VIEWPORT.height
		};
	} catch (error) {
		const failureName = name.replace(/\.png$/, '.failure.png');
		try {
			await page.screenshot({
				path: path.join(outputDir, failureName),
				animations: 'disabled',
				caret: 'hide'
			});
		} catch {
			// The page may already be gone; the original error is more useful.
		}
		const excerpt = await bodyExcerpt(page);
		throw new Error(
			`${name} failed: ${error instanceof Error ? error.message : String(error)}\nBody: ${excerpt}`,
			{ cause: error }
		);
	}
}

async function main() {
	await assertBuildExists();
	await mkdir(outputDir, { recursive: true });
	await removeStaleFailureShots();

	const server = await createStaticServer({ root: buildDir, port: PORT });
	const unmatched = [];
	const failedRequests = [];
	const consoleErrors = [];
	const notFound = [];
	let known404s = 0;
	let browser;

	try {
		// Launch inside the `try` so a missing or broken Chromium still closes the
		// static server; otherwise the listening socket keeps the process alive.
		browser = await chromium.launch({
			headless: true,
			args: [
				`--host-resolver-rules=MAP ${HOST} 127.0.0.1`,
				// Keep rasterization in software and color-managed so repeated captures
				// do not pick up GPU tile/antialiasing noise.
				'--disable-gpu',
				'--disable-lcd-text',
				'--force-color-profile=srgb'
			]
		});

		const context = await browser.newContext({
			viewport: VIEWPORT,
			deviceScaleFactor: 1,
			colorScheme: 'light',
			reducedMotion: 'reduce',
			locale: 'en-US',
			timezoneId: 'UTC'
		});

		await context.addInitScript(() => {
			try {
				localStorage.setItem('theme-preference', 'light');
				localStorage.setItem('rustshare-sidebar-expanded', 'true');
			} catch {
				// Opaque about:blank frames deny storage access; real app documents allow it.
			}

			// The UI expects a socket for live updates. Keep the connection inert so
			// screenshots never depend on, or wait for, a real WebSocket endpoint.
			class InertWebSocket {
				static CONNECTING = 0;
				static OPEN = 1;
				static CLOSING = 2;
				static CLOSED = 3;

				constructor(url) {
					this.url = String(url);
					this.readyState = InertWebSocket.CONNECTING;
					this.binaryType = 'blob';
					this.onopen = null;
					this.onmessage = null;
					this.onerror = null;
					this.onclose = null;
				}

				addEventListener() {}
				removeEventListener() {}
				send() {}
				close() {
					this.readyState = InertWebSocket.CLOSED;
				}
			}

			window.WebSocket = InertWebSocket;
		});

		await installApiFixtures(context, {
			onUnmatched: (request) => unmatched.push(request),
			onKnown404: () => {
				known404s += 1;
			}
		});

		context.on('requestfailed', (request) => {
			const requestUrl = request.url();
			if (requestUrl.startsWith(`${BASE_URL}/api/`)) {
				failedRequests.push(`${request.method()} ${requestUrl} (${request.failure()?.errorText})`);
			}
		});

		context.on('response', (response) => {
			if (response.status() === 404) {
				const requestUrl = response.url();
				if (requestUrl.startsWith(BASE_URL) && !requestUrl.includes('/api/v1/')) {
					notFound.push(requestUrl);
				}
			}
		});

		context.on('page', (page) => {
			page.on('console', (message) => {
				if (message.type() === 'error') consoleErrors.push(message.text());
			});
			page.on('pageerror', (error) => consoleErrors.push(error.message));
		});

		async function withPage(name, prepare, expectedTexts) {
			const page = await context.newPage();
			try {
				await page.clock.setFixedTime(CAPTURE_TIME);
				return await capture(page, name, prepare, expectedTexts);
			} finally {
				await page.close();
			}
		}

		const results = [];

		results.push(
			await withPage(
				'dashboard.png',
				async (page) => {
					await page.goto(urlFor('/dashboard'), { waitUntil: 'domcontentloaded' });
					await assertElembraBranding(page);
				},
				['Workspace Overview', 'Quick actions', 'Recent activity', 'Northwind Q4 roadmap']
			)
		);

		results.push(
			await withPage(
				'files.png',
				async (page) => {
					await page.goto(urlFor('/files'), { waitUntil: 'domcontentloaded' });
					// Screenshot-only polish: the app lets this label shrink/wrap at 1600px.
					// Keep it on one line without touching application source.
					await page.addStyleTag({
						content:
							'[data-testid="pagination-controls"] label[for="page-size"] { white-space: nowrap; }'
					});
				},
				['My Files', 'Engineering', fixtureContent.roadmapFileName]
			)
		);

		results.push(
			await withPage(
				'sharing.png',
				async (page) => {
					await page.goto(urlFor('/files'), { waitUntil: 'domcontentloaded' });
					await waitForReady(page, ['My Files', fixtureContent.roadmapFileName]);

					const row = page.locator('tr', { hasText: fixtureContent.roadmapFileName }).first();
					await row.hover();
					await row.getByRole('button', { name: 'Actions' }).click();
					await page.getByRole('button', { name: 'Share', exact: true }).click();

					await page
						.getByRole('heading', { name: `Share "${fixtureContent.roadmapFileName}"` })
						.waitFor({ state: 'visible' });

					// The README caption is about people and permissions, so open the
					// people-facing tab instead of the default public-link tab.
					await page.locator('.modal-box .tabs button').filter({ hasText: 'Share' }).click();
					await page
						.locator('.modal-box .truncate', { hasText: 'Atlas Leadership' })
						.first()
						.waitFor({ state: 'visible' });
				},
				[
					'Share with a Person',
					'People with Access',
					'Groups with Access',
					'marcus@northwind.demo',
					'priya@northwind.demo'
				]
			)
		);

		results.push(
			await withPage(
				'note-editor.png',
				async (page) => {
					// Load the workspace first so the application registry is populated,
					// then follow the real activity link into the note. A hard navigation
					// to the note would race the registry and fall back to "/Applications"
					// in the Topbar breadcrumb.
					await page.goto(urlFor('/dashboard'), { waitUntil: 'domcontentloaded' });
					await waitForReady(page, ['Workspace Overview', 'Northwind Q4 roadmap']);
					await page.getByRole('link', { name: 'Notes', exact: true }).waitFor();
					await page.getByRole('link', { name: 'Open Northwind Q4 roadmap', exact: true }).click();
					await page.waitForURL('**/apps/notes/**');
				},
				[fixtureContent.roadmapNoteTitle, 'Q4 objective', 'Milestones', 'Open decisions']
			)
		);

		results.push(
			await withPage(
				'ask.png',
				async (page) => {
					await page.goto(urlFor('/ask'), { waitUntil: 'domcontentloaded' });
					await page.locator('#ask-question').waitFor({ state: 'visible' });
					await page.locator('#ask-question').fill(fixtureContent.askQuestion);
					await page.locator('form button[type="submit"]').click();
					await page.waitForFunction(
						(question) => document.querySelector('#ask-question')?.value === question,
						fixtureContent.askQuestion
					);
				},
				['Grounded answer', fixtureContent.askAnswer, 'Sources (3)']
			)
		);

		console.log('\nREADME screenshots written to docs/assets/screenshots:');
		for (const result of results) {
			console.log(
				`  ${result.name.padEnd(18)} ${String(result.width).padStart(4)}×${String(result.height).padEnd(4)} ${(result.bytes / 1024).toFixed(1)} KB`
			);
		}

		const uniqueUnmatched = [...new Set(unmatched)];
		const uniqueFailedRequests = [...new Set(failedRequests)];
		const uniqueConsoleErrors = [...new Set(consoleErrors)];
		const uniqueNotFound = [...new Set(notFound)];
		// The product intentionally probes file thumbnails and note-calendar events
		// that the fixtures do not serve; the UI handles both with fallbacks.
		// Chromium logs each miss as a generic 404, so tolerate at most one such
		// message per known probe and treat any remainder as a real error.
		const generic404ConsoleErrors = consoleErrors.filter((message) =>
			GENERIC_404_CONSOLE_ERROR.test(message)
		);
		const otherConsoleErrors = consoleErrors.filter(
			(message) => !GENERIC_404_CONSOLE_ERROR.test(message)
		);
		const unexpectedConsoleErrors = [
			...otherConsoleErrors,
			...generic404ConsoleErrors.slice(known404s)
		];

		if (uniqueUnmatched.length > 0) {
			console.log('\nUnmatched API fixture requests:');
			for (const request of uniqueUnmatched) console.log(`  ${request}`);
		}
		if (uniqueFailedRequests.length > 0) {
			console.log('\nFailed API requests:');
			for (const request of uniqueFailedRequests) console.log(`  ${request}`);
		}
		if (uniqueConsoleErrors.length > 0) {
			console.log('\nBrowser console errors:');
			for (const message of uniqueConsoleErrors) console.log(`  ${message}`);
		}
		if (uniqueNotFound.length > 0) {
			console.log('\nStatic 404 responses:');
			for (const request of uniqueNotFound) console.log(`  ${request}`);
		}

		const problems = [];
		if (uniqueUnmatched.length > 0) {
			problems.push(`${uniqueUnmatched.length} unmatched API request(s)`);
		}
		if (uniqueFailedRequests.length > 0) {
			problems.push(`${uniqueFailedRequests.length} failed API request(s)`);
		}
		if (unexpectedConsoleErrors.length > 0) {
			problems.push(`${unexpectedConsoleErrors.length} unexpected console error(s)`);
		}
		if (uniqueNotFound.length > 0) {
			problems.push(`${uniqueNotFound.length} static 404 response(s)`);
		}
		if (problems.length > 0) {
			throw new Error(
				`Screenshot capture finished with issues: ${problems.join('; ')}. See the log above.`
			);
		}
	} finally {
		await browser?.close().catch(() => {
			// A launch failure may leave nothing to close; preserve the original error.
		});
		await server.close();
	}
}

main().catch((error) => {
	console.error(error instanceof Error ? (error.stack ?? error.message) : error);
	process.exitCode = 1;
});
