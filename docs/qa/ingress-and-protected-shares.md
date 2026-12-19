# QA evidence for proxy lockout and protected shares

Use this worksheet on the approved QA deployment with disposable accounts,
files and folders. Run the two checks independently. A passing CI job or a
local browser run leaves the corresponding QA result pending.

Record the UTC window, deployed commit, running image digest, environment
alias, browser version, time zone and operator. Use a separate record for
each deployment. Mark each row **pass**, **fail** or **not run**, with the
observed result and a reason for any missing evidence.

Keep actual proxy addresses, CIDRs and topology in the restricted operator
record. In the issue, use aliases for hops and clients. Omit credentials,
cookies, share URLs, passwords, bearer tokens, raw headers, request logs,
HAR files and screenshots with address bars. Check error logs as well as
access logs for sensitive paths before collecting diagnostics.

## [#643](https://github.com/kubedoio/rustshare/issues/643) — ingress lockout

Use the public QA hostname and two distinct synthetic client networks.
Confirm distinct addresses as seen at the edge. A pair of browser profiles
behind one NAT cannot demonstrate independent client attribution.

Have the operator confirm clean failure counters for both clients and the
untrusted peer. Record the effective login protection setting, attempt
threshold, block duration and ingress limits. Use the approved threshold.
The example below uses the default of five. If protection is disabled or
an upstream limit masks the result, record the affected row as **not run**
and explain why. Leave the live settings unchanged.

| Check | Expected evidence | Observed result |
| --- | --- | --- |
| Proxy trust | Record the actual hops and effective `RUSTSHARE_TRUSTED_PROXY_CIDRS`. Only actual proxy hops are trusted. The public edge discards client-supplied forwarding headers and builds the chain from the observed client address. | |
| Client A | Invalid logins up to the configured threshold return 401. The application records the failures and blocks A. The next request returns 429 (by default, five failures then a 429 on attempt six). Confirm the application block separately from edge or global rate limiting. | |
| Client B | While A is blocked, one invalid login from B returns 401. B has its own failure count and does not inherit A's block. | |
| Untrusted peer | On an approved isolated path, the same forwarded address presented by an untrusted peer is ignored. The attempt belongs to the peer and A's counter is unchanged. If this path is unavailable, record the missing evidence. Never expose the backend for this check. | |

Stop if real users could share a lockout bucket.

See the [proxy configuration](../configuration.md#server) and the
[router regression](../../backend/server/tests/admin_user_read_auth.rs)
`login_lockout_engages_via_trusted_proxy_forwarded_client_ip`.

## [#675](https://github.com/kubedoio/rustshare/issues/675) — protected links

Create synthetic shares from the owner UI. Open each in a fresh signed-out
browser context. Use an exact password with intentional surrounding spaces.
Record only status codes, visibility and times. The default share-session
quota is five requests per minute per IP, including the initial automatic
attempt. Space out cases so a 429 cannot be mistaken for an access decision.

| Check | Expected evidence | Observed result |
| --- | --- | --- |
| File, no expiry | Prompt before metadata or download. A wrong password fails. The exact password reveals the file and allows download. Refresh reuses the session. | |
| Folder, no expiry | Prompt before name or contents. A wrong password fails. The exact password reveals the folder and its synthetic contents. Refresh reuses the session. | |
| Future expiry | Select a local time a few hours ahead. Record the local value with UTC offset, API `expires_at` and the owner and recipient displays. The instants match and the UI describes a future expiry. Access works before expiry. | |
| Elapsed expiry | After the recorded instant, reload the existing session and open a fresh context. Both deny access to metadata and content. Record the time of each observation. | |
| Revocation | Revoke a separate still-valid share. Verify the existing session and a fresh context both lose access to metadata and content. | |

An anonymous metadata lookup for a protected share can return 404 by design.
The browser should request a session first and prompt on 401. Check that
metadata appears only with a valid session. See the
[public share page](../../frontend/src/routes/share/%5Btoken%5D/+page.svelte)
and [session handlers](../../backend/server/src/handlers/public_shares.rs).

Revoke remaining synthetic links and remove test data through the approved
QA procedures. Record cleanup and any outstanding work. Attach only the
sanitized results to the relevant issue for operator review.
