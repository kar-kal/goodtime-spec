# ADR-0075: Worker enrollment grants and revocation

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0076 adds action scopes and live revocation.

## Context

Signed worker responses let the authority verify a worker key, but the allowed
keys were supplied directly to `RemoteTestRunner`. There was no auditable
enrollment, expiry, or revocation, and key rotation required editing runtime
configuration. Worker trust needs a lifecycle owned by the authority.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Issue signed worker grants, record enrollment/revocation events, and derive the allowlist from active grants | Auditable lifecycle; expiry; rotation by revoke+enroll | Runner snapshot can lag a revocation | Chosen |
| Keep static `--worker-public-key` only | Simple | No lifecycle or audit | Rejected |
| Per-request worker authorization token | Fine-grained | Larger request/authorization protocol | Deferred |
| External PKI / mTLS | Strong transport identity | External dependency | Deferred |

## Decision

1. Add `WorkerGrant` to `gts-identity`:
   - grant id, principal, worker public key, issue/expiry, issuer key, signature.
2. Add `EventBody::WorkerEnrolled { grant }` and
   `EventBody::WorkerRevoked { grant_id, reason }`.
3. `App::enroll_worker` is restricted to Meta/Operator, signs a grant with the
   local authority key, and appends the enrollment event.
4. `App::revoke_worker` appends a revocation; repeated same-reason revocation is
   idempotent; a different reason fails closed.
5. `App::worker_grants` replays enrollment/revocation events and returns active
   grants after verifying each grant signature.
6. `RemoteTestRunner::with_worker_grant` verifies the grant, checks expiry, and
   adds the worker key to the response allowlist.
7. CLI:
   - `gts worker enroll ... --out grant.json`
   - `gts worker revoke --grant grant.json --reason ...`
   - `--worker-command` loads active grants from the application.
8. Rotation is revoke-old + enroll-new. The runner builds its allowlist at
   startup; a revocation during a running process is enforced on the next runner
   construction.

## Assumptions

- A1: Worker grants are authority-wide, not run-scoped.
- A2: The runner loads grants when the runtime starts.
- A3: Worker private keys remain worker-owned environment configuration.

## Consequences

- Positive: Worker trust has an auditable enrollment/revocation history.
- Positive: Expired grants are ignored by the runner builder.
- Positive: Key rotation no longer requires editing runtime key flags.
- Negative: A running runner keeps its startup allowlist.
- Negative: Grants are not run-scoped and have no per-action scopes.
- Negative: Revocation does not terminate an already running worker.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Worker grants bind principal, key, and expiry | Identity unit test | `worker_grant_binds_principal_key_and_expiry` | PASS |
| V-2 | Enrollment and revocation update active grants | Kernel integration test | `worker_grants_are_enrolled_and_revoked` | PASS |
| V-3 | A runner accepts an enrolled signed worker | Runtime integration test | `signed_worker_accepts_an_enrolled_grant` | PASS |
| V-4 | Existing signed/token/journal paths still work | Runtime worker suite | 25 worker tests | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Per-run or per-action worker scopes.
- Live revocation pushed to running runners.
- Worker enrollment over a network.
- Grant/key rotation policy and audit retention.

## Rollback

Remove grant types/events, enroll/revoke commands, and runner grant loading;
retain static worker key flags. No event or bundle migration is required.
