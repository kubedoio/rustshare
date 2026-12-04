import assert from 'node:assert/strict';
import { test } from 'node:test';
import { freePort } from './available-port.mjs';

test('unbound service ports remain distinct before processes start', async () => {
	const ports = await Promise.all(Array.from({ length: 256 }, () => freePort()));
	assert.equal(new Set(ports).size, ports.length);
	for (const port of ports) assert.ok(Number.isInteger(port) && port > 0);
});

test('retries an operating-system port already selected for another service', async () => {
	const { default: net } = await import('node:net');
	const { mock } = await import('node:test');
	const { syncBuiltinESMExports } = await import('node:module');
	const { EventEmitter } = await import('node:events');
	const ports = [1, 1, 2];
	mock.method(net, 'createServer', () => {
		const server = new EventEmitter();
		const port = ports.shift();
		server.listen = (_port, _host, callback) => callback();
		server.address = () => ({ port });
		server.close = (callback) => callback();
		return server;
	});
	syncBuiltinESMExports();
	try {
		assert.equal(await freePort(), 1);
		assert.equal(await freePort(), 2);
		assert.equal(ports.length, 0);
	} finally {
		mock.restoreAll();
		syncBuiltinESMExports();
	}
});
