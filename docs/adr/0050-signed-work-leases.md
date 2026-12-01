# ADR-0050: Signed work leases and authority-key execution binding

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

Review identity is now cryptographic, but node execution still starts from an
actor session string. Any process that can write the event log with the `object`
role can claim to be the worker for a node. A Strict run therefore has signed
reviews but unsigned execution: the review quorum can be real while the producer
identity remains a label. The execution plane needs a portable, single-use
authorization that binds a worker principal, a node round, and the workspace tree
the worker is allowed to start from.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Issue Ed25519 work leases from a local authority key and require a worker proof of possession | Portable; binds worker key, session, node, round, tree, actions, and expiry; offline verifiable | Adds local authority key management and two CLI steps | Chosen |
| Reuse stateless HMAC capabilities only | No new key files | Shared secret; not portable across trust domains; no worker identity | Rejected for execution identity |
| Trust platform session identifiers | No local keys | Platform-specific; cannot be verified from a bundle | Rejected |
| Require leases only in remote execution | No local workflow change | Leaves the local Strict execution path as a session label | Rejected |

## Decision

1. Add `WorkLease`, `WorkLeaseClaim`, and `WorkLeaseUse` to `gts-identity`.
   The issuer signs the lease; the worker signs a use proof containing the lease
   hash, node, round, tree, and use time. Both are canonical-JSON Ed25519
   signatures.
2. The application creates a local authority key on first lease issuance:
   `.goodtime/authority.pk8.pem` (owner-only) and
   `.goodtime/authority.spki.pem`. The private key is never exported in a bundle.
3. `gts lease issue` is restricted to Meta or Operator and binds:
   run id, node, next round, current tree, worker principal, worker session,
   worker public key, allowed actions, issue time, expiry, and issuer.
4. `gts-identity use-lease` creates the worker proof. `gts start --lease ...
   --lease-use ...` verifies the local authority, both signatures, the claim
   bindings, expiry, and the current tree before appending `Started`.
5. `EventBody::Started` gains optional `tree_sha256` and `lease` fields. Both are
   omitted when absent, so unsigned v3 event hashes remain valid. A leased start
   records the authorized tree and the full execution proof.
6. Strict profiles require a lease for `start` and for `produce`; Standard
   profiles may use one but do not require it. `produce` re-verifies the lease,
   the worker session, the `produce` action, and expiry.
7. `gts-verify` re-verifies every embedded lease and worker proof offline.
   `--authority-key <spki>` pins the expected issuer and reports `authority_ok`.

## Assumptions

- A1: The local authority private key is the execution trust anchor for a
  workspace; its distribution and rotation are external to this slice.
- A2: The worker key pair belongs to the principal named in the lease, and the
  worker session label is an execution binding, not an identity.
- A3: Lease and key files stored inside the evidence scope change the tree and
  therefore invalidate the lease. Operators should keep them outside the
  workspace or in an excluded path.

## Consequences

- Positive: Strict execution now requires a signed, tree-bound authorization,
  not just an object-role session label.
- Positive: A bundle carries the lease and worker proof, so an offline verifier
  can check execution authority and pin it to an authority key.
- Positive: Unsigned Standard starts remain hash-compatible because the new
  fields are optional and omitted.
- Negative: Authority key lifecycle, revocation, and rotation remain external.
- Negative: Broker/platform starts do not yet carry leases, so a Strict start
  through the broker fails closed.
- Negative: Lease issuance and use introduce two credential files that must not
  be written inside the evidence scope.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Lease signatures bind issuer, worker, tree, and actions | Unit test | `work_lease_binds_issuer_worker_and_tree` | PASS |
| V-2 | Expired or mismatched lease use is rejected | Unit test | `work_lease_use_rejects_expired_or_mismatched_leases` | PASS |
| V-3 | A valid lease allows Strict start and produce | Integration test | `signed_work_lease_allows_strict_start_and_produce` | PASS |
| V-4 | Strict start without a lease fails closed | Integration test | `strict_start_and_produce_require_a_work_lease` | PASS |
| V-5 | Stale trees and wrong sessions are rejected | Integration test | `work_lease_rejects_a_stale_tree_and_wrong_session` | PASS |
| V-6 | Foreign authorities and tampered proofs are rejected | Integration test | `work_lease_rejects_a_foreign_authority_or_tampered_proof` | PASS |
| V-7 | Expired leases cannot start work | Integration test | `work_lease_that_is_already_expired_cannot_start_work` | PASS |
| V-8 | The CLI issues and consumes a lease end to end | CLI integration test | `cli_issues_a_lease_and_starts_strict_work_with_it` | PASS |
| V-9 | Standalone verification accepts a pinned authority and rejects another | Integration test | `leased_start_survives_standalone_verification_with_a_pinned_authority` | PASS |
| V-10 | Identity CLI signs, uses, verifies, and rejects tampered proofs | CLI integration test | `lease_issue_use_and_verify_roundtrip` | PASS |

## Revisit triggers

- The authority key moves to a service, hardware token, or KMS.
- Lease revocation or renewal is required while work is running.
- Broker/platform execution gains a lease request path.
- Leases are extended to review, effect, or remote worker roles.

## Rollback

Remove the lease fields from `Started`, the `gts lease` command, the `--lease`
start path, and the `gts-verify` lease check. Existing leased events would then
be unreadable by the reverted schema and must be re-exported from a run without
leases. Delete `.goodtime/authority.*` when retiring the authority key.
