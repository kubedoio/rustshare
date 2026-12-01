# H5.3 synthetic performance harness

`scripts/h53_performance.py` runs a bounded synthetic Files and Notes workload against a disposable RustShare deployment. It records measurements; it does not define pass thresholds or make capacity claims.

## Safety gates

Set `H53_DISPOSABLE_ENVIRONMENT=true` only after confirming the target is an isolated disposable environment. Also pass each exact approved target hostname with `--approved-host` (or comma-separated via `H53_APPROVED_TARGET_HOSTS`). If Prometheus sampling is enabled, its host must also be on this list. Remote targets must use HTTPS on port 443; HTTP is allowed only for explicitly approved loopback hosts. User-info, non-root paths, query strings, fragments, and unapproved hosts are rejected. The allowlist is an operator assertion, not a way to discover or provision a safe host.

Supply a JSON credential file with exactly the profile's number of pre-provisioned synthetic users. The file must be mode `0600`; addresses must use the `h53-perf-*` local-part and `.test` domain. Do not reuse real credentials or data. The harness limits mutation cleanup to resources whose owner is the authenticated synthetic user and whose name/title starts with this run's unique prefix. It never cleans up other resources.

The target host must exactly match a caller-approved entry. Non-loopback targets require HTTPS on port 443. The exact candidate source SHA, image digest, workflow run ID and attempt are mandatory in the output metadata. The harness does not build or load images.

Example (only on an approved disposable deployment):

```sh
H53_DISPOSABLE_ENVIRONMENT=true \
H53_CANDIDATE_SHA=<40-hex-source-sha> \
H53_IMAGE_DIGEST=sha256:<64-hex-image-digest> \
H53_CANDIDATE_RUN_ID=<workflow-run-id> \
H53_CANDIDATE_ATTEMPT=1 \
H53_TEST_TOPOLOGY='recorded disposable topology' \
python3 scripts/h53_performance.py \
  --target https://disposable.example.test \
  --approved-host disposable.example.test \
  --users-file /secure/path/synthetic-users.json \
  --profile A --warmup-seconds 10 --duration-seconds 60
```

Profiles A/B/C provision 15/50/100 accounts and activate 5/15/30 concurrent workers. Resource envelopes (4 vCPU/16 GiB, 8 vCPU/32 GiB, 16 vCPU/64 GiB) are proposed test profiles, not requirements or guarantees. Start with A. Output is one JSON record suitable for retention as test evidence. Host CPU/RAM samples describe the load-generator host, not the application host. If `H53_PROMETHEUS_URL` is configured, selected backend and Prometheus metrics are sampled before and after the workload; an optional bearer token is supplied through `H53_PROMETHEUS_TOKEN` and is never printed.

## Workload scope and limits

The harness measures login/logout, Files and Notes listing, note create/read/update/delete, and file upload/download/delete. Session renewal is not measured because no supported refresh endpoint was identified. Calendar, Meetings, Chat, organization administration, PostgreSQL storage, RustFS capacity, target-host resource consumption, and memory/indexing processing latency are not measured by this initial harness. Add these only after their supported APIs and cleanup semantics are independently established. A completed measurement run is not operational acceptance; review errors, cleanup status, environment identity, coverage, and owner-approved targets separately.

Run fixture tests without Docker or external services:

```sh
python3 -m unittest scripts.test_h53_performance -v
```
