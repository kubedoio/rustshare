# GitHub Actions Workflows

This directory contains the CI/CD workflows for RustShare.

## Workflows

| Workflow | File | Trigger | Purpose |
|----------|------|---------|---------|
| CI | `ci.yml` | PR/merge queue/push to `main`; manual dispatch | Format, clippy, Cargo Deny, and compose checks, plus the OpenAPI Contract freshness gate on every PR; tests, release build, SQLx prepare, and coverage on merge-queue candidates, push, and manual dispatch |
| Frontend CI | `frontend-ci.yml` | PR/merge queue/push to `main` | Typecheck, lint, tests, production build |
| Integration Tests | `integration-tests.yml` | PR/merge queue/push to `main`; manual dispatch | End-to-end tests with PostgreSQL + RustFS, Buzz live conformance, and chat product acceptance |
| DCO | `dco.yml` | PR/merge queue/push to `main` | Requires a `Signed-off-by:` trailer; permits one author-matched attestation only for historical commit `c97a778fce6eea8687f817514bc36ba63b8d8d30`; tests merge-commit/rebase handling |
| Vault Sync Compliance | `vault-sync-compliance.yml` | PR/merge queue/push to `main` and `support-third-party-vault-v1` | Terminology/trademark scan, retired-Module doc guard, and Obsidian plugin disclaimers, unit tests, and build |
| Dependencies | `dependencies.yml` | Weekly + frontend package changes | Outdated npm dependency report, npm security audit (Rust advisories covered by `cargo deny` in `ci.yml`) |
| CodeQL | `codeql.yml` | PR/push to `main`; weekly; manual dispatch (no merge queue: not a required check) | Static security analysis of the Rust workspace and frontend TypeScript (beta readiness item S-1) |
| Pilot Release | `pilot-release.yml` | Push to `main`; manual dispatch | Build and validate pilot backend image |
| Release | `release.yml` | Tags / workflow dispatch | Build, sign, and publish release artifacts |
| Alpha.8 Release | `publish-alpha8-release.yml` | Manual dispatch on protected `main` | Publish the approved core-only candidate by digest, attach the exact installed bundle and provenance, and do not rebuild the image |
| Release Tag Validation | `release-tag-validation.yml` | PRs touching release workflow/scripts | Validate release tags before publication |

To run the expensive CI or integration workers for a PR, open the workflow in
Actions, choose **Run workflow**, and select the PR's head branch. These workers
also run automatically after changes reach `main`.

## Secrets

See [`docs/CI_SECRETS.md`](../../docs/CI_SECRETS.md) for the full list of
repository secrets, per-run generated credentials, and rotation guidance.

## Local validation

Install [`actionlint`](https://github.com/rhysd/actionlint) to validate workflow
syntax locally:

```bash
actionlint .github/workflows/*.yml
```

Secret scanning is handled by GitHub Advanced Security and repository-level settings.
