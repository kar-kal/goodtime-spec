# ADR-0097: Signed checkpoints and external anchors

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

A software authority key can be copied. If it is stolen, an attacker can
re-sign a rewritten history and every local hash chain still looks valid.
Without hardware there is no non-exportable key; the remaining defense is to
anchor a signed prefix somewhere the authority cannot silently rewrite.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Signed checkpoints plus optional external anchors | Detects history rewrite/equivocation with software keys | Depends on where the anchor is stored | Chosen |
| Rely on local event hashes only | No new artifact | A key thief can rewrite everything | Rejected |
| Require hardware keys before anchors | Strongest root | Blocks software-only deployments | Rejected |
| Publish every event to a transparency log now | Strongest public evidence | Network/service dependency and privacy policy | Deferred |

## Decision

1. Add `CheckpointClaim`/`Checkpoint` to `gts-identity` with:
   run id, seq, event head, tree digest, Merkle root, authority public key,
   issued time, and an Ed25519 authority signature.
2. Add `App::checkpoint()` to sign the current event prefix and tree.
3. Add `gts checkpoint create --output <path>` and
   `gts checkpoint verify <path> [--authority-key <path>]`.
4. Add verifier support:
   - `verify_with_checkpoint`
   - `verify_trusted_with_checkpoint`
   - `gts-verify --checkpoint <path>`
   The bundle must contain the checkpoint event at the exact seq/hash. If the
   bundle is exactly at the checkpoint seq, tree digest and Merkle root must
   also match. Later bundles must extend the checkpoint prefix.
5. Add `checkpoint_ok` to `BundleVerification`.
6. Document that checkpoint files should be written outside the run workspace
   (or to an excluded state path) so they do not change the tree they bind.
7. Store the checkpoint in an independent location (separate repo, customer
   storage, or transparency log) for real equivocation detection.

## Assumptions

- A1: The checkpoint file is delivered/stored outside the authority's sole
  control; otherwise a key thief can rewrite it too.
- A2: Public keys are distributed through a trusted channel.
- A3: A checkpoint is a prefix anchor; it does not attest future events.

## Consequences

- Positive: A rewritten event history conflicts with an earlier external
  checkpoint and fails verification.
- Positive: No hardware or network service is required for the core check.
- Positive: Later bundles can be checked against an earlier anchor.
- Negative: The first forged history before any external publication is not
  detectable retroactively.
- Negative: Publication and retention are operational responsibilities.
- Negative: Checkpoint authority rotation windows are not yet resolved across
  old/new keys.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Checkpoint signatures bind history and tree | Identity unit test | `checkpoint_binds_authority_and_history` | PASS |
| V-2 | A bundle must contain the checkpoint prefix | Verifier integration test | `checkpoint_anchors_bundle_history_and_tree` | PASS |
| V-3 | Rewritten event heads and missing seqs fail | Verifier integration test | same test, re-signed checkpoints | PASS |
| V-4 | CLI creation and verification work | CLI integration test | `checkpoint_create_and_verify_bind_the_event_head` | PASS |
| V-5 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Witness quorum or transparency-log publication.
- Checkpoint rotation/key-history policy.
- Automatic anchor publishing.
- Hardware-backed keys.

## Rollback

Remove checkpoint types, commands, verifier methods, and the `checkpoint_ok`
field. Existing events and bundles remain compatible.
