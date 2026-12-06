/**
 * Deterministic, entirely fictional API fixtures for the README screenshots.
 *
 * The frontend build is served same-origin and every `/api/v1/**` request is
 * answered from this module. Nothing here talks to a real backend, object
 * store, mail server, or chat relay. All names, addresses, and documents are
 * demo data for the `northwind.demo` domain.
 */

const USER_ID = '11111111-1111-4111-8111-111111111111';
const TENANT_ID = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const ROOT_FOLDER_ID = '00000000-0000-4000-8000-000000000001';

const FOLDER_IDS = {
	engineering: '20000000-0000-4000-8000-000000000001',
	product: '20000000-0000-4000-8000-000000000002',
	design: '20000000-0000-4000-8000-000000000003',
	operations: '20000000-0000-4000-8000-000000000004',
	customers: '20000000-0000-4000-8000-000000000005',
	research: '20000000-0000-4000-8000-000000000006',
	platform: '21000000-0000-4000-8000-000000000001',
	firmware: '21000000-0000-4000-8000-000000000002',
	discovery: '22000000-0000-4000-8000-000000000001',
	brand: '22000000-0000-4000-8000-000000000002'
};

const FILE_IDS = {
	roadmap: '30000000-0000-4000-8000-000000000001',
	calibration: '30000000-0000-4000-8000-000000000002',
	safety: '30000000-0000-4000-8000-000000000003',
	onboarding: '30000000-0000-4000-8000-000000000004',
	layout: '30000000-0000-4000-8000-000000000005',
	telemetry: '30000000-0000-4000-8000-000000000006',
	supplier: '30000000-0000-4000-8000-000000000007',
	weekly: '30000000-0000-4000-8000-000000000008',
	heliosBrief: '31000000-0000-4000-8000-000000000001',
	budget: '31000000-0000-4000-8000-000000000002'
};

const NOTE_IDS = {
	roadmap: '40000000-0000-4000-8000-000000000001',
	readiness: '40000000-0000-4000-8000-000000000002'
};

const SHARE_IDS = {
	publicRoadmap: '50000000-0000-4000-8000-000000000001',
	recipientMarcus: '50000000-0000-4000-8000-000000000002',
	recipientPriya: '50000000-0000-4000-8000-000000000003',
	groupLeadership: '50000000-0000-4000-8000-000000000004'
};

const GROUP_IDS = {
	leadership: '60000000-0000-4000-8000-000000000001',
	fieldOps: '60000000-0000-4000-8000-000000000002'
};

const DECISION_ID = '80000000-0000-4000-8000-000000000001';

const USER = {
	id: USER_ID,
	tenant_id: TENANT_ID,
	username: 'ada',
	display_name: 'Ada Lovelace',
	email: 'ada@northwind.demo',
	is_admin: true,
	storage_quota: 25 * 1024 * 1024 * 1024,
	storage_used: 2_147_483_648,
	theme: 'light',
	avatar_path: null,
	created_at: '2025-01-12T09:00:00Z',
	updated_at: '2026-12-05T08:30:00Z'
};

function folder({
	id,
	name,
	path,
	parent = ROOT_FOLDER_ID,
	updated,
	size,
	shared = false,
	count = 0
}) {
	return {
		id,
		name,
		path,
		parent_folder_id: parent,
		owner_id: USER_ID,
		created_at: '2026-10-02T09:00:00Z',
		updated_at: updated,
		starred_at: null,
		deleted_at: null,
		size,
		is_shared: shared,
		share_count: count,
		share_expires_at: null,
		effective_permission: 'Admin'
	};
}

const topLevelFolders = [
	folder({
		id: FOLDER_IDS.engineering,
		name: 'Engineering',
		path: '/Engineering',
		updated: '2026-12-05T16:40:00Z',
		size: 892_338_176,
		shared: true,
		count: 3
	}),
	folder({
		id: FOLDER_IDS.product,
		name: 'Product',
		path: '/Product',
		updated: '2026-12-05T14:05:00Z',
		size: 290_455_552,
		shared: true,
		count: 1
	}),
	folder({
		id: FOLDER_IDS.design,
		name: 'Design',
		path: '/Design',
		updated: '2026-12-04T18:20:00Z',
		size: 1_261_568_000
	}),
	folder({
		id: FOLDER_IDS.operations,
		name: 'Operations',
		path: '/Operations',
		updated: '2026-12-03T09:15:00Z',
		size: 192_937_984
	}),
	folder({
		id: FOLDER_IDS.customers,
		name: 'Customers',
		path: '/Customers',
		updated: '2026-12-02T11:30:00Z',
		size: 100_663_296
	}),
	folder({
		id: FOLDER_IDS.research,
		name: 'Research',
		path: '/Research',
		updated: '2026-12-01T17:45:00Z',
		size: 423_624_704
	})
];

