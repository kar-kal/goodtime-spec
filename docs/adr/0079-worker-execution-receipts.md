# ADR-0079: Worker execution receipts in evidence events

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

Remote worker requests and responses are signed and verified at execution time,
but the event log stores only `ObservationData`, `SemanticRun`, or
`EffectExecuted` facts. A bundle reader can verify review attestations and work
leases, but cannot prove which worker produced an observation or effect. This is
the last major gap between the execution plane and offline verification.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Embed a signed worker receipt in evidence events | Offline provenance; binds request, output, worker key, and grant | Adds optional event fields and protocol fields | Chosen |
| Keep only runtime verification | No schema change | Bundles cannot attribute execution | Rejected |
| Store the full worker response | Maximum detail | Large events; response not evidence-shaped | Rejected |
| Separate receipt sidecar file | Smaller events | Extra artifact lookup and bundle surface | Deferred |

## Decision

1. Add `WorkerReceipt` to `gts-identity`:
   - request id, run id, optional node, action, output hash, optional tree hash,
     optional grant id, issue time, worker public key, signature.
2. Add `grant_id` to worker requests; the runner selects the authorizing grant
   and the worker includes it in the receipt.
3. The worker signs a receipt for successful test and command executions.
4. Add optional `worker_receipt` fields to:
   - `ObservationData` (test action, tree-bound)
   - `SemanticRun` (command action, run-bound)
   - `EffectExecuted` (command action, run/node-bound)
   Fields are omitted when absent, preserving old event hashes.
5. `RemoteTestRunner` verifies the receipt signature, request/action/run/node
   binding, output hash, and tree hash when present. A trusted runner requires a
   receipt when a run context exists.
6. The kernel stores the receipt with the observation, semantic run, or effect.
7. `gts-verify` verifies every embedded receipt:
   - signature and binding;
   - grant enrollment before the evidence;
   - no revocation before the evidence;
   - grant action and run/node scope;
   - grant worker key equals the receipt worker key.
8. Static worker keys may produce receipts without a grant id; grant-backed
   receipts carry and enforce the grant id.

## Assumptions

- A1: A worker clock is acceptable for receipt issue time; grant activity is
  checked at that time.
- A2: A successful observation/command is the evidence; failed commands do not
  produce receipts.
- A3: Local execution remains receipt-free and hash-compatible.

## Consequences

- Positive: Bundles can prove which enrolled worker produced remote evidence.
- Positive: Receipts bind output hashes and test tree hashes.
- Positive: Revoked or out-of-scope workers fail offline verification.
- Negative: Receipts add event size and a second signature per execution.
- Negative: Static-key receipts are attributable but not grant-scoped.
- Negative: Worker clock skew affects grant activity checks.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Receipt signatures bind request, output, and tree | Identity unit test | `worker_receipt_binds_request_and_output` | PASS |
| V-2 | A valid observation receipt survives offline verification | Verifier integration test | `valid_worker_receipt_survives_offline_verification` | PASS |
| V-3 | A tampered observation receipt fails offline verification | Verifier integration test | `invalid_worker_receipt_fails_offline_verification` | PASS |
| V-4 | A semantic command receipt survives offline verification | Verifier integration test | `valid_semantic_worker_receipt_survives_offline_verification` | PASS |
| V-5 | A valid effect receipt survives offline verification | Verifier integration test | `valid_effect_worker_receipt_survives_offline_verification` | PASS |
| V-6 | A tampered effect receipt fails offline verification | Verifier integration test | `invalid_effect_worker_receipt_fails_offline_verification` | PASS |
| V-7 | Revocation before evidence fails; revocation after evidence verifies | Verifier integration tests | `revocation_before_evidence_fails_offline_verification`; `revocation_after_evidence_still_verifies` | PASS |
| V-8 | A missing grant fails offline verification | Verifier integration test | `missing_worker_grant_fails_offline_verification` | PASS |
| V-9 | Existing worker, lease, and bundle paths still pass | Full workspace suite | `cargo test --workspace` | PASS |

## Revisit triggers

- Worker clock attestation or monotonic time.
- Receipt compaction or sidecar storage.
- Cross-host receipt transport and grant distribution.

## Rollback

Remove receipt fields and verification, the request grant id, and worker receipt
signing. Old events remain readable because the fields are optional. No bundle
migration is required.
