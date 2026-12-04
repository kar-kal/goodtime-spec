# ADR-0074: Signed worker request and response identity

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0075 adds enrollment grants and revocation.

## Context

ADR-0073 authenticated workers with a shared `GTS_WORKER_TOKEN`. That proves
knowledge of a secret, not a principal identity, and it does not let the
authority verify which worker produced a response. Remote execution needs
asymmetric request authentication and response attribution.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Sign requests with an authority key and responses with a worker key | Principal attribution both ways; no shared secret on the wire | Key distribution and trust configuration | Chosen |
| Keep the shared token only | Simple | No worker identity or response attribution | Rejected |
| Per-worker signed lease plus request signatures | Stronger authorization | Larger lease-to-request binding design | Deferred |
| TLS client certificates | Transport identity | External PKI and transport stack | Deferred |

## Decision

1. Add optional authority signature fields to `WorkerRequest`:
   - `authority_public_key`
   - `signature`
2. Add optional worker signature fields to `WorkerResponse`:
   - `worker_public_key`
   - `signature`
3. Sign canonical JSON excluding the signature fields. The authority signs
   requests; the worker signs every response, including failures and cached
   responses.
4. `RemoteTestRunner`:
   - `with_authority_key` / `with_authority_key_pem` signs requests;
   - `with_worker_key` / `with_worker_key_pem` requires and verifies signed
     responses against an allowlist.
5. `gts-worker` reads:
   - `GTS_WORKER_AUTHORITY_KEY` (trusted authority SPKI) and verifies requests;
   - `GTS_WORKER_PRIVATE_KEY` (worker PKCS#8) and signs responses.
6. The worker removes all token/key environment variables before executing tests
   or commands, so children cannot inherit secrets.
7. CLI flags `--worker-authority-key` and `--worker-public-key` configure the
   client side. The worker keys remain worker-owned environment configuration.
8. The shared token remains supported as an additional check.

## Assumptions

- A1: Canonical JSON serialization is stable for the request/response structs.
- A2: The authority knows the allowed worker public keys out of band.
- A3: A worker private key is available through its environment or a wrapper.

## Consequences

- Positive: Requests prove authority identity and responses prove worker
  identity.
- Positive: Response signatures cover failures and cached replies.
- Positive: Secrets are not inherited by executed children.
- Negative: Worker key distribution, rotation, and revocation remain external.
- Negative: A worker key is still a bearer credential if leaked.
- Negative: Signatures add CPU and payload overhead.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A signed request and signed response succeed | Runtime integration test | `signed_worker_verifies_authority_and_response_keys` | PASS |
| V-2 | An untrusted authority is rejected | Runtime integration test | `signed_worker_rejects_an_untrusted_authority` | PASS |
| V-3 | An untrusted worker response key is rejected | Runtime integration test | `signed_worker_rejects_an_untrusted_response_key` | PASS |
| V-4 | Token, journal, retry, and cancellation paths still work | Runtime worker suite | 24 worker tests | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Per-worker authorization scopes or leases.
- Key rotation/revocation and trust distribution.
- Remote worker enrollment.
- Transport-level identity (mTLS) becomes available.

## Rollback

Remove signature fields and verification, the CLI key flags, and the worker key
environment handling; retain token authentication. No event or bundle migration
is required.
