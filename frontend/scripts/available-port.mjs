import { createServer } from 'node:net';

const selected = new Set();

// Released ports can be selected again before a child process binds them.
export async function freePort() {
	for (;;) {
		const server = createServer();
		await new Promise((resolve, reject) => {
			server.once('error', reject);
			server.listen(0, '127.0.0.1', resolve);
		});
		const port = server.address().port;
		await new Promise((resolve) => server.close(resolve));
		if (selected.has(port)) continue;
		selected.add(port);
		return port;
	}
}
