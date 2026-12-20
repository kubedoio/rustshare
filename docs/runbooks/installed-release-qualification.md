# Installed release candidate qualification

This runbook qualifies an immutable pre-tag candidate bundle. It does not
create a Git tag or GitHub Release. Run the registry-writing image
qualification only after the release owner authorizes that workflow.

## Status vocabulary

- **IMPLEMENTED** — code, workflow, and operator steps exist.
- **AUTOMATED_VERIFIED** — local contract and negative-fixture checks pass.
- **INSTALLED_VERIFIED** — the exact candidate bundle completed installed
  acceptance and its attested evidence passed the release gate.
- **LIVE_ACCEPTANCE_PENDING** — separate external QA or live issue acceptance
  remains open. Disposable tests do not close issues #643 or #675.
- **OWNER_DECISION_REQUIRED** — version, release-policy, security, and
  authorization decisions remain with the release owner.
- **NOT_RUN** — a real candidate run was not performed; fixture tests are not
  installed acceptance.
- **BLOCKED** — a required workflow, artifact, review, or approval is missing
  or failed.

## 1. Confirm the source and version

Use the exact protected `main` SHA selected for the candidate. Confirm that
the proposed version follows the repository's alpha sequence and has no
existing tag or release. Treat an API/network error as a blocked identity
check, not as evidence that the version is available.

~~~bash
VERSION=0.8.0-alpha.9
SOURCE_SHA=$(git rev-parse origin/main)
SOURCE_TREE=$(git rev-parse "${SOURCE_SHA}^{tree}")
git ls-remote --tags origin "refs/tags/v${VERSION}"
gh release view "v${VERSION}" --repo kubedoio/rustshare
~~~

Record the SHA, tree, and version in the qualification record.

## 2. Prepare the candidate bundle

After the owner authorizes candidate image publication, dispatch Release from
protected `main` with `qualification_only=true`:

~~~bash
gh workflow run release.yml --repo kubedoio/rustshare --ref main \
  --field version="${VERSION}" --field qualification_only=true
~~~

This builds and qualifies the exact source images, writes the existing
run-scoped/qualified registry references, prepares and attests a deterministic
deployment bundle, and retains it as
`candidate-deployment-bundle-<run-id>-<attempt>`. It must not create a tag or
GitHub Release. A failed, incomplete, or superseded run is not reusable.

Record the qualification run ID and attempt. Download the bundle from that
run, then verify its checksum and attestation before proceeding:

~~~bash
QUALIFICATION_RUN_ID=123456789
QUALIFICATION_ATTEMPT=1
mkdir -p candidate-artifact
gh run download "${QUALIFICATION_RUN_ID}" --repo kubedoio/rustshare \
  --name "candidate-deployment-bundle-${QUALIFICATION_RUN_ID}-${QUALIFICATION_ATTEMPT}" \
  --dir candidate-artifact
ARCHIVE="candidate-artifact/rustshare-v${VERSION}-deployment-bundle.tar.gz"
(cd candidate-artifact && sha256sum --check --strict "$(basename "${ARCHIVE}").sha256")
gh attestation verify "${ARCHIVE}" --repo kubedoio/rustshare \
  --cert-identity 'https://github.com/kubedoio/rustshare/.github/workflows/release.yml@refs/heads/main'
~~~

The bundle manifest must match version, source commit/tree, qualification run
and attempt, and both digest-pinned images. Do not rebuild images or regenerate
the archive after acceptance.

## 3. Run installed and browser acceptance

Dispatch Candidate Qualification on the same source commit with the bundle's
version, tree, qualification run, and attempt:

~~~bash
gh workflow run candidate-qualification.yml --repo kubedoio/rustshare \
  --ref main \
  --field version="${VERSION}" \
  --field source_sha="${SOURCE_SHA}" \
  --field source_tree="${SOURCE_TREE}" \
  --field qualification_run_id="${QUALIFICATION_RUN_ID}" \
  --field qualification_attempt="${QUALIFICATION_ATTEMPT}"
~~~

The workflow downloads that exact bundle, validates its provenance and
identity, then runs installed smoke, restart persistence, group
authorization/revocation, backup, representative restore, and public-share
browser scenarios. The browser test uses the digest-pinned backend and a
synthetic isolated service stack. It retains scenario outcomes and image
identity only; it does not retain share URLs, passwords, cookies, browser
traces, or session tokens. It fails on image mismatch, skipped browser tests,
omitted restore evidence, incomplete results, or cleanup failure.

