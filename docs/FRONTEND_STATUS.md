# Frontend Status

Last updated: 2026-12-14

## Summary

The frontend is no longer a partial shell. It is a substantially implemented SvelteKit SPA that covers the main web file-sharing product — authenticated browsing, sharing, notifications, public-link access, and realtime updates — plus productivity apps (mail, chat, calendar, kanban, brainstorming, meetings, decisions, standups), a scoped Ask surface, and full admin and organization-admin trees.

The current frontend should be described as:

**Substantially implemented and near MVP-complete for the web app**

## Current Frontend Architecture

- SvelteKit SPA using `@sveltejs/adapter-static`
- compiled static assets served by Axum
- primary browser auth flow based on server-managed HTTP-only session cookies
- websocket updates over `/api/ws`
- no production Node.js frontend server requirement
- new frontend work targets the frozen `/api/v1` contract

## Implemented

### App shell and session flow

- authenticated app layout
- login flow
- session bootstrap from the backend
- sidebar, header, search UI, keyboard shortcuts, and toast system

### Dashboard

- summary cards (recent artifacts, updated this week, shared items), a recent activity feed, and quick actions driven by the enabled applications (new note, new board, new meeting, new share, and similar)

### File and folder workflows

- folder-aware file browser
- grid and list views
- upload with progress and drag-and-drop
- rename, delete, move, and replace flows
- folder create, rename, delete, and move flows
- breadcrumb navigation
- file preview modal
- version history modal
- file editor route at `/files/edit/[id]`
- live replication-state badges

### Notes

- dedicated note editor at `/notes/[id]`
- lightweight textarea-based markdown editing with formatting toolbar
- autosave with 1500ms debounce and save-state indicator
- public/private visibility toggle
- public note pages at `/p/note/[shareId]`
- `.md` files open directly in the note editor from the file browser

### Vaults

- vault list with adapter labels (e.g. Obsidian vault)
- vault detail route at `/vaults/[vaultId]`

### Sharing and collaboration

- internal user-to-user sharing from the share modal
- recipient listing, permission updates, and recipient removal
- shared-with-me list
- shared-with-me detail routes for concrete resource types and ids
- dedicated shared file and shared folder routes
- shared-folder nested navigation with URL-backed state
- Shares app surface for in-app share management
- public file links
- public folder links
- upload-only public folder links
- public note sharing with read-only access

### Productivity apps

- generic app renderer at `/apps/[key]` and `/apps/[key]/[id]` hosting the notes, meetings, standups, kanban, decisions, shares, brainstorming, mail, chat, and calendar views, with a generic fallback shell
- dedicated mail app at `/apps/mail`: remote IMAP mailbox, drafts, saved mail, folder archive jobs
- per-app settings at `/settings/apps/[slug]`

### Ask

- ask experience at `/ask` with workspace, folder, note, and chat-channel scopes

### Admin

- full `/admin` tree: users, groups, applications (including chat), templates, workflows, audit, integrations, OIDC, and security settings

### Organization admin

- `/organization-admin` tree: tenant-scoped users, groups, invitations, and audit history

### Public pages

- public share route at `/share/[token]` (files and folders)
- public note pages at `/p/note/[shareId]`
- invite acceptance at `/invite/[token]`
- device pairing pages at `/device` and `/device/approve` (including QR scanning)

### Public share UX

- password-protected public access flow
- public file download view
- public shared-folder browsing
- multi-file uploads to editable public folder links
- drag-and-drop uploads for public folder links
- upload progress in the public share UI

### Notifications and realtime

- backend-backed notifications page
- unread notification count in navigation
- websocket-driven invalidation and toasts
- clickable realtime toasts that open the correct shared resource

### Settings and profile

- tabbed settings interface (General, Security, Devices, Appearance, Sharing, Activity, Applications, Mail)
- standalone profile page with avatar upload
- password change with validation
- active sessions management (view and revoke)
- device pairing (approve via pairing code)
- connected devices management
- theme selection (Light, Dark, System)
- notification preferences UI (email and in-app)
- sharing defaults configuration
- responsive layout for mobile/desktop

## Test Coverage

- 140 unit test files (Vitest) under `frontend/src`, next to the code they cover
- 12 Playwright e2e specs in `frontend/tests`: admin, organization-admin scale, calendar (import, meeting, notes, rescheduling), chat (channel and conversation acceptance), mail-calendar, historical-meeting, institutional, and pilot flows
- known e2e gaps: file upload/share/public-link flows, standalone notes editing, vault sync UI, device pairing, and the kanban/brainstorming/ask apps

## Still Partial

- e2e coverage is concentrated on admin, calendar, chat, and pilot scenarios; the gaps listed above are exercised only by unit tests
- the mobile client does not exist yet, so responsive web support is not the same as a native mobile product

## Current Technical Debt

- the previous SvelteKit/Svelte runtime mismatch has been cleaned up
- the main remaining frontend warning debt is accessibility and markup hygiene, not framework-version drift
- some older UI surfaces still feel functional rather than polished, especially compared to dedicated desktop file manager UX

## Not In Scope Yet

- desktop sync client UX
- full-text search product
- collaborative document editing
- a plugin-style extension surface

## Documentation Note

Older notes that mention token-based browser auth, placeholder notifications, or a missing shared-with-me flow are outdated. Use [docs/STATUS.md](docs/STATUS.md) for overall project state and this document only for frontend-specific maturity.

For stable route and websocket expectations, use [API Contract Freeze](docs/2026-03-21-api-contract-freeze.md).
For client implementation rules, use [Client Integration Checklist](docs/2026-03-21-client-integration-checklist.md).
