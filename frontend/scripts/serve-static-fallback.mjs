import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../build/', import.meta.url));
const types = {
	'.css': 'text/css; charset=utf-8',
	'.html': 'text/html; charset=utf-8',
	'.js': 'text/javascript; charset=utf-8',
	'.json': 'application/json; charset=utf-8',
	'.svg': 'image/svg+xml',
	'.woff2': 'font/woff2'
};

createServer(async (request, response) => {
	let pathname;
	try {
		pathname = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
	} catch {
		response.writeHead(400).end();
		return;
	}
	const file = resolve(root, `.${pathname}`);
	if (!file.startsWith(root)) {
		response.writeHead(400).end();
		return;
	}
	try {
		const body = await readFile(file);
		response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' });
		response.end(body);
	} catch {
		if (pathname.startsWith('/_app/') || pathname.startsWith('/fonts/')) {
			response.writeHead(404).end();
			return;
		}
		response.writeHead(200, { 'content-type': types['.html'] });
		response.end(await readFile(resolve(root, '200.html')));
	}
}).listen(4173, '127.0.0.1', () => console.log('Serving static build on 127.0.0.1:4173'));
