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

A push to protected `main` starts [Pilot Release](../.github/workflows/pilot-release.yml)
qualification. Publication requires a separate dispatch on `main` with
`publish_image=true`, the successful qualification run ID and approval in the
`pilot-image-publication` environment. That path promotes the tested backend
archive. The [Release](../.github/workflows/release.yml) workflow qualifies
and publishes the backend and Chat observer separately from Pilot Release.

| Publication | Image tags | GitHub release |
| --- | --- | --- |
| Approved pilot | `sha-<full-source-sha>`, `edge`, `nightly-YYYY-MM-DD` | None |
| Prerelease | `X.Y.Z-<pre>`, `sha-<short>` | Elembra prerelease |
| Stable | `X.Y.Z`, `sha-<short>`, `X.Y`, `X`, `latest` | RustShare release |

[Tag resolution](../scripts/release-tag.sh) strips SemVer build metadata
from Docker tags. Exact version and `sha-<short>` tags are strictly immutable:
they must be absent and are verified by digest read-back before any rolling
alias is updated. The recognized rolling aliases (`X.Y`, `X`, and `latest`)
move to the same verified image digests only after the release gates and
immutable-tag verification pass, and are then verified by digest read-back.
On a partial failure, escalate to maintainers; do not delete tags to bypass
the checks.

## Release Immutability

Maintain the Git version tag at its original commit. Maintainers create the
signed tag after qualification. Protect `v*` against force-pushes and deletion.
The workflow checks commit identity but does not manage repository tag rules.

The `validate-tag` job uses `immutability_decision` in
[`scripts/release-tag.sh`](../scripts/release-tag.sh) before building.
An existing GitHub release rejects **every** attempt, including a manual
dispatch at the original commit or a change limited to pipeline files.
An inconclusive release lookup stops the workflow.

| Operation | Required state before the remaining checks |
| --- | --- |
| Qualification dispatch | Current protected `main`, version tag absent, release absent |
| Version tag push | Valid version tag, release absent |
| Publication dispatch | Existing version tag at the exact dispatch commit, release absent |

Record the source commit and both multi-platform image digests from
qualification. Compare the published references with those digests.
Fix a defective stable release in a new patch version and a defective
prerelease in a new prerelease version. Keep all existing artifacts intact.

Each tag-driven release also publishes `release-manifest.json`. It records the
version, source commit and tree, the matched pre-tag qualification run and
attempt, the publication run, backend and observer image digests, the container
image inventory hash, provenance references, and SHA-256 hashes for every
other release asset (binaries, SBOMs, image inventory, deployment bundle, and
bundle checksum). The workflow validates the exact expected asset set and
attests the manifest with GitHub build provenance before publication. The
manifest intentionally does not include its own hash; its provenance
attestation identifies the manifest subject and avoids self-referential
hashing.

### Published alpha.8 integrity exception request