function file({
	id,
	name,
	mime,
	size,
	modified,
	created = '2026-10-14T09:15:00Z',
	starred = false,
	shared = false,
	count = 0
}) {
	return {
		id,
		name,
		path: `/${name}`,
		storage_key: `${id}/v1`,
		size,
		mime_type: mime,
		parent_folder_id: ROOT_FOLDER_ID,
		owner_id: USER_ID,
		current_version: 3,
		created_at: created,
		modified_at: modified,
		starred_at: starred ? '2026-11-20T12:00:00Z' : null,
		deleted_at: null,
		color: null,
		is_shared: shared,
		share_count: count,
		share_expires_at: null,
		effective_permission: 'Admin'
	};
}

const rootFiles = [
	file({
		id: FILE_IDS.roadmap,
		name: 'Northwind Q4 roadmap.md',
		mime: 'text/markdown',
		size: 18_432,
		modified: '2026-12-05T15:42:00Z',
		starred: true,
		shared: true,
		count: 2
	}),
	file({
		id: FILE_IDS.calibration,
		name: 'Atlas arm calibration.csv',
		mime: 'text/csv',
		size: 284_672,
		modified: '2026-12-05T13:10:00Z',
		starred: true
	}),
	file({
		id: FILE_IDS.safety,
		name: 'Fleet safety review.pdf',
		mime: 'application/pdf',
		size: 2_478_080,
		modified: '2026-12-05T11:26:00Z'
	}),
	file({
		id: FILE_IDS.onboarding,
		name: 'Pilot onboarding checklist.md',
		mime: 'text/markdown',
		size: 21_504,
		modified: '2026-12-04T17:02:00Z'
	}),
	file({
		id: FILE_IDS.layout,
		name: 'Warehouse layout v7.png',
		mime: 'image/png',
		size: 1_884_160,
		modified: '2026-12-04T10:18:00Z'
	}),
	file({
		id: FILE_IDS.telemetry,
		name: 'Battery telemetry sample.json',
		mime: 'application/json',
		size: 96_256,
		modified: '2026-12-03T16:44:00Z',
		starred: true
	}),
	file({
		id: FILE_IDS.supplier,
		name: 'Supplier agreement - Helios.pdf',
		mime: 'application/pdf',
		size: 3_145_728,
		modified: '2026-12-02T09:05:00Z',
		shared: true,
		count: 1
	}),
	file({
		id: FILE_IDS.weekly,
		name: 'Weekly sync notes.md',
		mime: 'text/markdown',
		size: 14_336,
		modified: '2026-12-01T18:30:00Z'
	})
];

function treeNode(folderValue, subfolders = []) {
	return {
		folder: {
			...folderValue,
			tenant_id: TENANT_ID,
			ancestor_ids:
				folderValue.parent_folder_id && folderValue.parent_folder_id !== ROOT_FOLDER_ID
					? [ROOT_FOLDER_ID, folderValue.parent_folder_id]
					: [ROOT_FOLDER_ID]
		},
		subfolders
	};
}

const rootTree = treeNode(
	folder({
		id: ROOT_FOLDER_ID,
		name: 'Northwind Robotics',
		path: '/',
		parent: null,
		updated: '2026-12-05T16:40:00Z',
		size: rootFiles.reduce((total, item) => total + item.size, 0)
	}),
	[
		treeNode(topLevelFolders[0], [
			treeNode(
				folder({
					id: FOLDER_IDS.platform,
					name: 'Platform',
					path: '/Engineering/Platform',
					parent: FOLDER_IDS.engineering,
					updated: '2026-12-04T15:10:00Z',
					size: 402_653_184
				})
			),
			treeNode(
				folder({
					id: FOLDER_IDS.firmware,
					name: 'Firmware',
					path: '/Engineering/Firmware',
					parent: FOLDER_IDS.engineering,
					updated: '2026-12-03T12:25:00Z',
					size: 289_406_976
				})
			)
		]),
		treeNode(topLevelFolders[1], [
			treeNode(
				folder({
					id: FOLDER_IDS.discovery,
					name: 'Discovery',
					path: '/Product/Discovery',
					parent: FOLDER_IDS.product,
					updated: '2026-12-02T14:40:00Z',
					size: 86_507_520
				})
			)
		]),
		treeNode(topLevelFolders[2], [
			treeNode(
				folder({
					id: FOLDER_IDS.brand,
					name: 'Brand',
					path: '/Design/Brand',
					parent: FOLDER_IDS.design,
					updated: '2026-11-28T10:05:00Z',
					size: 524_288_000
				})
			)
		]),
		treeNode(topLevelFolders[3]),
		treeNode(topLevelFolders[4]),
		treeNode(topLevelFolders[5])
	]
);

