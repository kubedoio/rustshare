import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
	createShareSession: vi.fn(),
	getPublicShareInfo: vi.fn(),
	setShareQueryResult: vi.fn(),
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
	const { writable } = await import('svelte/store');
	return {
		createQuery: ({
			queryKey,
			enabled,
			queryFn
		}: {
			queryKey: string[];
			enabled: boolean;
			queryFn: () => Promise<unknown>;
		}) => {
			const query = writable({
				data: undefined as unknown,
				isLoading: enabled,
				isError: false,
				error: null as unknown
			});
			if (queryKey[0] === 'public-share') {
				mocks.setShareQueryResult.mockImplementation((data) =>
					query.set({ data, isLoading: false, isError: false, error: null })
				);
			}
			if (enabled) {
				void Promise.resolve()
					.then(queryFn)
					.then(
						(data) => query.set({ data, isLoading: false, isError: false, error: null }),
						(error) => query.set({ data: undefined, isLoading: false, isError: true, error })
					);
			}
			return query;
		}
	};
});

vi.mock('$lib/api/shares', () => ({
	createShareSession: mocks.createShareSession,
	getPublicShareInfo: mocks.getPublicShareInfo,
	getPublicFolderContents: vi.fn(),
	downloadPublicFolderFile: vi.fn(),
	downloadPublicShareFile: vi.fn(),
	uploadToPublicFolder: vi.fn(),
	triggerFileDownload: vi.fn()
}));

import SharePage from '../+page.svelte';

describe('public share session', () => {
	beforeEach(() => {
		vi.clearAllMocks();
		sessionStorage.clear();
		mocks.createShareSession.mockResolvedValue({ session_token: 'session-token' });
		mocks.getPublicShareInfo.mockResolvedValue(mocks.shareInfo);
	});

	it('asks for a password without fetching resource info before unlock', async () => {
		const passwordRequired = Object.assign(new Error('Password required'), { status: 401 });
		mocks.createShareSession.mockRejectedValueOnce(passwordRequired);
		render(SharePage);

		expect(await screen.findByText('This share is password protected')).toBeTruthy();
		expect(mocks.getPublicShareInfo).not.toHaveBeenCalled();
		await fireEvent.input(screen.getByPlaceholderText('Enter password'), {
			target: { value: ' share-password ' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Unlock Share' }));

		await waitFor(() => {
			expect(mocks.createShareSession).toHaveBeenLastCalledWith('share-token', {
				password: ' share-password '
			});
			expect(mocks.getPublicShareInfo).toHaveBeenCalledWith('share-token', 'session-token');
		});
	});

	it('creates an automatic session for an unprotected share', async () => {
		render(SharePage);

		await waitFor(() => {
			expect(mocks.createShareSession).toHaveBeenCalledWith('share-token', {});
			expect(mocks.getPublicShareInfo).toHaveBeenCalledWith('share-token', 'session-token');
		});
	});

	it('reuses the saved session after the share page remounts', async () => {
		mocks.createShareSession.mockRejectedValueOnce(
			Object.assign(new Error('Password required'), { status: 401 })
		);
		const firstPage = render(SharePage);

		await screen.findByText('This share is password protected');
		await fireEvent.input(screen.getByPlaceholderText('Enter password'), {
			target: { value: 'share-password' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Unlock Share' }));

		await waitFor(() => {
			expect(sessionStorage.getItem('share_session_share-token')).toBe('session-token');
			expect(mocks.getPublicShareInfo).toHaveBeenCalledWith('share-token', 'session-token');
		});

		firstPage.unmount();
		mocks.createShareSession.mockClear();
		mocks.getPublicShareInfo.mockClear();
		render(SharePage);

		await waitFor(() => {
			expect(mocks.getPublicShareInfo).toHaveBeenCalledWith('share-token', 'session-token');
		});
		expect(mocks.createShareSession).not.toHaveBeenCalled();
	});

	it('shows not found when passwordless session creation returns 404', async () => {
		mocks.createShareSession.mockRejectedValueOnce(
			Object.assign(new Error('Share not found'), { status: 404 })
		);
		render(SharePage);

		expect(await screen.findByText('Share Not Found')).toBeTruthy();
		expect(mocks.getPublicShareInfo).not.toHaveBeenCalled();
	});

	it('shows not found when passwordless session creation reports a revoked share', async () => {
		mocks.createShareSession.mockRejectedValueOnce(
			Object.assign(new Error('Share has been revoked'), { status: 410 })
		);
		render(SharePage);

		expect(await screen.findByText('Share Not Found')).toBeTruthy();
		expect(mocks.getPublicShareInfo).not.toHaveBeenCalled();
	});

	it('shows not found when an existing session reports a revoked share', async () => {
		sessionStorage.setItem('share_session_share-token', 'session-token');
		mocks.getPublicShareInfo.mockRejectedValueOnce(
			Object.assign(new Error('Share has been revoked'), { status: 410 })
		);
		render(SharePage);

		expect(await screen.findByText('Share Not Found')).toBeTruthy();
		expect(mocks.createShareSession).not.toHaveBeenCalled();
	});

	it('retries passwordless session creation after a stored session expires', async () => {
		sessionStorage.setItem('share_session_share-token', 'expired-session');
		mocks.getPublicShareInfo
			.mockRejectedValueOnce(Object.assign(new Error('Token has expired'), { status: 401 }))
			.mockResolvedValueOnce(mocks.shareInfo);
		render(SharePage);

		await waitFor(() => {
			expect(mocks.createShareSession).toHaveBeenCalledWith('share-token', {});
			expect(mocks.getPublicShareInfo).toHaveBeenNthCalledWith(1, 'share-token', 'expired-session');
			expect(mocks.getPublicShareInfo).toHaveBeenNthCalledWith(2, 'share-token', 'session-token');
		});
	});

	it('clears a metadata error when a later refetch succeeds', async () => {
		mocks.getPublicShareInfo.mockRejectedValueOnce(
			Object.assign(new Error('Temporary server error'), { status: 500 })
		);
		render(SharePage);

		expect(await screen.findByText('Error Loading Share')).toBeTruthy();
		mocks.setShareQueryResult(mocks.shareInfo);

		expect((await screen.findAllByText('Shared folder')).length).toBeGreaterThan(0);
	});
});
