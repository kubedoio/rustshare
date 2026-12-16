import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
	createShareSession: vi.fn(),
	shareInfo: {
		resource_id: 'resource-1',
		resource_type: 'folder' as const,
		name: 'Shared folder',
		permissions: 'View' as const,
		upload_only: false,
		file_size: null,
		mime_type: null,
		password_protected: true,
		expires_at: null
	}
}));

vi.mock('$lib/kit/page', () => ({
	page: {
		subscribe(run: (value: unknown) => void) {
			run({ params: { token: 'share-token' }, url: new URL('http://localhost/share/share-token') });
			return () => {};
		}
	}
}));

vi.mock('$lib/query-compat', async () => {
	const { readable } = await import('svelte/store');
	return {
		createQuery: () => readable({ data: mocks.shareInfo, isLoading: false, isError: false })
	};
});

vi.mock('$lib/api/shares', () => ({
	createShareSession: mocks.createShareSession,
	getPublicShareInfo: vi.fn(),
	getPublicFolderContents: vi.fn(),
	downloadPublicFolderFile: vi.fn(),
	downloadPublicShareFile: vi.fn(),
	uploadToPublicFolder: vi.fn(),
	triggerFileDownload: vi.fn()
}));

import SharePage from '../+page.svelte';

describe('public share password', () => {
	beforeEach(() => {
		vi.clearAllMocks();
		sessionStorage.clear();
		mocks.createShareSession.mockResolvedValue({ session_token: 'session-token' });
	});

	it('preserves password whitespace when requesting a share session', async () => {
		render(SharePage);

		expect(screen.getByText('This share is password protected')).toBeTruthy();
		await fireEvent.input(screen.getByPlaceholderText('Enter password'), {
			target: { value: ' share-password ' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Unlock Share' }));

		await waitFor(() => {
			expect(mocks.createShareSession).toHaveBeenCalledWith('share-token', {
				password: ' share-password '
			});
		});
	});
});