const receivedShares = [
	{
		share_id: '51000000-0000-4000-8000-000000000001',
		resource_id: FILE_IDS.heliosBrief,
		resource_type: 'file',
		resource_name: 'Helios integration brief.pdf',
		resource_path: '/Shared/Helios integration brief.pdf',
		permission: 'View',
		shared_by: '90000000-0000-4000-8000-000000000001',
		shared_by_name: 'Marcus Chen',
		shared_by_email: 'marcus@northwind.demo',
		created_at: '2026-12-01T09:20:00Z'
	},
	{
		share_id: '51000000-0000-4000-8000-000000000002',
		resource_id: FILE_IDS.budget,
		resource_type: 'file',
		resource_name: 'Q4 budget planning.xlsx',
		resource_path: '/Shared/Q4 budget planning.xlsx',
		permission: 'Edit',
		shared_by: '90000000-0000-4000-8000-000000000002',
		shared_by_name: 'Priya Nair',
		shared_by_email: 'priya@northwind.demo',
		created_at: '2026-11-29T16:45:00Z'
	}
];

const publicShares = [
	{
		id: SHARE_IDS.publicRoadmap,
		resource_id: FILE_IDS.roadmap,
		resource_type: 'file',
		resource_name: 'Northwind Q4 roadmap.md',
		share_token: 'nw-roadmap-7f3k',
		share_url: 'https://app.northwind.demo/share/nw-roadmap-7f3k',
		permissions: 'View',
		upload_only: false,
		password_protected: false,
		access_count: 24,
		expires_at: null,
		created_at: '2026-12-02T10:15:00Z',
		created_by: USER_ID,
		recipient_user_id: null,
		recipient_group_id: null
	}
];

const recipients = [
	{
		share_id: SHARE_IDS.recipientMarcus,
		user_id: '90000000-0000-4000-8000-000000000001',
		email: 'marcus@northwind.demo',
		permission: 'Edit',
		added_at: '2026-12-01T10:30:00Z',
		added_by: USER_ID
	},
	{
		share_id: SHARE_IDS.recipientPriya,
		user_id: '90000000-0000-4000-8000-000000000002',
		email: 'priya@northwind.demo',
		permission: 'View',
		added_at: '2026-12-01T10:32:00Z',
		added_by: USER_ID
	}
];

const groups = [
	{
		id: GROUP_IDS.leadership,
		name: 'Atlas Leadership',
		description: 'Pilot sponsors and workstream owners',
		created_at: '2026-09-18T08:00:00Z',
		member_count: 6
	},
	{
		id: GROUP_IDS.fieldOps,
		name: 'Field Operations',
		description: 'Deployment and customer success leads',
		created_at: '2026-10-04T08:00:00Z',
		member_count: 14
	}
];

const groupShares = [
	{
		share_id: SHARE_IDS.groupLeadership,
		resource_id: FILE_IDS.roadmap,
		resource_type: 'file',
		group_id: GROUP_IDS.leadership,
		group_name: 'Atlas Leadership',
		permission: 'Edit',
		created_at: '2026-12-03T09:40:00Z'
	}
];

