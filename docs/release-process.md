# RustShare Release Process

This document defines how RustShare maintainers cut, publish, and manage releases.

> **Maintainers:** @senolcolak, @zoorpha  
> **Registries:** `ghcr.io/kubedoio/rustshare-backend` and
> `ghcr.io/kubedoio/rustshare-chat-observer`
> **CI Workflow:** `.github/workflows/release.yml` (stable + prerelease tags), `.github/workflows/pilot-release.yml` (main/edge)

---

## SemVer Policy

RustShare follows **strict SemVer 2.0.0**.

- **Tag format:** `vMAJOR.MINOR.PATCH` (e.g., `v0.3.1`, `v1.0.0`), optionally
  with a SemVer prerelease segment (e.g., `v0.8.0-alpha.1`, `v1.0.0-rc.1`)
- `MAJOR` — incompatible API or behavioral changes
- `MINOR` — backward-compatible functionality additions
- `PATCH` — backward-compatible bug fixes

Only annotated, signed Git tags are valid release triggers.

---

## Pre-1.0 Policy

While the project is `< 1.0.0`:

- **MINOR bumps may contain breaking changes.** A move from `0.2.0` → `0.3.0` can require operator action.
- **PATCH is for fixes and safe additions.** A move from `0.2.0` → `0.2.1` should be safe to apply without reading the changelog.

**Action for users:**

- Pin to exact versions (`0.3.1`, not `0.3` or `0`) in production.
- Always read [`CHANGELOG.md`](../CHANGELOG.md) and [`docs/upgrading.md`](upgrading.md) before upgrading across MINOR boundaries.

---

## Release Channels

The release workflows publish the following Docker tags:

- **`.github/workflows/pilot-release.yml`** (main branch): `edge`, `nightly-YYYY-MM-DD`, `sha-<gitsha>`
- **`.github/workflows/release.yml`** (stable tags): `X.Y.Z`, `X.Y`, `X`, `latest`, `sha-<gitsha>`; prerelease tags: `X.Y.Z-<pre>` only (no `latest`/aliases)

