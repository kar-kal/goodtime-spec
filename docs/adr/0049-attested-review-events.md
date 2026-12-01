# ADR-0049: Attested review events and principal quorum

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

ADR-0048 added Ed25519 principal keys and signed review claims as a standalone
crate, but the workflow still accepted a review whose only identity was an actor
session string. A producer could choose the same session label as a reviewer, and
two reviews from one principal could satisfy a Strict dual-review gate merely by
using two session labels. The review event also carried no portable proof for an
offline bundle reader.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Embed an optional signed attestation in `Review` and count attested quorum by principal | Keeps existing v3 event hashes for unsigned events; Strict gains real principal quorum; bundles verify offline | Requires review construction and evidence assessment to understand attestations | Chosen |
| Require signatures for every review immediately | Simplest invariant | Breaks every local Standard workflow and all unsigned historical events in one step | Rejected |
| Keep session-based quorum and use signatures only as detached evidence | Least change | A quorum can still be forged with session labels; offline verification has no binding to the event | Rejected |

## Decision

1. Add an optional `attestation` field to `EventBody::Review`. The field is
   omitted from canonical JSON when absent, so existing unsigned v3 event hashes
   remain valid.
2. `App::review_with_attestation` verifies the detached Ed25519 signature and
   binds the claim to the node, round, verdict, report SHA-256, and current tree
   SHA-256 before appending the event. A mismatched or tampered claim is
   rejected without a store mutation.
3. Add `gts review --attestation <file>`; the CLI reads the attestation, lets the
   app perform the binding check, and writes the event.
4. Strict profiles require an attestation for every review event. An unsigned
   Strict review produces an `R8` failure and never counts toward quorum.
5. Quorum counts the attested `claim.principal` when present, otherwise the actor
   session. The proof report exposes the same principal set.
6. `gts-verify` re-verifies every embedded attestation during bundle
   verification, independent of the runtime and store.

## Assumptions

- A1: A principal is accountable for the key that signs its claim.
- A2: Two reviews from one principal are one review, regardless of session
  labels or keys.
- A3: Embedded public keys prove integrity, not authority. A trust anchor or
  principal allowlist is still required before accepting keys from an untrusted
  party.

## Consequences

- Positive: Strict dual review now means two distinct principals.
- Positive: Review claims are tamper-evident in the event log and in exported
  bundles.
- Positive: Unsigned historical events remain readable because the field is
  optional and hash-compatible.
- Negative: Key distribution, rotation, revocation, and trust anchors remain
  external to this slice.
- Negative: Standard profile still accepts unsigned reviews; only Strict
  enforces principal identity.
- Negative: broker/platform review requests do not yet carry attestations; a
  Strict run reviewed through the broker fails closed until that path is wired.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Attested reviews bind node, round, verdict, report, and tree | Integration test | `signed_review_rejects_a_claim_for_a_different_tree` | PASS |
| V-2 | Strict review without an attestation fails closed | Integration test | `strict_review_requires_a_principal_attestation` | PASS |
| V-3 | Strict quorum counts principals, not session labels | Integration test | `strict_quorum_counts_principals_not_sessions` | PASS |
| V-4 | Standalone verification accepts an attested review bundle | Integration test | `signed_review_attestation_survives_standalone_verification` | PASS |
| V-5 | Signature and claim tampering are rejected | Unit test | `signed_review_verifies_and_tampering_fails` | PASS |
| V-6 | The workspace still passes formatting, Clippy, and tests | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- A principal trust anchor, key rotation, or revocation policy is introduced.
- Standard profiles are required to enforce attestations too.
- Remote workers or brokers need to present principal keys independently of a
  local CLI process.
- The broker gains a review attestation request field.

## Rollback

Remove the `attestation` field and the `--attestation` path, restore session-only
quorum, and drop the `gts-verify` attestation check. Existing signed events would
then be unreadable by the reverted schema, so they must be re-exported from a run
that does not contain attestations.