const activityItems = [
	{
		id: '70000000-0000-4000-8000-000000000001',
		action: 'note_modified',
		resource_type: 'application',
		resource_id: NOTE_IDS.roadmap,
		resource_name: 'Northwind Q4 roadmap',
		actor_id: USER_ID,
		timestamp: '2026-12-05T22:48:00Z'
	},
	{
		id: '70000000-0000-4000-8000-000000000002',
		action: 'file_uploaded',
		resource_type: 'file',
		resource_id: FILE_IDS.safety,
		resource_name: 'Fleet safety review.pdf',
		actor_id: USER_ID,
		timestamp: '2026-12-05T21:15:00Z'
	},
	{
		id: '70000000-0000-4000-8000-000000000003',
		action: 'share_created',
		resource_type: 'share',
		resource_id: SHARE_IDS.publicRoadmap,
		resource_name: 'Northwind Q4 roadmap.md',
		actor_id: USER_ID,
		timestamp: '2026-12-05T18:40:00Z'
	},
	{
		id: '70000000-0000-4000-8000-000000000004',
		action: 'file_modified',
		resource_type: 'file',
		resource_id: FILE_IDS.calibration,
		resource_name: 'Atlas arm calibration.csv',
		actor_id: USER_ID,
		timestamp: '2026-12-05T16:05:00Z'
	},
	{
		id: '70000000-0000-4000-8000-000000000005',
		action: 'note_modified',
		resource_type: 'application',
		resource_id: NOTE_IDS.readiness,
		resource_name: 'Atlas pilot readiness review',
		actor_id: USER_ID,
		timestamp: '2026-12-04T17:20:00Z'
	},
	{
		id: '70000000-0000-4000-8000-000000000006',
		action: 'file_uploaded',
		resource_type: 'file',
		resource_id: FILE_IDS.layout,
		resource_name: 'Warehouse layout v7.png',
		actor_id: USER_ID,
		timestamp: '2026-12-03T15:10:00Z'
	}
];

const noteContent = `# Shipping the Atlas Pilot

**Owner:** Ada Lovelace · **Updated:** December 5, 2026

## Q4 objective

Ship the Atlas warehouse pilot with a safety case we can defend and a repeatable deployment playbook.

## Milestones

- [x] Complete Atlas arm calibration against the revised payload spec
- [x] Publish the fleet safety review and close critical findings
- [ ] Run the controlled warehouse pilot with two customer sites

## What changed this week

| Workstream | Status | Owner |
| --- | --- | --- |
| Atlas firmware | On track | Marcus Chen |
| Safety review | Signed off | Priya Nair |
| Customer onboarding | At risk | Elena Rossi |

## Open decisions

1. Confirm the pilot's fallback procedure with Helios support.
2. Decide whether telemetry retention stays at 30 or 90 days.
3. Approve the January training window for warehouse supervisors.
`;

const note = {
	id: NOTE_IDS.roadmap,
	name: 'Northwind Q4 roadmap.md',
	path: '/Product/Northwind Q4 roadmap.md',
	content: noteContent,
	metadata: {
		kind: 'note',
		title: 'Northwind Q4 Roadmap',
		visibility: 'private',
		public_share_id: null,
		created_at: '2026-10-14T09:15:00Z',
		updated_at: '2026-12-05T15:42:00Z',
		excerpt:
			'Ship the Atlas warehouse pilot with a safety case we can defend and a repeatable deployment playbook.',
		mime_type: 'text/markdown',
		extension: 'md',
		pinned: true,
		icon: null,
		color: null,
		attachments: [],
		okf_id: null,
		acl_hash: null,
		acl_version: null,
		conflict: null
	},
	parent_folder_id: FOLDER_IDS.product,
	owner_id: USER_ID,
	current_version: 7,
	created_at: '2026-10-14T09:15:00Z',
	modified_at: '2026-12-05T15:42:00Z',
	okf_id: null,
	conflict: null
};

