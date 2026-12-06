# Branding and diagram assets

- `elembra-mark.svg` — interim Elembra mark used by the README hero and the
  screenshot harness. Sharp corners, rust copper (`#C65A1E`) and charcoal
  (`#151515`). This is a working mark, not a final logo.
- `architecture.svg` — platform architecture diagram embedded in the top-level
  README.
- `social-preview.svg`, `social-preview.png` — 1280×640 GitHub social preview.
  Upload `social-preview.png` in the repository **Settings → General → Social
  preview**. The PNG is rendered from the SVG.

`frontend/static/branding/logo.svg` is an exact copy of `elembra-mark.svg`. It
is served only when the frontend is built with
`VITE_BRANDING_LOGO_URL=/branding/logo.svg`, which the README screenshot
harness does automatically.
