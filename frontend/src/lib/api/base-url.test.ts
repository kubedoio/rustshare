import { afterEach, describe, expect, it, vi } from 'vitest';

async function importBaseUrl() {
	vi.resetModules();
	return await import('./base-url');
}

describe('getApiBaseUrl', () => {
	it('defaults to /api/v1 when VITE_API_URL is not set', async () => {
		vi.stubEnv('VITE_API_URL', '');
		const { getApiBaseUrl } = await importBaseUrl();

		expect(getApiBaseUrl()).toBe('/api/v1');
	});

	it('returns the configured VITE_API_URL verbatim', async () => {
		vi.stubEnv('VITE_API_URL', 'https://api.example.com/api/v1');
		const { getApiBaseUrl } = await importBaseUrl();

		expect(getApiBaseUrl()).toBe('https://api.example.com/api/v1');
	});
});

describe('resolveApiUrl', () => {
	it('resolves a relative base against an https origin into a wss URL', async () => {
		vi.stubEnv('VITE_API_URL', '');
		const { resolveApiUrl } = await importBaseUrl();

		expect(resolveApiUrl('/api/ws', { origin: 'https://host' })).toBe('wss://host/api/ws');
	});

	it('resolves a relative base against an http origin into a ws URL', async () => {
		vi.stubEnv('VITE_API_URL', '');
		const { resolveApiUrl } = await importBaseUrl();

		expect(resolveApiUrl('/api/ws', { origin: 'http://host' })).toBe('ws://host/api/ws');
	});

	it('returns an absolute configured base plus path verbatim', async () => {
		vi.stubEnv('VITE_API_URL', 'https://api.example.com/api/v1');
		const { resolveApiUrl } = await importBaseUrl();

		expect(resolveApiUrl('/api/ws', { origin: 'https://host' })).toBe(
			'https://api.example.com/api/v1/api/ws'
		);
	});
});

afterEach(() => {
	vi.unstubAllEnvs();
});
