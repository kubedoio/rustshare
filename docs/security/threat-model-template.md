# Threat model: <change or feature>

Keep this concise (about 15 minutes; roughly one page). Complete it for each safety-boundary change. Include it in the PR description or link this completed document. Do not put details of an unfixed exploitable issue in a public PR. Ask a maintainer for a verified private reporting route before sharing those details.

## 1. Change and affected boundaries

**Summary:** <what changes and why>

- [ ] Permissions and access control
- [ ] Workspace / tenant visibility
- [ ] File and object ownership / lifecycle
- [ ] Vault sync / conflict resolution
- [ ] Note identity, metadata / public sharing
- [ ] Indexing visibility / search
- [ ] Future RAG context boundaries
- [ ] Connectors / external imports
- [ ] Migrations / data compatibility
- [ ] Secret handling / tokens / credentials
- [ ] Other: <name>
- [ ] No safety boundary is affected (briefly explain): <why>

## 2. Data flow and trust boundaries

Name the actors, components and data stores involved. Show the data path and mark each trust boundary crossed (text or Mermaid is fine).

<flow / diagram>

## 3. Assets and access

| Asset or data | Who may access it (tenant / workspace / user / anonymous) |
| --- | --- |
| <asset> | <authorized scope> |

## 4. STRIDE per crossed trust boundary

Copy the six rows for each boundary. State the mitigation and the test that demonstrates it; write `not applicable` with a brief reason where appropriate.

**Boundary:** <source → destination>

| Threat | Threat scenario | Mitigation | Test |
| --- | --- | --- | --- |
| Spoofing | | | |
| Tampering | | | |
| Repudiation | | | |
| Information disclosure | | | |
| Denial of service | | | |
| Elevation of privilege | | | |

## 5. Failure and recovery

- **Errors / timeouts:** What happens? Confirm access is denied or the operation fails closed.
- **Migration / rollback:** What changes, and how is rollback or recovery handled? (State `none` if not applicable.)

## 6. Residual risk and follow-ups

<remaining risk, owner / follow-up, or `none identified`>

## 7. Disclosure

Do not include details of an unfixed exploitable issue in this public PR. Ask a maintainer for a verified private reporting route before sharing those details.
