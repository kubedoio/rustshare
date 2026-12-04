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

The baseline Pilot does not retain a qualified observer image digest. The release workflow builds an observer candidate and passes its digest to deployment bundle generation. A complete candidate-specific bundle cannot be asserted without that immutable observer identity and applicable verification. No placeholder digest is release evidence.

Issue #621 records approved private S3 custody policy, with provisioning and access still pending. This environment has no AWS CLI. No S3 transfer, encryption-policy verification, or independent maintainer retrieval occurred. GitHub artifacts and local downloads do not establish the approved independent custody requirement.

## Independent technical assessment of #627

Issue #627 remains open. Its recorded anonymous-volume data loss is not recovered. Owner/workload, exact initiating command, and backup provenance remain unknown. The issue's journal path `/srv/data02/rustshare-docker-cleanup-incident-2026-12-01/dockerd-events.log` is unavailable in this execution environment; the previously reported journal checksum was not reverified.

The protected Compose configuration explicitly mounts named `postgres_data` at `/var/lib/postgresql/data`. The supported `elembra.sh down` path omits volume deletion; explicit `reset --yes` is destructive. PR #629 introduced preventive cleanup ownership checks. These facts support a qualification-tooling failure hypothesis, but do not prove which command caused the historical deletion, recovery, workload disposability, or installed recovery correctness.

No product persistence defect is established by the available incident evidence. Release relevance cannot be cleared solely from that absence: incident-owner workload identification, responsible-owner disposition and independent acceptance remain required. Historical recovery investigation can remain separate only after that disposition is recorded. Installed persistence, backup, restore and recovery acceptance must still be executed on the final candidate.

No shared Docker host was accessed or changed during this investigation.
