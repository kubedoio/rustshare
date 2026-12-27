# Example threat model: authenticated Buzz event ingestion

This example describes the shipped inbound event-ingestion path and its existing controls. It is illustrative, not a statement that every feature uses the same design.

## 1. Change and affected boundaries

**Summary:** Accept signed Buzz events and publish the first observation as a durable integration event.

- [x] Connectors / external imports
- [x] Secret handling / tokens / credentials
- [ ] Permissions and access control
- [ ] Workspace / tenant visibility
- [ ] File and object ownership / lifecycle
- [ ] Vault sync / conflict resolution
- [ ] Note identity, metadata / public sharing
- [ ] Indexing visibility / search
- [ ] Future RAG context boundaries
- [ ] Migrations / data compatibility

## 2. Data flow and trust boundaries

Buzz sends an HTTP request with an HMAC signature → server bounds and verifies the raw body → validates the event and maps its identity to a workspace → one transaction records the observation and publishes the first durable event through the outbox.

Trust boundary: external Buzz service → RustShare HTTP ingestion endpoint. The signing secret stays in server configuration; Buzz remains authoritative for its messages, channels and membership.

## 3. Assets and access

| Asset or data | Who may access it |
| --- | --- |
| Signing secret | RustShare server configuration; not returned to callers |
| Submitted event and chat context | Authenticated ingestion path; stored observation and resulting event are scoped to the mapped workspace |

## 4. STRIDE per crossed trust boundary

**Boundary:** External Buzz service → RustShare ingestion endpoint

| Threat | Threat scenario | Mitigation | Test |
| --- | --- | --- | --- |
| Spoofing | An unauthenticated sender submits an event | Verify HMAC before parsing or writing; reject invalid signatures | `backend/crates/crypto/src/webhook_signature.rs::test_invalid_signature_format`; `backend/crates/crypto/src/webhook_signature.rs::test_verify_fails_with_wrong_payload` |
| Tampering | Request or signed event is altered | Verify HMAC over raw bytes and verify the signed event | `backend/crates/crypto/src/webhook_signature.rs::test_verify_fails_with_wrong_payload`; `backend/server/src/buzz_observation.rs::tampered_event_fails_verification` |
| Repudiation | A valid sender denies submitting an event | Not applicable: this shared-secret integration authenticates the sender but does not claim cryptographic non-repudiation | Not applicable; no such guarantee is made |
| Information disclosure | Caller attempts to read another workspace’s data through ingestion | Not applicable to this write-only endpoint; it does not return stored workspace data | Not applicable: this endpoint has no read operation |
| Denial of service | Oversized request consumes unbounded resources | Enforce a one-megabyte request-body limit before ingestion | `backend/server/src/buzz_observation.rs::oversized_payload_is_rejected_before_hmac_or_database_access`; `backend/server/src/routes.rs::webhook_body_limit_tests::oversized_buzz_body_is_rejected_before_missing_signature_response` |
| Elevation of privilege | A signed event contains invalid context or identity references | Verify the event signature and reject malformed context/event identity combinations | `backend/server/src/buzz_observation.rs::context_validation_rejects_invalid_fields`; `backend/server/src/buzz_observation.rs::context_validation_enforces_event_identity_rules`; `backend/server/src/buzz_observation.rs::tampered_event_fails_verification` |

## 5. Failure and recovery

- **Errors / timeouts:** Missing or invalid signatures and invalid payloads are rejected. Persistence uses a transaction; failures do not report success.
- **Migration / rollback:** None for this ingestion path.

## 6. Residual risk and follow-ups

Protect and rotate the configured signing secret through the deployment’s secret-management process. The ingestion code checks signature timestamps, but no focused age-boundary regression test was identified; add coverage before treating freshness or replay rejection as a verified control.

## 7. Disclosure

Do not include details of an unfixed exploitable issue in this public PR. Ask a maintainer for a verified private reporting route before sharing those details.