const applications = [
	{
		slug: 'files',
		name: 'Files',
		icon: 'folder',
		renderer: 'files',
		order: 10,
		description: 'Store, organize, and share durable workspace files.',
		rootPath: '/Workspace/Files'
	},
	{
		slug: 'notes',
		name: 'Notes',
		icon: 'sticky-note',
		renderer: 'okf-note',
		order: 20,
		description: 'Capture durable context, decisions, and team knowledge.',
		rootPath: '/Workspace/Notes',
		action: 'notes.create',
		template: 'template_default_okf_note'
	},
	{
		slug: 'mail',
		name: 'Mail',
		icon: 'mail',
		renderer: 'mail',
		order: 30,
		description: 'Bring team mail into the governed workspace.',
		rootPath: '/Workspace/Mail'
	},
	{
		slug: 'calendar',
		name: 'Calendar',
		icon: 'calendar-days',
		renderer: 'calendar',
		order: 40,
		description: 'Connect calendars, events, and meeting context.',
		rootPath: '/Workspace/Calendar'
	},
	{
		slug: 'chat',
		name: 'Chat',
		icon: 'message-circle',
		renderer: 'chat',
		order: 60,
		description: 'Signed team chat with its own authorization boundary.',
		runtime: 'bridge',
		rootPath: '/Workspace/Chat'
	},
	{
		slug: 'meetings',
		name: 'Meeting Notes',
		icon: 'calendar-days',
		renderer: 'meetings',
		order: 70,
		description: 'Turn recurring meetings into accountable records.',
		rootPath: '/Workspace/Meetings',
		action: 'meetings.create',
		template: 'template_default_meeting'
	},
	{
		slug: 'standups',
		name: 'Standups',
		icon: 'activity',
		renderer: 'standups',
		order: 80,
		description: 'Keep a lightweight daily pulse across the team.',
		rootPath: '/Workspace/Standups',
		action: 'standups.create',
		template: 'template_default_standup'
	},
	{
		slug: 'kanban',
		name: 'Kanban',
		icon: 'columns',
		renderer: 'kanban',
		order: 90,
		description: 'Track work in shared, permission-aware boards.',
		rootPath: '/Workspace/Kanban',
		action: 'kanban.create',
		template: 'template_default_kanban'
	},
	{
		slug: 'decisions',
		name: 'Decisions',
		icon: 'git-branch',
		renderer: 'decisions',
		order: 100,
		description: 'Record decisions with context, owners, and follow-up.',
		rootPath: '/Workspace/Decisions',
		action: 'decisions.create',
		template: 'template_default_decision'
	},
	{
		slug: 'brainstorming',
		name: 'Brainstorming',
		icon: 'lightbulb',
		renderer: 'brainstorming',
		order: 110,
		description: 'Turn rough ideas into structured, connected boards.',
		rootPath: '/Workspace/Brainstorming',
		action: 'brainstorming.create',
		template: 'template_blank_brainstorm'
	},
	{
		slug: 'shares',
		name: 'Shares',
		icon: 'share-2',
		renderer: 'shares',
		order: 120,
		description: 'Manage links, grants, and access history.',
		rootPath: '/Workspace/Shares'
	}
];

function applicationEntry(application) {
	const id = `io.elembra.${application.slug}`;
	const dashboard = {
		id: `${application.slug}.dashboard`,
		label: application.name,
		renderer: `${application.renderer}-dashboard`,
		order: application.order
	};
	if (application.action) {
		dashboard.action = application.action;
		dashboard.template = application.template;
	}

	return {
		manifest: {
			apiVersion: 'elembra.io/v1alpha1',
			kind: 'Application',
			metadata: {
				id,
				name: application.name,
				version: '1.0.0',
				description: application.description
			},
			runtime: { kind: application.runtime ?? 'embedded' },
			contracts: {
				provides: [{ id: `${id}.api`, version: 'v1alpha1' }],
				requires: []
			},
			resources: [
				{
					type: `${application.slug}.resource`,
					actions: [`${application.slug}.read`]
				}
			],
			contributions: {
				navigation: [
					{
						id: `${application.slug}.navigation`,
						label: application.name,
						icon: application.icon,
						route: `/apps/${application.slug}`,
						order: application.order
					}
				],
				routes: [
					{
						id: `${application.slug}.route`,
						route: `/apps/${application.slug}`,
						renderer: application.renderer
					}
				],
				commands: [],
				dashboard: [dashboard],
				settings: [
					{
						id: `${application.slug}.settings`,
						route: `/settings/apps/${application.slug}`
					}
				],
				searchProviders: [],
				renderers: [],
				admin: []
			},
			integrationEvents: { publishes: [], subscribes: [] },
			configuration: {
				schema: `contracts/${id}/config-v1alpha1.schema.json`
			},
			data: { owner: id, preserveOnDisable: true, exportSupported: true }
		},
		enabled: true,
		configuration: {
			rootPath: application.rootPath,
			permissions: {
				admin_can_configure: true,
				workspace_members_can_use: true,
				allow_public_share: application.slug !== 'chat',
				allow_internal_share: true
			},
			aiIndexing: { enabled: true },
			audit: { enabled: true }
		},
		health: 'healthy'
	};
}

const applicationEntries = applications.map(applicationEntry);

