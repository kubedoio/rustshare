import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';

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
assert.match(csp, /style-src-elem 'self' 'unsafe-inline'/i);
assert.match(csp, /style-src-attr 'unsafe-inline'/i);
assert.match(csp, /connect-src 'self' wss:/i);
assert.match(csp, /object-src 'none'/i);
assert.match(csp, /base-uri 'self'/i);
assert.match(csp, /form-action 'self'/i);
assert.doesNotMatch(csp, /script-src[^;]*'unsafe-inline'/i);
assert.doesNotMatch(csp, /script-src[^;]*'unsafe-eval'/i);
assert.doesNotMatch(csp, /https?:\/\//i, 'CSP must not allow third-party origins');

const chunks = await readdir(new URL('../build/_app/immutable/chunks/', import.meta.url));
let localExcalidrawFallback = false;
for (const chunk of chunks.filter((file) => file.endsWith('.js'))) {
	const source = await readFile(
		new URL(`../build/_app/immutable/chunks/${chunk}`, import.meta.url),
		'utf8'
	);
	assert.doesNotMatch(
		source,
		/https:\/\/esm\.sh\//,
		'Excalidraw font fallback must use the app origin'
	);
	localExcalidrawFallback ||= source.includes('${window.location.origin}/excalidraw-assets/');
}
assert.ok(
	localExcalidrawFallback,
	'Excalidraw font fallback must be rewritten to same-origin assets'
);

console.log(
	'Static HTML CSP includes its generated script hash, self-only style sources, a style-element exception for Mermaid, and no external origins.'
);