The published `v0.8.0-alpha.8` bundle records a staging reference under
`localhost:5443`. For verification, use the digest line in the standalone
[release asset](https://github.com/kubedoio/rustshare/releases/download/v0.8.0-alpha.8/container-images.txt)
and compare it with the [frozen identity and bundle verification steps](releases/v0.8.0-alpha.8-attestation-gap.md).
The digest must match the one inside the bundle even though the repository
names differ. Leave the published bundle unchanged.

The bundle attestation covers the archive. Image and release provenance,
the prerelease flag discrepancy and the maintainer and security-owner decision
remain tracked in [#644](https://github.com/kubedoio/rustshare/issues/644).
This guidance grants no publication or deployment approval.

---

## Pre-release Validation

Do not create a version tag to start qualification. From the current protected
`main` commit, run **Release → Run workflow** with the version and
`qualification_only=true`. This path requires each named protected-main
workflow to complete successfully; a missing, running, or skipped workflow
is not a pass. It rejects an existing version tag/release, tests the exact
commit, runs strict image scans, and retains an attested deterministic
candidate bundle bound to the source tree, run/attempt, and both image digests.
Qualification does not create a tag or GitHub Release.

Then run **Candidate Qualification Acceptance** from that same source SHA. It
consumes the retained bundle and produces attested installed, restart, group
authorization/revocation, public-share browser, backup, and representative
restore results. Tag-driven publication is blocked without evidence matching
the exact version, source, image digests, and bundle checksum; publication
reuses the accepted archive. See [Installed Release Candidate Qualification](runbooks/installed-release-qualification.md)
for the operator sequence and artifact checks.

This changes the release gate and operator sequence; release-owner review is
required before relying on it. It does not replace separate human review,
environment approval, live QA, or customer deployment authorization.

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

`release.yml` uses a pre-tag qualification dispatch followed by a
human-authorized publication. Both use the exact same immutable image digests:

1. **Qualify before tag** — dispatch on the current protected `main` SHA with
   `qualification_only=true`. The workflow verifies the main ref and completed
   checks, builds and pushes run-scoped candidate images, records each
   platform's backend ELF dependencies, boots both platforms, and strictly
   scans backend and observer images on amd64 and arm64.
2. **Prepare the candidate bundle** — the workflow generates SBOMs and
   provenance, records its run/attempt, uploads a deterministic bundle with a
   checksum and attestation, and retains `qualified-<full-commit-sha>` images.
3. **Installed acceptance** — dispatch Candidate Qualification Acceptance
   against that run. It verifies the bundle and image identities and retains
   machine-verifiable acceptance evidence.
4. **Create the version tag** — only after acceptance and required owner
   decisions, create and push the signed version tag at the qualified SHA.
5. **Reverify and promote** — the release workflow requires the exact
   `acceptance_run_id`, verifies its producer and evidence, resolves the
   qualified image digests, repeats the platform boot and strict vulnerability
   scans, then promotes the digests. It does not rebuild images or regenerate
   the accepted deployment bundle.
   Digest inspection captures the full registry response before parsing it;
   this avoids a possible SIGPIPE when an early parser exit is combined with
   `pipefail`. The recorded alpha.7 tag run ended at this lookup with exit 255
   and no underlying registry diagnostic. The CI release-digest contract
   checks both exact source-qualified refs and confirms this lookup invokes no
   build or promotion command.
5. **Release** — after promotion, SBOMs, and attestations all pass, create the
   GitHub Release from the version tag.

Before promotion, a rejected candidate can leave run-scoped images.
Registry pushes and GitHub release creation are separate operations. A failure
during or after promotion can leave partial tags. Record the run, tag and
digest inventory for maintainer review before any further action. Never
assume a failed workflow left the registry unchanged.

---

## Stable Release Checklist

Follow these steps in order.

1. **Update `CHANGELOG.md`**
   - Move items from "Unreleased" to a new `## [X.Y.Z] - YYYY-MM-DD` section.
   - Link the diff: `https://github.com/kubedoio/rustshare/compare/vA.B.C...vX.Y.Z`

2. **Update `docs/upgrading.md`**
   - Add version-specific notes for this release.
   - Document any breaking changes or new environment variables.

3. **Run the full test suite locally**
   ```bash
   cargo test --workspace
   (cd frontend && npm run test)
   ./scripts/final-launch-smoke.sh
   ```

4. **Merge preparation changes through a reviewed PR.** Sign off with
   `git commit -s`. Wait for the protected-branch checks on the resulting
   `main` commit. Run [pre-tag qualification](#pre-release-validation) for
   that commit and record its full SHA and both verified image digests.

5. **Create and verify the signed tag at the qualified commit.** Set
   `QUALIFIED_SHA` to the recorded full commit SHA before running these commands.

   ```bash
   git tag -s vX.Y.Z "${QUALIFIED_SHA:?missing qualified commit}" -m "Release vX.Y.Z"
   git tag -v vX.Y.Z
   ```

6. **Push the tag**
   ```bash
   git push origin vX.Y.Z
   ```

7. **Wait for the release workflow**
   - Monitor `.github/workflows/release.yml` on the Actions tab.
   - Confirm binary builds, SBOMs, attestations and promotion of the qualified images.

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
   git switch -c hotfix/next-patch vX.Y.Z
   ```

2. **Apply the minimal fix.** Do not bundle unrelated changes.

3. **Fast-track validation**
   - Run the affected tests.
   - Run `./scripts/final-launch-smoke.sh`.
   - If the fix is in a critical path, run `./scripts/run-restore-drill.sh` against a backup to confirm data integrity.

4. **Update `CHANGELOG.md` and `docs/upgrading.md`** with the hotfix description.

5. **Merge through a reviewed PR and qualify the next patch** using the
   [stable checklist](#stable-release-checklist). For example, follow
   `v1.2.3` with `v1.2.4`. Appending `+1` changes only build metadata and
   would select the same Docker version tag.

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

Use an annotated, signed tag for the qualified commit as described in the
[SemVer policy](#semver-policy). Stable releases require a GPG signature.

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

This historical repair predates the [current immutability rule](#release-immutability).
The workflow now rejects attempts to republish an existing release.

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

## Build inputs

Release binaries use Cargo.lock with `--locked`. The backend frontend stage
uses `npm ci --ignore-scripts`. The release container and default builders
use reviewed digests. Pilot Release separately resolves and records the
current digests of the same tags, which may supersede these defaults. Use the
[builder update procedure](DEPENDENCY_MANAGEMENT.md#builder-updates) to
reconcile drift. These checks do not establish bit-for-bit reproducibility.

For precompiled qualification builds the workflow verifies each binary's
GitHub build provenance before passing its SHA-256 to Docker. Supply
`RUSTSHARE_SERVER_SHA256_AMD64` for linux/amd64 and
`RUSTSHARE_SERVER_SHA256_ARM64` for linux/arm64 when using
`USE_PRECOMPILED=true`. These are hashes of the verified inputs before
stripping. A local checksum alone cannot establish provenance.
