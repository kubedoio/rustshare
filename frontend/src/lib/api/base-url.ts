const envBase = import.meta.env.VITE_API_URL as string | undefined;

/**
 * Base path for REST API calls. Relative by default so production builds
 * (which bake VITE_API_URL=/api/v1) and vite dev (proxy /api → :8080)
 * both work; never falls back to a developer machine's localhost.
 * Surrounding whitespace is trimmed; malformed values (anything that is not
 * an http(s) URL or a root-relative path) are ignored.
 */
export function getApiBaseUrl(): string {
	const base = envBase?.trim() ?? '';
	if (base.startsWith('/') && !base.startsWith('//')) return base;
	if (/^https?:\/\//i.test(base)) return base;
	return '/api/v1';
}

/**
 * Absolute ws(s) URL for an API endpoint, derived from the page origin when
 * the API base is relative.
 */
export function resolveApiUrl(path: string, location: { origin: string }): string {
	const base = getApiBaseUrl();
	if (/^https?:\/\//i.test(base)) return base + path;

	const url = new URL(location.origin + base);
	url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
	return url.origin + path;
}
