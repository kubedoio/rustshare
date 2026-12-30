import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

describe('application document resources', () => {
	it('does not load fonts or stylesheets from third-party origins', () => {
		const appHtml = readFileSync('src/app.html', 'utf8');

		expect(appHtml).not.toMatch(/https?:\/\//i);
		expect(appHtml).not.toMatch(/<link[^>]+rel=["']stylesheet["']/i);
	});
});
