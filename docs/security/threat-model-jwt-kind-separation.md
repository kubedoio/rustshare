# Threat model: JWT token-kind separation

## 1. Change and affected boundaries

**Summary:** User access and public-share session JWTs use distinct claim types, audiences, `typ` values, HKDF-derived keys and verification paths. A persisted deadline limits acceptance of pre-kind user tokens.

- [ ] Permissions and access control
- [x] Workspace / tenant visibility
- [ ] File and object ownership / lifecycle
- [x] Note identity, metadata / public sharing
- [ ] Indexing visibility / search
- [ ] Future RAG context boundaries
- [ ] Connectors / external imports
- [x] Migrations / data compatibility
- [x] Secret handling / tokens / credentials

## 2. Data flow and trust boundaries

An API caller presents a bearer JWT to the server. The server selects a local verifier using the JOSE kind and key ID, checks the signature and the complete registered-claim policy, then the route performs its existing principal or share authorization checks. New JWTs are signed by the server with per-kind, per-key-ID HKDF-SHA256 keys. On the first successful server initialization after migrations, PostgreSQL stores the deployment timestamp and derived legacy cutoff; token contents and signing keys are not stored there.

## 3. Assets and access

| Asset or data | Who may access it |
| --- | --- |
| User JWT | Its holder may present it; the server validates it and still checks the current principal. |
| Share-session JWT | Its holder may present it to public-share routes; the server validates kind and current share state. |
| JWT root secret and derived keys | Server process only; never logged. |
| Legacy cutoff timestamp | Deployment database and server operators. |

## 4. STRIDE per crossed trust boundary

**Boundary:** HTTP caller → server JWT verifier

| Threat | Threat scenario | Mitigation | Test |
| --- | --- | --- | --- |
| Spoofing | A token of one kind is presented as another. | Per-kind key, `typ`, audience and signed `token_kind`; typed verification. | `user_access_token_rejected_by_share_validator`, `share_token_rejected_by_user_validator`; endpoint regression. |
| Tampering | Header algorithm, claims, or key ID is changed. | HS256 is pinned; signature, issuer, audience, required claims, key ID and lifetime are checked. | `none_hs512_and_rs256_rejected_for_every_kind`; mandatory-claim and rotation tests. |
| Repudiation | A legacy token is accepted without operational evidence. | Value-free `jwt_legacy_user_acceptances_total` counter. | `legacy_user_tokens_require_an_open_window_and_full_validation`. |
| Information disclosure | Detailed validation errors reveal token contents. | Client errors remain generic; legacy metric has no labels and no token content. | Invalid-token route tests assert 401; no token is logged. |
| Denial of service | Malformed tokens trigger repeated key retries or expensive verification. | One key is selected from the local key ring; no signature-failure retry. | Wrong-kind and unknown-key rejection tests. |
| Elevation of privilege | Share credentials authorize user routes or vice versa. | Separate sealed claim types, keys, audiences and route-specific verifiers. | Both directions in `wrong_jwt_kinds_are_rejected_by_both_http_endpoint_families`. |

**Boundary:** Server configuration → JWT manager and PostgreSQL cutoff record

| Threat | Threat scenario | Mitigation | Test |
| --- | --- | --- | --- |
| Spoofing | Invalid key IDs or cutoff configuration is supplied. | Manager validates IDs and cutoff; config validates RFC3339 override. | Auth constructor validation tests; config unit test. |
| Tampering | A restart or TTL edit shifts the default legacy deadline. | Use `LEAST` to persist the earliest stored, deployment-based or operator-supplied deadline in the existing singleton row. | Cutoff persistence integration test. |
| Repudiation | Operator cannot identify whether legacy acceptance remains open. | Fixed cutoff is documented; value-free counter records accepted legacy tokens. | Legacy window auth tests. |
| Information disclosure | Key material leaks through configuration errors. | Errors name settings only; root and derived keys are not logged. | Secret-value-free startup validation. |
| Denial of service | Missing cutoff state or malformed override prevents startup. | Startup fails closed on DB/parse errors; explicit override is bounded by the manager. | Config and manager validation tests. |
| Elevation of privilege | Rollback re-enables compatibility without clear token semantics. | Prior binaries cannot verify new-format tokens; rollback requires fresh sign-in/share sessions. | Documented rollback behavior. |

## 5. Failure and recovery

- **Errors / timeouts:** Invalid or cross-kind tokens return generic unauthorized responses. Missing migration state or invalid configuration prevents startup.
- **Migration / rollback:** The migration adds first-deployment and cutoff columns to the existing `security_config` singleton row. Keep those values through the legacy window. Rollback to a pre-change server invalidates tokens issued by this version; users sign in again or reopen shares. SQLx rejects migration versions unknown to an older binary, so preserve the added schema and start the older binary with `RUSTSHARE_RUN_MIGRATIONS=false` only after confirming its code is compatible with that schema. Do not remove the columns while running this version.

## 6. Residual risk and follow-ups

HS256 remains appropriate while the server is the only verifier. Re-evaluate EdDSA if a verifier outside the server is introduced. Human security-owner approval remains required.
