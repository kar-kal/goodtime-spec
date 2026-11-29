# ADR-0022: Merkle snapshots and self-contained verification bundles

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

A delivery verdict is only independently checkable if another process can
reconstruct the exact declarations, event history, code tree, and evidence bytes
without trusting the live workspace.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Export bundle with Merkle tree manifest and artifacts | Portable, tamper-evident, independently replayable | Bundle size and export code | Chosen |
| Verify live workspace only | Simple | Not independent or portable | Rejected |
| Hash concatenation only | Easy | Weak incremental proof and no tree structure | Rejected |
| Remote notarization | Strong external anchor | Network and key management | Rejected |

## Decision

Add a deterministic binary Merkle root over sorted `(path, content-id)` leaves.
Export bundles contain run/event state, the in-scope workspace tree, referenced
artifacts, final artifacts, and a manifest binding all hashes plus the event head.
`verify-bundle` validates the manifest, reconstructs the tree/Merkle root, replays
the event chain, and recomputes the delivery assessment entirely from the bundle.

## Assumptions

- A1: Bundle verification is offline and read-only.
- A2: SHA-256 and canonical JSON are sufficient for accidental/tamper detection.
- A3: Export can copy the full in-scope tree; compression is deferred.
- A4: A manifest written last acts as the commit marker for a bundle.

## Consequences

- Positive: independent reproducibility and portable audit.
- Negative: bundles can be large; no signing or remote anchor yet.
- Risk: whole-bundle rewrite remains detectable only with an external anchor.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Merkle root is deterministic and order-independent | Unit test | proof tests | PASS |
| V-2 | Any leaf change changes the root | Unit test | proof test | PASS |
| V-3 | Export/verify reproduces delivery verdict | Integration test | bundle test | PASS |
| V-4 | Tampered workspace file invalidates bundle | Negative test | bundle test | PASS |
| V-5 | Tampered event invalidates chain/bundle | Negative test | bundle test | PASS |
| V-6 | Missing artifact invalidates bundle | Negative test | bundle test | PASS |
| V-7 | Verification does not read live workspace | Integration test | bundle test | PASS |

## Revisit triggers

- Bundle size requires streaming or compression.
- Independent verification needs formal signatures.
- Tree scope includes large generated datasets.

## Rollback

Keep live assessment. Disable bundle verification rather than accepting a bundle
whose manifest, Merkle root, or event chain does not reproduce the verdict.
