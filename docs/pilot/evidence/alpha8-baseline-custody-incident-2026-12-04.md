# Alpha.8 baseline custody and incident evidence — 2026-12-04

This record preserves baseline evidence; it does not approve publication or qualify subsequent fixes.

## Retained candidate

Pilot Release [47314255757](https://github.com/kubedoio/rustshare/actions/runs/47314255757), attempt 1, completed successfully. Source: `e76b28ce7cdbe2843400d5b19e206c49ac349904`; tree: `9502c70859eab47fa8da9e16be3b32f0002ed8a1`.

Fresh authenticated download of all three artifacts succeeded. All three raw ZIP downloads were independently SHA-256 checked against these API-reported archive digests:

| Artifact ID | Content | API SHA-256 |
| --- | --- | --- |
| 15830804957 | Tested image | `0a979b91a310345fb2208e9fc083e00bfb56821fd804a7e31f3f9cf449e9fbd2` |
| 15832187829 | Pilot evidence | `582961c07b05d3271e7ff701bf17541f8864a560c9fbfb9cb096a0f8741aba7a` |
| 15832297939 | Attestation verification | `694ca5ec912894a3777670a037fff946e39a4be6918ae295ecf7576938a52b4e` |

All expire `2027-03-04T10:15:49Z` according to the current API. The downloaded backend archive independently hashes to `cb2272524a0832cfbad5de2b7ac5f7709d3fcf1c547a87d94de342c42ce5502d`, matching retained security evidence. Every content-addressed OCI blob was independently SHA-256 checked against its path. The archive index references root `sha256:05923129990d0b9f2c99d447653d678e19717b7dff90dcb15eeca8caec5aa292`; retained manifest is `sha256:e2fbde53cad6b6f3530a0b237c657f420d294a85eb609e6be0caa5fa0cab785f`, config `sha256:7ea02f9ce08db9d654e981ae3058fbfc0268f4d7652aa179ecf2272458a35bb6`.

Fresh cryptographic archive attestation verification passed using GitHub CLI 2.106.1 installed in a temporary task directory after verifying its published distribution checksum. Verification constrained repository `kubedoio/rustshare`, signer workflow `kubedoio/rustshare/.github/workflows/pilot-release.yml`, source digest `e76b28ce7cdbe2843400d5b19e206c49ac349904`, and rejected self-hosted runners (`--deny-self-hosted-runners`). JSON verification returned one attestation. The original CLI was left unchanged.

## Bundle and custody limits

The baseline Pilot does not retain a qualified observer image digest. Full Chat bundle qualification therefore remains separate. The later core-only bundle below explicitly excludes Chat and needs no observer placeholder.

Issue #621 records approved private S3 custody policy, with provisioning and access still pending. This environment has no AWS CLI. No S3 transfer, encryption-policy verification, or independent maintainer retrieval occurred. GitHub artifacts and local downloads do not establish the approved independent custody requirement.

## Independent technical assessment of #627

Issue #627 remains open. Its recorded anonymous-volume data loss is not recovered. Owner/workload, exact initiating command, and backup provenance remain unknown. The issue's journal path `/srv/data02/rustshare-docker-cleanup-incident-2026-12-01/dockerd-events.log` is unavailable in this execution environment; the previously reported journal checksum was not reverified.

The protected Compose configuration explicitly mounts named `postgres_data` at `/var/lib/postgresql/data`. The supported `elembra.sh down` path omits volume deletion; explicit `reset --yes` is destructive. PR #629 introduced preventive cleanup ownership checks. These facts support a qualification-tooling failure hypothesis, but do not prove which command caused the historical deletion, recovery, workload disposability, or installed recovery correctness.

No product persistence defect is established by the available incident evidence. Release relevance cannot be cleared solely from that absence: incident-owner workload identification, responsible-owner disposition and independent acceptance remain required. Historical recovery investigation can remain separate only after that disposition is recorded. Installed persistence, backup, restore and recovery acceptance must still be executed on the final candidate.

No shared Docker host was accessed or changed during this investigation.

## Installed baseline evidence — partial run 47345831343

[Candidate installation run 47345831343](https://github.com/kubedoio/rustshare/actions/runs/47345831343), attempt 1, **failed** at the previous-release upgrade step (GHCR access HTTP 403). It is not complete installed acceptance. Monitoring and administrator recovery were skipped in that run.

Its retained artifact `candidate-installed-47345831343-1`, ID `15845119744`, was freshly downloaded as raw ZIP and independently hashed to the API digest `144df8b18708dc24ce1e5a572b68c7d7897e728df218ef5da7372004b8deec24`. Downloaded records confirm the exact baseline source/root above was admitted through the runner-local TLS registry and installed without rebuilding. Supported installation, canonical journey, browser Note name/H1 independence, restart persistence, backup verification and independent restore completed successfully before the upgrade failure.

Actual Docker mount evidence places PostgreSQL in named volume `candidate-47345831343-1_postgres_data` at `/var/lib/postgresql/data`, RustFS objects in `candidate-47345831343-1_rustfs_data` at `/data`, and logs in `candidate-47345831343-1_rustfs_logs` at `/logs`. These are actual runner storage mounts, not a claim about a future operator host.

The isolated restore record identifies source `e76b28ce7cdbe2843400d5b19e206c49ac349904`, exact backend image ID/root `sha256:05923129990d0b9f2c99d447653d678e19717b7dff90dcb15eeca8caec5aa292`, restore start `2026-12-04T13:41:00Z`, finish `2026-12-04T13:41:44Z`, and `RESTORE_DRILL_STATUS=passed`. This is synthetic baseline recovery evidence; it does not recover the #627 workload or qualify pending runtime corrections.

## Installed baseline evidence — partial run 47346448077

[Run 47346448077](https://github.com/kubedoio/rustshare/actions/runs/47346448077), attempt 1, advanced through generated core bundle checksum/content verification, supported installation, browser, persistence, independent restore, upgrade/rollback and monitoring. It **failed** sole-administrator recovery because its synthetic Compose overlay was outside the supported recovery tool's trusted project directory. The safety check correctly refused that configuration; no recovery PASS is claimed.

Artifact `candidate-installed-47346448077-1`, ID `15847698901`, was downloaded as raw ZIP and independently matched API SHA-256 `1928a138577055828ae8c89a5b66296490d96dfb45be694dab088454d69ebef5`. Downloaded upgrade evidence records alpha.7 source `fd6cfba71f1cd3c07ec4729b6a9521bd821a4c67`, immutable image `sha256:42ba8f0c8efad65aabe655ae29e296999ac93c54ae7e7823b641b333b97f2059`, migration `20261107150002`, upgrading to this baseline's exact root and migration `20261124100000`. Rollback restored the pre-upgrade backup into fresh volumes with the exact alpha.7 image, rather than downgrading the migrated database. The shared backup checksum manifest is `fb7abf5b96e2cf52595a796092d2442886e69577be6369f2fda8d0f7193a4700`.

`installed-monitoring.env` records `MONITORING_SCRAPE=passed`, `ACTIONABLE_ALERT_DELIVERY=passed`, and `MONITORING_OUTAGE_RECOVERY=passed`. This is runner-local synthetic outage notification evidence with a disposable receiver; an operator must still configure the actual deployment's recipient. It does not imply external notifications are configured on an existing host. These baseline results remain separate from final corrected-source qualification and #627 historical recovery.

## Successful installed baseline and exact core bundle — run 47349135142

[Run 47349135142](https://github.com/kubedoio/rustshare/actions/runs/47349135142), attempt 1, **succeeded**, including supported core bundle installation, authentication/tenant isolation and Files/Notes/sharing canonical journey, browser title/H1 independence, actual volume placement, restart persistence, backup and independent restore, alpha.7 upgrade and backup-based rollback, monitoring scrape, actionable outage webhook delivery and readiness recovery, and supported sole-administrator recovery. The recovery record confirms the new credential works and the old password is rejected. This is successful acceptance of the exact **baseline runtime**, not qualification of subsequent account lifecycle changes.

| Retained artifact | ID | Independently verified raw ZIP SHA-256 |
| --- | --- | --- |
| `candidate-installed-47349135142-1` | 15849752301 | `cc176f0f080ac41a141761778ce30f9bc49e2e81491837904be35694750ceee9` |
| `candidate-deployment-bundle-47349135142-1` | 15849607525 | `7cc877e8194de33a1c8b1a0432a17e310fab1f00568cb96806138ca3bb4b8b47` |

The retained deployment archive SHA-256 is `ea57edc6233e172439925da5d780d7bcd08d35c39f08a061a087ad5c18586b1a`; its external checksum and all **145 internal file checksums** were freshly verified after download. Its manifest records runtime source `e76b28ce7cdbe2843400d5b19e206c49ac349904`, deployment tooling commit `83a749236ec1587d0fdf69c2ee69f6581e11d8e2` (tested PR merge ref), `ELEMBRA_CORE_ONLY=true`, and the exact qualified root `sha256:05923129990d0b9f2c99d447653d678e19717b7dff90dcb15eeca8caec5aa292` under runner-local `localhost:5443/rustshare/backend`. No observer image is included. This private ephemeral registry reference is qualification evidence, not a publicly installable distribution URL.

Downloaded webhook evidence contains a real `firing` `ElembraBackendDown` alert, severity `critical`, with instructions to check container state and backend logs. Production recipient configuration remains an operator responsibility. Neither synthetic administrator recovery nor the independent restore recovers #627 historical data. Final corrected protected-source qualification, independent custody and owner approvals remain distinct outstanding gates.
