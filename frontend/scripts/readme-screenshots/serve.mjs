/**
 * Minimal static file server for the built SvelteKit site.
 *
 * The adapter-static build uses `200.html` as the SPA fallback. Any extension
 * less path that is not a real file is answered with that document so direct
 * navigation to routes such as `/apps/notes/<id>` works without a backend.
 */

import { createReadStream } from 'node:fs';
import { stat } from 'node:fs/promises';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const MIME_TYPES = {
	'.css': 'text/css; charset=utf-8',
	'.gif': 'image/gif',
	'.html': 'text/html; charset=utf-8',
	'.ico': 'image/x-icon',
	'.jpeg': 'image/jpeg',
	'.jpg': 'image/jpeg',
	'.js': 'text/javascript; charset=utf-8',
	'.json': 'application/json; charset=utf-8',
	'.map': 'application/json; charset=utf-8',
	'.png': 'image/png',
	'.svg': 'image/svg+xml',
	'.txt': 'text/plain; charset=utf-8',
	'.webp': 'image/webp',
	'.woff': 'font/woff',
	'.woff2': 'font/woff2'
};

function contentType(filePath) {
	return MIME_TYPES[path.extname(filePath).toLowerCase()] ?? 'application/octet-stream';
}

async function fileExists(filePath) {
	try {
		return (await stat(filePath)).isFile();
	} catch {
		return false;
	}
}

async function resolveRequestPath(root, pathname) {
	const decoded = decodeURIComponent(pathname);
	const relative = decoded.replace(/^\/+/, '');
	const candidate = path.resolve(root, relative);

	if (candidate !== root && !candidate.startsWith(`${root}${path.sep}`)) {
		return null;
	}

	if (await fileExists(candidate)) {
		return candidate;
	}

	if (path.extname(candidate) === '') {
		const fallback = path.join(root, '200.html');
		if (await fileExists(fallback)) {
			return fallback;
		}
	}

	return null;
}

export async function createStaticServer({ root, host = '127.0.0.1', port = 4174 } = {}) {
	if (!root) throw new Error('A static root directory is required');

	const resolvedRoot = path.resolve(root);

	const server = http.createServer(async (request, response) => {
		try {
			const requestUrl = new URL(request.url ?? '/', `http://${request.headers.host ?? host}`);

			// The build ships no favicon; answer the browser's default probe quietly.
			if (requestUrl.pathname === '/favicon.ico') {
				response.writeHead(204);
				response.end();
				return;
			}

			const filePath = await resolveRequestPath(resolvedRoot, requestUrl.pathname);

			if (!filePath) {
				response.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
				response.end('Not found');
				return;
			}

			const fileStat = await stat(filePath);
			response.writeHead(200, {
				'content-type': contentType(filePath),
				'content-length': fileStat.size,
				'cache-control':
					path.basename(filePath) === '200.html' ? 'no-store' : 'public, max-age=3600'
			});
			const stream = createReadStream(filePath);
			stream.on('error', () => {
				// Headers are already sent, so abort the response rather than letting an
				// unhandled stream error take down the diagnostic server.
				response.destroy();
			});
			stream.pipe(response);
		} catch (error) {
			if (response.headersSent) {
				response.destroy();
				return;
			}
			response.writeHead(500, { 'content-type': 'text/plain; charset=utf-8' });
			response.end(`Static server error: ${error instanceof Error ? error.message : 'unknown'}`);
		}
	});

	await new Promise((resolve, reject) => {
		server.once('error', reject);
		server.listen(port, host, () => {
			server.off('error', reject);
			resolve();
		});
	});

	return {
		url: `http://${host}:${port}`,
		async close() {
			await new Promise((resolve, reject) => {
				server.close((error) => (error ? reject(error) : resolve()));
			});
		}
	};
}

const isMain =
	process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));

if (isMain) {
	const scriptDir = path.dirname(fileURLToPath(import.meta.url));
	const frontendDir = path.resolve(scriptDir, '../..');
	const root = path.resolve(process.argv[2] ?? path.join(frontendDir, 'build'));
	const port = Number(process.env.PORT ?? 4174);
	const instance = await createStaticServer({ root, port });
	console.log(`Serving ${root} at ${instance.url}`);
}
