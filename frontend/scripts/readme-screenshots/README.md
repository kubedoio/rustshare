# README screenshots

Self-contained Playwright harness that captures the product screenshots used by
the repository README. It runs against the production SvelteKit build and talks
to **no real backend**: every `/api/v1/**` request is answered from
`fixtures.mjs` with deterministic, entirely fictional demo data for the
`northwind.demo` workspace.

## What it produces

PNGs are written to `docs/assets/screenshots/`:

| File              | Route                        | Shows                                            |
| ----------------- | ---------------------------- | ------------------------------------------------ |
| `dashboard.png`   | `/dashboard`                 | Workspace overview, metrics, recent activity     |
| `files.png`       | `/files`                     | File browser with folders and shared files       |
| `sharing.png`     | `/files` (share dialog open) | Share dialog showing people, groups, permissions |
| `note-editor.png` | `/apps/notes/<note-id>`      | Note open in the rich Markdown editor            |
| `ask.png`         | `/ask`                       | Grounded answer with citations for a question    |

## Usage

From `frontend/`:

```bash
# Rebuild with same-origin API and Elembra branding, then capture every
# screenshot.
npm run screenshots:readme
```

Or run the steps manually:

```bash
cd frontend
VITE_API_URL=/api/v1 \
VITE_BRANDING_NAME=Elembra \
VITE_BRANDING_LOGO_URL=/branding/logo.svg \
npm run build
node scripts/readme-screenshots/capture.mjs
```

`capture.mjs` starts the local static server itself; you do not need to run
`serve.mjs` separately. It refuses to overwrite the committed screenshots unless
the sidebar brand link resolves to **Elembra** and `/branding/logo.svg`, so a
plain `npm run build` without the branding variables fails loudly instead of
silently replacing the README images. `serve.mjs` is only a static file server:
it does not install the API fixtures, so opening it by hand shows error/login
states for `/api/v1/**` requests. Use `npm run screenshots:readme` for the mocked
experience, or run `serve.mjs` only to inspect the built frontend shell:

```bash
node scripts/readme-screenshots/serve.mjs   # http://127.0.0.1:4174, no API fixtures
```

## How it works

- **`fixtures.mjs`** — the fictional API surface (`/me`, `/applications`,
  `/files`, `/folders/**`, `/shares/**`, `/activity`, `/memory/ask`, and
  friends) plus `installApiFixtures(context)`, which registers a single
  `context.route('**/api/v1/**', …)` handler. Unmatched requests are reported,
  answered with `404`, and fail the run so a newly added UI request surfaces
  instead of silently producing a broken screenshot.
- **`serve.mjs`** — a minimal static file server for `frontend/build` with SPA
  fallback to `200.html`, so deep links such as `/apps/notes/<id>` resolve.
- **`capture.mjs`** — launches Chromium, installs the fixtures before
  navigation, neutralises the WebSocket so nothing waits on a socket, and
  screenshots a fixed `1600×1000` viewport. It waits for meaningful content
  (never skeletons/spinners), rejects error or "Redirecting to login" states,
  and writes a `*.failure.png` alongside any screenshot that fails. The static
  build is served under the fictional `app.northwind.demo:4174` host (mapped to
  `127.0.0.1` with Chromium's host-resolver rules) so generated share URLs look
  like a real deployment instead of a loopback address. The browser clock is
  pinned to `2026-12-06T09:00:00Z` so relative labels such as "17h ago" do not
  change between runs, stale `*.failure.png` files are removed before
  capturing, and Chromium runs with GPU rasterization and LCD subpixel text
  disabled so repeated captures are byte-stable. Unmatched or failed API
  requests, unexpected console errors (other than the documented thumbnail and
  note-calendar 404s), and static 404s fail the run after the diagnostics are
  printed.

## Requirements

- A prior build using the branding env vars above (or just use the npm script).
- Playwright's Chromium browser (`npx playwright install chromium`) available
  through the `@playwright/test` dependency already in `package.json`.

## Notes

- All data is fictional. No real credentials, tokens, or personal data are
  used, and the fixtures never contact a real service.
- The build uses `VITE_BRANDING_NAME=Elembra` and
  `VITE_BRANDING_LOGO_URL=/branding/logo.svg`; that logo is an exact copy of
  `docs/assets/branding/elembra-mark.svg` served from
  `frontend/static/branding/logo.svg`.
- The files capture applies one scoped, screenshot-only CSS rule to keep the
  "Items per page" label on one line. Application source is unchanged.
- The only expected console messages are 404s for file thumbnails and the
  optional note-calendar probe; the UI handles the first with a file-type icon
  and the second as "no linked event", so nothing broken appears on screen.
- Failure screenshots are diagnostic only; `docs/assets/screenshots/*.failure.png`
  is ignored by Git.
- The harness only writes into `docs/assets/screenshots/`. It does not modify
  application source or API contracts.