The workflow uploads `candidate-installed-<run-id>-<attempt>` with
`acceptance-evidence.json`, its SHA-256 file, sanitized scenario reports, and a
GitHub artifact attestation. Record the acceptance run ID/attempt. Do not
replace a failed run's evidence with results from another source or bundle.

## 4. Verify promotion evidence

The release evidence gate verifies acceptance and qualification producer runs,
workflow attestations, evidence and bundle checksums, source commit/tree,
version, backend and observer image digests, and every mandatory result.
Tag-driven publication fails without this evidence. After the tag exists, use
Release workflow dispatch with the exact tag ref and `acceptance_run_id`; the
publication reuses the accepted bundle archive.

~~~bash
ACCEPTANCE_RUN_ID=234567890
gh run download "${ACCEPTANCE_RUN_ID}" --repo kubedoio/rustshare \
  --name "candidate-installed-${ACCEPTANCE_RUN_ID}-1" --dir accepted-evidence
sha256sum --check accepted-evidence/acceptance-evidence.json.sha256
gh attestation verify accepted-evidence/acceptance-evidence.json \
  --repo kubedoio/rustshare \
  --cert-identity 'https://github.com/kubedoio/rustshare/.github/workflows/candidate-qualification.yml@refs/heads/main'
~~~

The workflow remains subject to independent human review and environment
approval. The engineering gate does not grant release approval or customer
deployment authorization.

## 5. Two-version upgrade and recovery

Supply a previously qualified deployment bundle and the accepted candidate
bundle explicitly. Alongside each archive, supply its `.sha256`,
`.qualification.json`, `.attestation.json`, and `.producer.env` files. The
qualification manifest binds version, source commit/tree, qualification run
and attempt, both image digests, and the archive SHA-256. The attestation JSON
must be the output of `gh attestation verify` for that archive, constrained to
`kubedoio/rustshare/.github/workflows/release.yml` on `refs/heads/main`; the
producer file records the attested Release run ID and attempt. The harness
checks those identities and the successful image qualification run before any
Docker image pull. Do not rebuild historical images or attempt an in-place
database downgrade.

Candidate qualification retains these files beside the bundle in the
`candidate-installed-<run>-<attempt>` artifact. For a published previous
release, download the deployment bundle and checksum from its release, then
produce the qualification manifest from its `RELEASE-MANIFEST.env` and verify
the archive with `gh attestation verify <archive> --repo kubedoio/rustshare
--signer-workflow kubedoio/rustshare/.github/workflows/release.yml --format
json`; record that successful attestation's run ID and attempt in
`.producer.env`. The two-version verifier accepts only the Release workflow on
protected `main` or the exact `v<version>` tag for the previous bundle.

~~~bash
scripts/run-two-version-upgrade-acceptance.sh \
  /secure/prior-qualified/rustshare-v<prior>-deployment-bundle.tar.gz \
  "${ARCHIVE}" /secure/evidence/two-version-upgrade
~~~

The isolated harness tests previous-version installation, synthetic data,
pre-upgrade backup verification, candidate upgrade and authorization,
fresh-volume recovery, previous-version reinstall, backup restore, and
representative-data verification. It removes its disposable Compose projects
on exit and fails if cleanup fails. If an authorized prior bundle is not
available, run fixture tests only and record live two-version execution as
**NOT_RUN**.

## 6. Failure diagnosis and cleanup

- **Protected-main checks:** inspect the exact workflow run and attempt for
  CI, Integration Tests, Pilot Release, Frontend CI, CodeQL, Vault Sync
  Compliance, and DCO Check. A missing, running, skipped, or failed required
  workflow blocks qualification.
- **Candidate bundle:** compare the archive checksum, attestation signer,
  source tree, run/attempt, and both image digests. Never substitute another
  run's bundle.
- **Installed/browser acceptance:** inspect retained sanitized evidence and
  bounded workflow summaries. Recheck the running container image digest and
  OCI labels. Browser traces and logs may contain secrets; do not upload them.
- **Restore:** inspect the preserved representative-state report, restore
  report, expected file hashes, and exact restore image identity. A missing or
  incomplete report is a failure.
- **Cleanup:** workflow jobs tear down synthetic projects and volumes. For a
  local interrupted run, use only its exact Compose project and matching
  bundle files. Never use `down -v` on production or shared projects.

Keep external QA issues #643 and #675, independent security review, owner
release approval, any required two-administrator rehearsal, and customer
deployment authorization as separate gates.
