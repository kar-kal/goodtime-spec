# ADR-0054: Work lease revocation

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

A signed work lease authorized a worker for a node round, but it could not be
withdrawn. If a worker was compromised or an operator stopped a task after
`start`, the worker could still call `produce`. The authority plane could issue
capabilities but had no execution-level revocation for an already issued lease.
`gts-verify` also had no way to detect a bundle that produced work after the
authorization was withdrawn.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Append a `WorkLeaseRevoked` event and check it at start, produce, and verification time | Auditable; works for unused and in-flight leases; no mutation of prior events | Adds an event variant and ordering checks | Chosen |
| Delete or rewrite the lease in the original `Started` event | No new event | Breaks the hash chain and audit history | Rejected |
| Rely on lease expiry only | No new code | Cannot stop in-flight work; expiry may be hours away | Rejected |
| Revoke the worker key | Broad effect | Also invalidates unrelated leases and requires key lifecycle | Deferred |

## Decision

1. Add `EventBody::WorkLeaseRevoked { lease_id, node, round, reason }`.
2. `App::revoke_work_lease` is restricted to Meta or Operator, verifies the lease
   signature and local authority, checks the run and node, and appends the
   revocation event. Repeating the same reason returns the original event;
   reusing the lease id with a different reason fails closed.
3. `start` rejects a lease that already has a revocation event. `produce`
   re-checks revocation so an in-flight worker stops after withdrawal.
4. Revocation after a successful `produce` does not invalidate the produced
   evidence; the authorization was valid at the time of production.
5. `gts lease revoke --lease <file> --reason ...` and the broker's
   `lease.revoke` command expose the same app path.
6. `gts-verify` rejects bundles where a lease was revoked before its `Started`
   event or where `Produced` occurs after the revocation event.
7. Lease ids include a random 128-bit nonce so two issuances in the same second
   cannot collide.

## Assumptions

- A1: Revocation is a local authority action recorded in the event log; remote
  broadcast is external.
- A2: Event order in the hash chain is the ordering authority for offline
  verification.
- A3: A revocation event is authenticated by the event hash chain and the
  operator role, not by a separate signature.

## Consequences

- Positive: Operators can withdraw unused or in-flight execution authorization.
- Positive: Bundles expose and enforce revocation ordering offline.
- Positive: Lease ids are collision-resistant across rapid issuance.
- Negative: Revocation does not terminate an already-running OS process; it
  blocks the next mutation.
- Negative: Revocation history has no expiry or compaction policy yet.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A revoked lease cannot start work | Kernel integration test | `revoked_work_leases_cannot_start_or_produce` | PASS |
| V-2 | Revocation after start blocks produce | Kernel integration test | `revoked_work_leases_cannot_start_or_produce` | PASS |
| V-3 | Only the authority can revoke, and repeated reasons are stable | Kernel integration test | `only_the_authority_can_revoke_and_duplicate_reasons_are_stable` | PASS |
| V-4 | The CLI revokes and then blocks produce | CLI integration test | `cli_issues_a_lease_and_starts_strict_work_with_it` | PASS |
| V-5 | The broker forwards `lease.revoke` | Broker test | `strict_broker_start_requires_a_signed_work_lease` | PASS |
| V-6 | Post-production revocation still verifies | Standalone verifier test | `revocation_after_production_does_not_invalidate_the_bundle` | PASS |
| V-7 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Revocation must terminate a live platform process.
- Revocation must be broadcast to remote workers.
- Authority key rotation or revocation history compaction is introduced.
- Lease renewal replaces long TTLs.

## Rollback

Remove `WorkLeaseRevoked`, the revoke methods and commands, and the verifier
ordering checks. Existing revoked events would then become unknown event types
and must be re-exported from a run that does not contain them.