const askAnswer =
	'The Atlas warehouse pilot is planned for a controlled January start. The Q4 roadmap requires arm calibration and the fleet safety review to close before two customer sites go live, then a deployment playbook handoff to Field Operations. The main open risks are the Helios fallback procedure and the unresolved 30- versus 90-day telemetry retention decision.';

const sha = (digit) => `sha256:${digit.repeat(64)}`;

const askResponse = {
	answer: askAnswer,
	citations: [
		{
			resource_ref: `elembra://io.elembra.files/file/${NOTE_IDS.roadmap}?version=${sha('a')}`,
			title: 'Northwind Q4 roadmap',
			location: 'Product/Northwind Q4 roadmap.md',
			provenance: {
				file_id: NOTE_IDS.roadmap,
				note_id: NOTE_IDS.roadmap,
				relative_path: 'Product/Northwind Q4 roadmap.md'
			}
		},
		{
			resource_ref: `elembra://io.elembra.files/file/${FILE_IDS.safety}`,
			title: 'Fleet safety review',
			location: 'Operations/Fleet safety review.pdf',
			provenance: {
				file_id: FILE_IDS.safety,
				relative_path: 'Operations/Fleet safety review.pdf'
			}
		},
		{
			resource_ref: `elembra://io.elembra.files/file/${FILE_IDS.calibration}`,
			title: 'Atlas arm calibration',
			location: 'Engineering/Atlas arm calibration.csv',
			provenance: {
				file_id: FILE_IDS.calibration,
				relative_path: 'Engineering/Atlas arm calibration.csv'
			}
		}
	],
	source_count: 3,
	grounded: true,
	insufficient_evidence: false,
	run_id: 'ask-demo-2026-12-05'
};

const userApplicationPreferences = applications.map((application) => ({
	application_id: `io.elembra.${application.slug}`,
	enabled: true
}));

function json(body, status = 200) {
	return { status, body };
}

function notFound() {
	return json({ error: 'Fixture route not found' }, 404);
}

function matchId(pathname, pattern) {
	const match = pathname.match(pattern);
	return match ? match[1] : null;
}

/**
 * Resolve a mocked API response. Returns `null` when the route is not part of
 * the fixture surface so the caller can surface the miss.
 */
function resolveApi(method, url) {
	const pathname = url.pathname.replace(/^\/api\/v1(?=\/|$)/, '') || '/';
	const page = Number(url.searchParams.get('page') ?? '1');

	if (method === 'GET' && pathname === '/me') return json(USER);
	if (method === 'GET' && pathname === '/applications') {
		return json({ applications: applicationEntries });
	}
	if (method === 'GET' && pathname === '/users/me/applications') {
		return json(userApplicationPreferences);
	}
	if (method === 'GET' && pathname === '/organization-admin/capability') {
		return json({ allowed: false });
	}
	if (method === 'GET' && pathname === '/notifications/unread-count') return json({ count: 2 });
	if (method === 'GET' && pathname === '/features') return json({ invite_enabled: false });

	if (method === 'GET' && pathname === '/folders/tree') return json(rootTree);
	if (method === 'GET' && pathname === '/folders/root/contents') {
		return json({
			folders: topLevelFolders,
			files: rootFiles,
			current_folder_permission: 'Admin'
		});
	}
	if (method === 'GET' && pathname === '/shares/received') return json(receivedShares);

	if (method === 'GET' && pathname === '/files') {
		return json(page === 1 ? rootFiles : []);
	}
	if (method === 'GET' && pathname === '/activity') {
		return json({ items: activityItems, next_cursor: null });
	}

	if (method === 'GET' && pathname === '/shares') {
		return json(page === 1 ? publicShares : []);
	}

	const fileDetail = matchId(pathname, /^\/files\/([^/]+)$/);
	if (method === 'GET' && fileDetail) {
		const found = [...rootFiles, ...receivedShares.map((share) => share.resource_id)].find(
			(candidate) => (typeof candidate === 'string' ? candidate : candidate.id) === fileDetail
		);
		if (typeof found === 'object' && found) return json(found);
		return notFound();
	}

	const fileShares = matchId(pathname, /^\/files\/([^/]+)\/shares$/);
	if (method === 'GET' && fileShares) return json(publicShares);
	const fileRecipients = matchId(pathname, /^\/files\/([^/]+)\/recipients$/);
	if (method === 'GET' && fileRecipients) return json(recipients);
	const fileGroupShares = matchId(pathname, /^\/files\/([^/]+)\/(?:group-shares|share\/groups)$/);
	if (method === 'GET' && fileGroupShares) return json(groupShares);
	const fileThumbnail = matchId(pathname, /^\/files\/([^/]+)\/thumbnail$/);
	if (method === 'GET' && fileThumbnail) return notFound();

	const folderShares = matchId(pathname, /^\/folders\/([^/]+)\/shares$/);
	if (method === 'GET' && folderShares) return json([]);
	const folderRecipients = matchId(pathname, /^\/folders\/([^/]+)\/recipients$/);
	if (method === 'GET' && folderRecipients) return json([]);
	const folderGroupShares = matchId(
		pathname,
		/^\/folders\/([^/]+)\/(?:group-shares|share\/groups)$/
	);
	if (method === 'GET' && folderGroupShares) return json([]);

	if (method === 'GET' && pathname === '/groups/my') return json(groups);

	if (method === 'GET' && pathname === '/notes') {
		return json(page === 1 ? [note] : []);
	}
	const noteDetail = matchId(pathname, /^\/notes\/([^/]+)$/);
	if (method === 'GET' && noteDetail) {
		return noteDetail === NOTE_IDS.roadmap ? json(note) : notFound();
	}
	const noteEvent = matchId(pathname, /^\/calendar\/notes\/([^/]+)\/event$/);
	if (method === 'GET' && noteEvent) return notFound();

	if (method === 'POST' && pathname === '/memory/ask') return json(askResponse);
	if (method === 'GET' && pathname === '/memory/catalog') {
		return json({
			coverage: {
				cataloged: ['Chat messages', 'Files-backed Connector publications'],
				not_tracked: ['Regular Files and Notes', 'Live Mail']
			},
			entries: []
		});
	}
	if (method === 'POST' && pathname === '/search') return json({ results: [], total: 0 });

	if (method === 'GET' && pathname === '/admin/audit') {
		return json({
			entries: [],
			total: 0,
			page,
			per_page: 50
		});
	}

	return null;
}

