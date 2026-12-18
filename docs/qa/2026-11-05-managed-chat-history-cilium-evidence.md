# Managed Chat history Cilium evidence index

- Issue: [#458](https://github.com/kubedoio/rustshare/issues/458)
- Runner: [PR #461](https://github.com/kubedoio/rustshare/pull/461)
- Managed-history changes: [PR #463](https://github.com/kubedoio/rustshare/pull/463)

## Qualifying execution

- **Result:** [Cilium workflow run 42056855474](https://github.com/kubedoio/rustshare/actions/runs/42056855474) passed all six selected tests on an ephemeral `ubuntu-24.04` runner.
- **RustShare source:** `f12ff3d4e659813fdcb6ad6e9ec3c6b864367ab9`; PR #463 head `5f49c09bc6bab622873f80f2a586f48a10a32112`.
- **Buzz source/tree:** `eafd77e9f6e96052476bdd88be732c046fdb7ab3` / `04e3a40545bd3b23510ec32b4c8cccee2acef7c5`.
- **Buzz image:** `sha256:122be4ab0282b9610b4924dc730eefab056b9446b904db5d855762272b6952e8`.
- **Historical artifact record:** `managed-chat-history-cilium-42056855474-1`; the issue record reports 53 manifest entries verified. `SHA256SUMS` SHA-256: `1dd8017162ca8786116618080fd678ad387ac9f51079a3c1ad1b6425b2bc0091`.

The [issue evidence matrix](https://github.com/kubedoio/rustshare/issues/458#issuecomment-6663048519) records the test-level details. Its corrections confirm mapping-generation fencing as PASS: the member transport test changes the signed mapping from generation 5 to 6 and verifies the existing session is fenced ([correction](https://github.com/kubedoio/rustshare/issues/458#issuecomment-6671483766)).

## Recorded coverage

| Requirement                                    | Recorded result | Evidence summary                                                                                    |
| ---------------------------------------------- | --------------- | --------------------------------------------------------------------------------------------------- |
| Authorized NIP-29 history                      | PASS            | Exact event ID and author were checked in the managed-history read.                                 |
| Wrong identity and private/cross-tenant denial | PASS            | Denied history paths emitted zero unauthorized `EVENT` frames.                                      |
| Active-session mapping-generation change       | PASS            | Generation 5 to 6 change fenced the existing session.                                               |
| Revocation                                     | PASS            | Reconnect after revocation was rejected; event count remained zero.                                 |
| PostgreSQL and KMS failures                    | PASS            | History reads failed closed during database outage; KMS failure and audit-reason assertions passed. |
| Cilium egress isolation and cleanup            | PASS            | The disposable run recorded isolation and successful cleanup.                                       |

## Acceptance status and limits

This index records **execution PASS** and the integrity status reported in the issue; it does not independently re-verify the artifact. As of 2026-12-17, the Actions run lists no retained artifact, so the historical artifact name and checksum above are not a claim that the artifact can still be downloaded. GitHub issue #458 was closed as completed on 2026-12-17, while the latest comment, dated 2026-11-06, records independent acceptance as **PENDING**. The closure does not provide an independent ACCEPT verdict. The [maintainer disposition](https://github.com/kubedoio/rustshare/issues/458#issuecomment-6683015635) permits WebUI completion and a controlled client-side pilot; it explicitly does not constitute an ACCEPT verdict. PR #463 approval is code review, not issue-level acceptance. Keep managed history disabled until the acceptance record is reconciled and the required independent decision is recorded ([latest recorded status](https://github.com/kubedoio/rustshare/issues/458#issuecomment-6687050924)).

Prior failed workflow runs remain in Actions history; this index identifies the qualifying passing run and does not erase those failures. No private upstream vulnerability reproduction is included.
