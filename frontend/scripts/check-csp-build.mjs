import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

const html = await readFile(new URL('../build/200.html', import.meta.url), 'utf8');
const csp = html.match(
	/<meta\s+http-equiv="Content-Security-Policy"\s+content="([^"]+)"\s*\/?\s*>/i
)?.[1];

assert.ok(csp, 'adapter-static build must include a CSP meta policy in build/200.html');
assert.match(
	csp,
	/script-src[^;]*'sha256-[A-Za-z0-9+/=]+'/i,
	'script-src must include a generated hash'
);
assert.match(csp, /style-src 'self'/i);
assert.match(csp, /style-src-attr 'unsafe-inline'/i);
assert.match(csp, /object-src 'none'/i);
assert.match(csp, /base-uri 'self'/i);
assert.match(csp, /form-action 'self'/i);
assert.doesNotMatch(csp, /script-src[^;]*'unsafe-inline'/i);
assert.doesNotMatch(csp, /https?:\/\//i, 'CSP must not allow third-party origins');

console.log(
	'Static HTML CSP includes its generated script hash, self-only styles, and no external origins.'
);
