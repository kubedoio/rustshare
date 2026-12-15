import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getPublicFolderContents, listAllUserShares } from '$lib/api/shares';

vi.mock('$lib/api/client', () => ({
	apiClient: {
		get: vi.fn()
	}
}));

import { apiClient } from '$lib/api/client';

describe('shares API', () => {
	beforeEach(() => {
		vi.clearAllMocks();
	});

	afterEach(() => {
		vi.unstubAllGlobals();
	});

	it('fetches all user share pages before returning aggregate lists', async () => {
		const firstPage = Array.from({ length: 100 }, (_, index) => ({
			id: `share-${index}`,
			name: `share-${index}`
		}));
		const secondPage = [{ id: 'share-100', name: 'share-100' }];

		vi.mocked(apiClient.get).mockResolvedValueOnce(firstPage).mockResolvedValueOnce(secondPage);

		await expect(listAllUserShares()).resolves.toHaveLength(101);
		expect(apiClient.get).toHaveBeenNthCalledWith(1, '/shares?page=1&per_page=100');
		expect(apiClient.get).toHaveBeenNthCalledWith(2, '/shares?page=2&per_page=100');
	});

	it('resolves public folder contents against the current origin', async () => {
		const contents = {
			files: [],
			folders: [],
			root_folder_id: 'folder-1',
			current_folder_id: 'folder 1',
			current_folder_name: 'Shared folder',
			path: '/Shared folder'
		};
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => contents
		});
		vi.stubGlobal('fetch', fetchMock);

		await expect(
			getPublicFolderContents('share-token', 'session-token', 'folder 1')
		).resolves.toEqual(contents);

		const [url, options] = fetchMock.mock.calls[0];
		expect(url).toBeInstanceOf(URL);
		expect(url.origin).toBe(window.location.origin);
		expect(url.pathname).toBe('/api/v1/public/share/share-token/folder/contents');
		expect(url.searchParams.get('folder_id')).toBe('folder 1');
		expect(options.headers.Authorization).toBe('Bearer session-token');
	});
});
