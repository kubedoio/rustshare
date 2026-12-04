# Alpha.8 independent security decision package — preparation

This package is prepared for independent review. It is not a security GO, governance consensus, final release qualification, publication authorization or FWS deployment approval. Corrective PRs are still under review; the final protected source and artifact are not frozen. The baseline below must not be relabeled as containing those corrections.

## Exact baseline and verified evidence

| Field | Baseline |
| --- | --- |
| Protected source | `e76b28ce7cdbe2843400d5b19e206c49ac349904` |
| Tree | `9502c70859eab47fa8da9e16be3b32f0002ed8a1` |
| Successful nonpublishing Pilot | [47314255757](https://github.com/kubedoio/rustshare/actions/runs/47314255757), attempt 1 |
| Qualified OCI root | `sha256:05923129990d0b9f2c99d447653d678e19717b7dff90dcb15eeca8caec5aa292` |
| Archive SHA-256 | `cb2272524a0832cfbad5de2b7ac5f7709d3fcf1c547a87d94de342c42ce5502d` |

[Custody and incident evidence](alpha8-baseline-custody-incident-2026-12-04.md) records immutable artifact IDs, three independently verified ZIP digests, every OCI blob verification and fresh archive provenance verification constrained to repository, signer workflow, source digest and hosted runners. Artifact expiry is 2027-03-04, not indefinite custody.

Retained `trivy-all-severities.json` contains **5 Medium and 9 Low** findings, with no High or Critical findings. The retained frontend production audit contains **4 Low**, zero Moderate/High/Critical findings. These counts were recomputed from the downloaded reports. Retained Trivy 0.67.2 security evidence records vulnerability DB timestamp `2026-12-04 07:08:40.772872489 +0000 UTC`, zero secret findings, and a passing High/Critical policy. Cargo Deny is recorded as passed. This is baseline evidence, not a fresh scan of pending corrective source.

Repository-level Dependabot and CodeQL inventories described in #611 are separate from exact runtime findings. Their candidate applicability requires independent disposition; runtime scan success does not dismiss repository alerts.

## Pending corrective scope and finalization

Account lifecycle correction is being reviewed separately: retained dependencies cause a documented HTTP 409 instead of unsafe cascades or a foreign-key HTTP 500. Unreferenced accounts remain deletable. Existing disablement revokes access and preserves history. The correction must receive required review, checks and protected merge before its behavior is claimed for a final image.

Candidate distribution and installed acceptance tooling is under review. Verified archive admission must preserve the tested root digest in a private TLS staging registry and verify provenance, archive and registry identities without rebuilding the qualified image. Core-only installation explicitly omits Chat; it cannot establish Chat acceptance. Actual installed acceptance evidence must identify the exact tested source and digest.

After corrective protected merges, freeze the final source/tree, complete a successful nonpublishing Pilot, retain its immutable artifacts, and attach the applicable installed acceptance and bundle checksums. Reuse earlier evidence only where unchanged components and artifact identity justify it. A change to runtime source requires the new qualified runtime identity; no approval should silently transfer from this baseline.

## Decision record to complete independently

| Decision | Required evidence or disposition | Current status |
| --- | --- | --- |
| Security owner, #611 | Candidate-specific GO/NO-GO and conditions covering auth, tenant isolation, metrics privacy/exposure, residual dependencies and retention limitations | Pending final candidate and independent decision |
| Maintainers, #621 | Recorded consensus on bounded Early Access mandatory gates and deferred enterprise qualification | No consensus inferred |
| Incident owner and independent reviewer, #627 | Identify workload/ownership and explicitly accept release relevance; distinguish historical recovery investigation from supported installation/recovery defects | Open; no recovery or disposability claim |
| Artifact custodian and second maintainer | Provision/access approved private S3/KMS destination, verify policy, upload and independently retrieve/check every checksum | Policy approved; execution and verification pending |
| Publication authority | Explicit authorization identifying final source, image and release bundle | Not recorded by this package |

The supported-path facts underlying the technical incident assessment are in the linked custody record. Named PostgreSQL volumes and nondestructive normal shutdown support a tooling-failure hypothesis. Preventive PR #629 is not recovery proof and cannot independently clear incident release relevance.

## Bounded Early Access conditions and known limitations

The supported target is controlled access on operator-managed servers with HTTPS, secure cookies, protected secrets, tenant isolation, persistent storage, verified backup/independent restore, safe upgrade/recovery, and basic monitoring with actionable notification delivery. Synthetic runner-local HTTP qualification does not approve public HTTP deployment or real-user onboarding.

Disablement retains account identity, Files, Notes and historical actor attribution. It is reversible and is not personal-data erasure. No comprehensive individual erasure workflow, retention timer, backup erasure or anonymization is claimed. Independent terms/privacy disposition must address users whose terms require erasure before onboarding them.

No enterprise HA, enterprise SLA, advanced disaster recovery, extended capacity qualification, H4 migration or additional connector capability is implied. Core-only acceptance excludes Chat. Extended H5.3 work remains tracked without marking incomplete tests passed. FWS deployment and real-user onboarding remain separately authorized activities.

Successful baseline installed acceptance and exact core bundle verification are now recorded in the linked custody evidence for run 47349135142: runtime source e76b28ce, tested tooling merge ref 83a74923, all mandatory installed core journeys including administrator recovery passed, and the downloaded bundle external checksum plus all 145 internal checksums passed. This establishes that baseline with that tooling only. Final corrected-source acceptance and approved independent custody must still be attached before final release approval; no approval silently transfers to a later runtime. A queued workflow or a prepared test is not a PASS.