> **Note:** `release.yml` accepts `vX.Y.Z` stable tags and SemVer prerelease
> tags (`vX.Y.Z-alpha.N`, `vX.Y.Z-rc.N`, …) — the grammar lives in
> `scripts/release-tag.sh` (single source of truth). Prerelease tags publish a
> version-only Docker tag and a GitHub **prerelease**; `latest` and the rolling
> aliases are moved by stable tags only (see [Pre-release Validation](#pre-release-validation)).
> Release naming is a deliberate rule: prerelease releases are branded
> **Elembra v<version>** (the Elembra preview line), while stable releases
> keep the **RustShare v<version>** name.

Combined tag matrix:

| Tag | Source | Stability | Use case |
|-----|--------|-----------|----------|
| `edge` | Latest `main` push | Unstable | Development, CI validation |
| `nightly-YYYY-MM-DD` | Dated `main` push | Unstable | Snapshot testing, bisecting |
| `sha-<gitsha>` | Every build | Unstable | Exact reproducibility |
| `X.Y.Z` | Stable tag (`vX.Y.Z`) | Stable | Production deployments |
| `X.Y.Z-<prerelease>` | Prerelease tag (`vX.Y.Z-alpha.N` / `-rc.N`) | Unstable preview | Version-only image tag + GitHub prerelease; never `latest` |
| `X.Y` | Rolling minor alias | Stable | Automatic patch uptake |
| `X` | Rolling major alias | Stable | Automatic minor uptake (post-1.0) |
| `latest` | Latest stable tag only | Stable | Quick start, never `main` |

**Rules:**

- `latest` is **only** moved by stable version tags. A `main` push or a
  prerelease tag never overwrites `latest`.
- Rolling aliases (`X.Y`, `X`) are updated on every stable release so users can choose their uptake cadence; prerelease tags never update them.
- Prerelease tags publish a **version-only** image tag plus the `sha-<gitsha>` tag, and create a GitHub prerelease (named `Elembra vX.Y.Z-<pre>`).

---

## Release Immutability

Release-channel immutability is **policy backed by pipeline enforcement and
repository controls**: the workflow enforces what it can, and the remainder is
guarded by tag protection rules and maintainer discipline.

- **Git version tags are never force-moved or deleted — policy + mitigation,
  not enforced by the workflow.** The release workflow itself never creates,
  moves, or deletes tags; tags are pushed by maintainers and must stay pinned
  to their original commit forever. The pipeline enforces what it can — a
  release run only ever accepts a tag whose commit it can verify against the
  commit it runs on, and a tag push against an already-released version is
  rejected by `validate-tag` regardless. The operational control is
  **repo-level tag protection rules on `v*`** (recommend enabling: no
  force-push, no deletion) plus org-admin discipline.
- **Docker version tags are never republished — enforced.** The version image
  tags (`X.Y.Z`, `X.Y.Z-<pre>`) are published only after the boot gate, and
  `validate-tag` refuses to release a version whose GitHub release already
  exists — via tag push, and via an honest `workflow_dispatch` (a dispatch
  whose tag does not point at the run commit is rejected). The rolling aliases
  (`X.Y`, `X`, `latest`) are moved by CI only as part of a successful stable
  release — never by a prerelease and never by a failed run (the manual alias
  retag in the [Rollback Procedure](#rollback-procedure) below remains an
  explicit operator exception).
- **Every release identifies exactly one source commit and one image digest.**
  The source commit is the Git tag, verified by the workflow against the
  commit it runs on; the image digest is the digest of the multi-arch
  candidate image built from that commit, and all released Docker tags point
  at it. Promotion re-tags the verified digest — it never rebuilds (a repair
  run may move the version's Docker tags to a rebuilt digest of the SAME
  commit).
- **A defective release is fixed by the next version of the same class, never
  by re-publishing the defective one.** A defective stable release is fixed by
  the next stable patch (`v0.7.0` → `v0.7.1`); a defective prerelease by the
  next prerelease version (`v0.8.0-alpha.1` → `v0.8.0-alpha.2`). The defective
  version's tags and digest stay as they were.

**Residual risk — force-moved tags.** The one path that can bypass the
pipeline checks is a force-moved tag: if someone with push access force-pushes
`v0.7.0` to a new commit and then dispatches that version, the dispatch guard
passes (the tag does point at the run commit) and the immutability check
passes (a release exists, so the run is treated as a repair). This requires
**two elevated actions** and is exactly what **repo-level tag protection rules
on `v*` (no force-push, no deletion)** prevent; org-admin discipline is the
last line of defense. Even then the release record is not silently rewritten:
the GitHub Release and its binary assets always remain those of the commit
they were originally published from.

**The only exception — remediation/repair runs.** A release that was published
from the correct commit but produced a broken artifact (e.g. a bad image or a
failed build) may be re-run via **`workflow_dispatch` only**. There are two
sanctioned repair shapes:

1. **Same-commit re-run:** the version tag points at the exact commit being
   dispatched (existing dispatch guard, issue #256). The artifact is rebuilt
   from the same source and re-gated. **and/or**
2. **Pipeline-only fix:** the dispatch commit differs from the tag commit, but
   the tree diff is limited to release-pipeline orchestration files
   (`.github/workflows/release.yml`, `.github/workflows/release-tag-validation.yml`,
   `scripts/release-tag.sh`, `docs/release-process.md`). **The Dockerfile and
   all application code are excluded** — a different image must ship as a new
   version.

A repair run additionally requires:

- A GitHub release already exists for that version (repair is only meaningful
  for an already-released version), **and**
- The trigger is `workflow_dispatch` — a tag push against an already-released
  version is a force-move/duplicate attempt and is rejected.

The decision is made in `validate-tag`, before anything is built, by the pure
`immutability_decision` function in `scripts/release-tag.sh`:

| Release exists | Event | Tag commit vs run commit | Tree diff | Decision |
|----------------|-------|--------------------------|-----------|----------|
| no | any | — | — | ALLOW |
| yes | `workflow_dispatch` | same | — | ALLOW (repair mode) |
| yes | `workflow_dispatch` | different | pipeline-only | ALLOW (repair mode) |
| yes | `workflow_dispatch` | different | includes Dockerfile or app code | FAIL |
| yes | tag push | — | — | FAIL |

---

## Pre-release Validation

Do not create a version tag to start qualification. From the current protected
`main` commit, run **Release → Run workflow** with the version and
`qualification_only=true`. This path verifies that protected-main checks have
completed successfully, rejects an existing version tag/release, builds and
tests the exact commit, runs strict image scans, and generates SBOMs and
provenance before attaching `qualified-<full-commit-sha>` to the verified image
digests. The workflow summary records the source SHA and both immutable digests.

Only after qualification succeeds, create and push the signed `vX.Y.Z` or
`vX.Y.Z-alpha.N` tag at that exact commit. The tag-triggered run resolves the
qualified digests, repeats the platform boot and vulnerability gates, promotes
the version tags without rebuilding the images, and publishes the GitHub
release. Prerelease image tags are version-only; `latest` and rolling aliases
are never moved.

Before pushing a stable tag, the maintainer must complete the validation
checklist against the exact commit to be tagged:

1. **Backend gates**: `cargo fmt --all --check`, clippy (`-D warnings`),
   `cargo test --workspace --all-features --lib`, release build,
   `cargo sqlx prepare --workspace --check`, `cargo deny ... check`.
2. **Frontend gates**: `npm ci`, `npm run check`, `npm run lint`,
   `npm run test`, `npm run build`, `npm audit --audit-level=high`.
3. **Live-DB integration suite**: PostgreSQL (pgvector) + RustFS, migrations
   applied, `cargo test --workspace --all-features -- --ignored --skip upstream_buzz_transport::disposable_service_tests`.
4. **Clean deployment smoke**: boot the documented Compose stack from a clean
   state and run `./scripts/final-launch-smoke.sh`.
5. **Migration drill**: install the canonical baseline from an empty database
   and verify idempotent bootstrap. Run an upgrade drill only from a release
   version that the project documents as supported. The first supported
   Elembra baseline explicitly retires alpha.5/alpha.6 development database
   upgrades.
6. **Backup/restore drill**: `./scripts/backup-stack.sh` →
   `./scripts/verify-backup-bundle.sh` → `./scripts/run-restore-drill.sh` /
   `post-restore-smoke.sh`.
7. **Security suite**: tenant isolation, share authorization/revocation, CSRF,
   authentication, SSRF, Mail privacy/sanitization, object-storage credential
   isolation.

When a staging environment is available, also deploy the qualified candidate
to staging and run the integration suites there. If issues are found, fix them
on `main`, merge, and run qualification again against the new protected commit
before creating its version tag.

---

## Promotion Pipeline

`release.yml` uses a pre-tag qualification dispatch followed by a tag-triggered
publication. Both use the exact same immutable image digests:

1. **Qualify before tag** — dispatch on the current protected `main` SHA with
   `qualification_only=true`. The workflow verifies the main ref and completed
   checks, builds and pushes run-scoped candidate images, records each
   platform's backend ELF dependencies, boots both platforms, and strictly
   scans backend and observer images on amd64 and arm64.
2. **Qualify artifacts** — only after those gates pass, the workflow generates
   binary and image SBOMs and provenance attestations, then publishes
   `qualified-<full-commit-sha>` references to the verified digests. The run
   summary is the evidence to use before creating the Git tag.
3. **Create the version tag** — create and push the signed version tag at the
   qualified SHA. This is the first point at which the release version tag
   exists.
4. **Reverify and promote** — the tag-triggered workflow resolves those
   qualified image digests (it fails if qualification is missing), repeats the
   platform boot and strict vulnerability scans, then promotes the verified
   digests to the version and `sha-<short>` tags. It does not rebuild images.
   Digest inspection captures the full registry response before parsing it;
   this avoids a possible SIGPIPE when an early parser exit is combined with
   `pipefail`. The recorded alpha.7 tag run ended at this lookup with exit 255
   and no underlying registry diagnostic. The CI release-digest contract
   checks both exact source-qualified refs and confirms this lookup invokes no
   build or promotion command.
5. **Release** — after promotion, SBOMs, and attestations all pass, create the
   GitHub Release from the version tag.

A pre-tag failure creates no qualified image references, Git version tag, or
GitHub Release. A failed tag-triggered gate creates no release-version image
tags or GitHub Release. Run-scoped candidate images are unadvertised and can
be removed after the corresponding evidence retention window.

---

## Stable Release Checklist

Before pushing a stable tag, complete every step:

1. **Update `CHANGELOG.md`**
   - Move items from "Unreleased" to a new `## [X.Y.Z] - YYYY-MM-DD` section.
   - Link the diff: `https://github.com/kubedoio/rustshare/compare/vA.B.C...vX.Y.Z`

2. **Update `docs/upgrading.md`**
   - Add version-specific notes for this release.
   - Document any breaking changes or new environment variables.

3. **Run the full test suite locally**
   ```bash
   cargo test --workspace
   cd frontend && npm run test
   ./scripts/final-launch-smoke.sh
   ```

4. **Commit documentation changes**
   ```bash
   git add CHANGELOG.md docs/upgrading.md
   git commit -m "docs: prepare release vX.Y.Z"
   git push origin main
   ```

5. **Create a signed Git tag**
   ```bash
   git tag -s vX.Y.Z -m "Release vX.Y.Z"
   ```
   > All stable tags **must** be GPG-signed. See [Git Tag Signing](#git-tag-signing) below.

6. **Push the tag**
   ```bash
   git push origin vX.Y.Z
   ```

7. **Wait for the release workflow**
   - Monitor `.github/workflows/release.yml` on the Actions tab.
   - Confirm binaries, SBOMs, and Docker images are built and attested successfully.

8. **Verify the published artifacts**
   - **GitHub Release:** Auto-generated from the tag.
   - **Deployment bundle:** Download `rustshare-v<version>-deployment-bundle.tar.gz`
     and its `.sha256` file, verify the checksum, and confirm the bundled
     `container-images.txt` contains the published image digests.
   - **Docker tags:** `X.Y.Z`, `X.Y`, `X`, `latest`, and `sha-<short>` on both
     `ghcr.io/kubedoio/rustshare-backend` and
     `ghcr.io/kubedoio/rustshare-chat-observer`.
   - **SBOM & attestation:** Verify attestation is available in the package registry.
   - **Binary artifacts:** Download and sanity-check the Linux `x86_64` and `aarch64` binaries attached to the GitHub Release.

9. **Announce (if applicable)**
   - Post to relevant channels (GitHub Discussions, Discord, Mastodon, etc.).
   - Include a link to the release notes and `docs/upgrading.md`.

---

## Emergency Release / Hotfix

For security fixes or critical regressions requiring immediate shipment:

1. **Create a hotfix branch from the last stable tag**
   ```bash
   git checkout -b hotfix/vX.Y.Z+1 vX.Y.Z
   ```

2. **Apply the minimal fix.** Do not bundle unrelated changes.

3. **Fast-track validation**
   - Run the affected tests.
   - Run `./scripts/final-launch-smoke.sh`.
   - If the fix is in a critical path, run `./scripts/run-restore-drill.sh` against a backup to confirm data integrity.

4. **Update `CHANGELOG.md` and `docs/upgrading.md`** with the hotfix description.

5. **Tag and push**
   ```bash
   git tag -s vX.Y.Z+1 -m "Hotfix vX.Y.Z+1"
   git push origin vX.Y.Z+1
   ```

6. **Merge the hotfix back to `main`** immediately after the release succeeds.

---

## Rollback Procedure

If a stable release is found to be defective after publication:

1. **Do not delete the tag or the GitHub Release.** Deletion breaks downstream caches and mirrors.
2. **Edit the GitHub Release notes** to mark it as deprecated:
   - Add a prominent `## ⚠️ Deprecated` banner at the top.
   - Explain why it is deprecated and which version to use instead.
3. **Keep the previous immutable release available and point deployments to it**
   ```bash
   # Use the previous release digest recorded in its release evidence.
   docker pull ghcr.io/kubedoio/rustshare-backend@sha256:<previous-digest>
   ```
   > Customer Alpha deployments must update their configured digest and never
   > depend on a mutable `latest` or rolling alias.
4. **Notify users** via the same channels used for the release announcement.
5. **Document the incident** in `CHANGELOG.md` under the rolled-back version.

---

## Git Tag Signing

All stable release tags (`v*`) must be GPG-signed. Release candidates are encouraged but not strictly required to be signed.

**Requirement:**

```bash
git tag -s vX.Y.Z -m "Release vX.Y.Z"
```

**Verify a tag before trusting it:**

```bash
git tag -v vX.Y.Z
```

**Tips:**

- Configure your signing key globally:
  ```bash
  git config --global user.signingkey YOUR_KEY_ID
  git config --global tag.gpgSign true
  ```
- Upload your public key to GitHub so tags show "Verified."
- Ensure the release workflow does not push tags; maintainers push signed tags from local machines.

---

## Binary Artifacts

The release workflow builds and attaches static Linux binaries to each GitHub Release:

| Target | Expected artifact |
|--------|-------------------|
| `x86_64-unknown-linux-gnu` | `rustshare-server-x86_64-unknown-linux-gnu` |
| `aarch64-unknown-linux-gnu` | `rustshare-server-aarch64-unknown-linux-gnu` |

These binaries are built by `release.yml` (job `build-binaries`) with the pinned
Rust toolchain (1.97.1) and cross-compilation toolchain for `aarch64`, then
consumed by the container-image build. Operators who prefer binaries over Docker
can download them directly from the release page.

## v0.7.0 remediation record (2026-08-17)

The v0.7.0 image shipped by the pre-hardening pipeline was broken (missing
exec bit + glibc 2.39 binary in the bookworm runtime). Remediation chosen:
**REBUILD from the unchanged v0.7.0 source commit** (148746f8) through the
gated pipeline via the sanctioned repair path (branch `repair/v0.7.0`:
pipeline files only; `workflow_dispatch` at that branch with `version=0.7.0`).

Result:
- The moving tags `0.7.0`, `0.7`, `0`, `latest` were **repointed to the
  boot-gated, bookworm-built digest** `sha256:66b9dffb…` (exec bit + loader
  verified by the pipeline gate and post-hoc).
- The historical v0.7.0 GitHub Release record and its binary/SBOM assets
  were **preserved unchanged** (release-exists check skipped creation).
- The original broken digest remains referenced only by the immutable
  `sha-148746f` tag (historical evidence of the original build).
- Elembra v0.8.0-alpha.1 was **not** made `latest`; it remains a prerelease
  with its own immutable tags.

### Non-public candidate installation

An unpublished Pilot archive can be admitted to an operator-controlled private
TLS registry without rebuilding or weakening release image validation. Install
`gh`, `skopeo`, and Python 3; authenticate `gh` for Actions attestations and
both `skopeo login REGISTRY` and `docker login REGISTRY` using the approved
staging credentials. Docker also needs registry authentication when pulling the
returned immutable reference. Configure the
registry CA in the standard containers/Docker trust directories when needed.
The staging registry must restrict access to the qualification operators.

Check out the protected source recorded by the successful Pilot run and download
its complete tested-image artifact. From the tooling checkout, run:

```bash
python3 scripts/stage-qualified-pilot.py \
  --artifact-dir /path/to/tested-image-artifact \
  --source-root /path/to/qualified-source \
  --destination staging.example/private/rustshare-backend:alpha8-candidate
```

The command verifies source-bound evidence and GitHub producer attestations,
then copies every OCI manifest with `--preserve-digests` and verifies the registry
root. Its stdout is the immutable install reference. Set
`RUSTSHARE_BACKEND_IMAGE` to that reference for the existing release profile;
retain the separately qualified observer reference. TLS and digest validation
remain enabled. Do not treat archive attestations as registry-bound attestations.
Retain the archive, tested-image metadata, producer run/attempt, registry root,
platform manifest/config, and installed container identity with acceptance evidence.
Public promotion must copy this same graph with digests preserved and verify its
root; it must not rebuild the tested backend.

`Candidate archive installation` exercises admission on a GitHub-hosted runner
using a runner-local TLS registry bound to loopback. It installs the retained
protected candidate, runs the existing synthetic Files/Notes/sharing/lifecycle
journey and restart persistence checks, and records actual storage mounts. This
is core-stack candidate admission evidence; it does not establish full operator,
Chat, browser, monitoring, backup/restore or independent approval acceptance.

For the bounded core release without Chat, initialize with
`./scripts/elembra.sh init --release --core-only`, then run
`./scripts/elembra.sh up`. This explicitly persisted mode starts only PostgreSQL,
RustFS, backend and nginx, and does not require an observer image. It retains
production secure-cookie and loopback proxy defaults; configure HTTPS before
operator use. To opt into Chat later, provide its qualified observer digest and
run `init --release --with-chat`. The installed acceptance job uses a documented
runner-local HTTP overlay only, with synthetic credentials and isolated volumes.

A core-only candidate bundle can be generated without an observer artifact:

```bash
scripts/package-release-bundle.sh --core-only 0.8.0-alpha.8 SOURCE_SHA \
  staging.example/private/rustshare-backend@sha256:DIGEST OUTPUT_DIRECTORY
```

Replace the uppercase placeholders with the verified source, full digest and
output directory. The original five-argument bundled-Chat packaging command
remains unchanged. The core bundle records both the backend source and deployment
tooling commit, includes the isolated restore Compose profile, and explicitly
excludes Chat from its installation instructions. Verify the archive checksum and
every internal `SHA256SUMS` entry before installation.

When the backend reference passed on the command line points at a private or
qualification staging registry, also pass the canonical public reference:

```bash
scripts/package-release-bundle.sh --core-only \
  --public-image ghcr.io/kubedoio/rustshare-backend@sha256:DIGEST \
  0.8.0-alpha.8 SOURCE_SHA \
  staging.example/private/rustshare-backend@sha256:DIGEST OUTPUT_DIRECTORY
```

`--public-image` (or the `RUSTSHARE_PUBLIC_BACKEND_IMAGE` environment variable)
must name the same content digest as the qualified image. The bundle then writes
the public reference to `container-images.txt`, keeps the qualification
reference in `container-images.qualification.txt`, and records both in
`RELEASE-MANIFEST.env`. Operators install from `container-images.txt`; the
candidate-install runner uses `container-images.qualification.txt` explicitly.
Calling the script without `--public-image` remains valid and keeps the original
single-file layout.

For an explicitly authorized core Early Access publication, use the existing
protected `Pilot Release` publication gate with `qualification_run_id` set to the
installed producer run. Its promotion admits the retained attested archive and
copies aliases with OCI digests preserved. Use that exact resulting GHCR digest
for the core bundle. This is separate from the full Release workflow's
multi-platform backend/observer qualification; do not rebuild the tested Pilot
backend merely to enter that route. No publication authorization is implied by
candidate admission or bundle generation.