/**
 * Install the fixture routes on a Playwright BrowserContext.
 *
 * `onUnmatched` receives `METHOD /path` for every API request the fixtures do
 * not answer, which keeps new UI requests from silently becoming UI errors.
 * `onKnown404` reports intentional fixture 404s (file-thumbnail probes and the
 * optional note-calendar probe, which the UI handles with fallbacks).
 */
export async function installApiFixtures(
	context,
	{ onUnmatched = () => {}, onKnown404 = () => {} } = {}
) {
	await context.route('**/api/v1/**', async (route) => {
		const request = route.request();
		const method = request.method();
		const url = new URL(request.url());
		const result = resolveApi(method, url);

		if (!result) {
			onUnmatched(`${method} ${url.pathname}${url.search}`);
			await route.fulfill({
				status: 404,
				contentType: 'application/json',
				body: JSON.stringify({ error: 'Unmatched README screenshot fixture' })
			});
			return;
		}

		if (
			result.status === 404 &&
			(/^\/api\/v1\/files\/[^/]+\/thumbnail$/.test(url.pathname) ||
				/^\/api\/v1\/calendar\/notes\/[^/]+\/event$/.test(url.pathname))
		) {
			onKnown404(`${method} ${url.pathname}`);
		}

		if (result.body === undefined) {
			await route.fulfill({ status: result.status, body: '' });
			return;
		}

		await route.fulfill({
			status: result.status,
			contentType: 'application/json',
			headers: { 'cache-control': 'no-store' },
			body: JSON.stringify(result.body)
		});
	});
}

export const fixtureIds = {
	userId: USER_ID,
	tenantId: TENANT_ID,
	rootFolderId: ROOT_FOLDER_ID,
	folders: FOLDER_IDS,
	files: FILE_IDS,
	notes: NOTE_IDS,
	shares: SHARE_IDS,
	groups: GROUP_IDS,
	decision: DECISION_ID
};

export const fixtureContent = {
	workspaceName: 'Northwind Robotics',
	userDisplayName: USER.display_name,
	userEmail: USER.email,
	roadmapFileName: 'Northwind Q4 roadmap.md',
	roadmapNoteTitle: 'Northwind Q4 Roadmap',
	publicShareToken: 'nw-roadmap-7f3k',
	askQuestion: 'What are the key milestones and open risks for the Atlas warehouse pilot?',
	askAnswer
};
