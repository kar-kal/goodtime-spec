# ADR-0036: Evidence subject abstraction and federated signed bundles

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`goodtime-spec` currently binds all assurance evidence to a single local
workspace tree (`capture_tree_scoped`) and a single local transaction boundary.
That works for single-workspace `Code` and `Docs` runs, but it blocks
cross-trust-domain collaboration where an upstream run, container, or external
agent produces an independently verifiable signed Proof Bundle that a downstream
run wants to attest and bind into its own hash-chained event log.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| `EvidenceSubjectKind` + `FederatedAttested` event verifying signed bundles via `gts-proof` | Reuses Ed25519 bundle verification, preserves single-writer event log, zero distributed consensus | Downstream only attests delivered signed bundles | Chosen |
| Multi-master distributed event log (Raft/CRDT) | Shared live state across hosts | High complexity, breaks simple hash-chain causality | Rejected |
| Unverified path/URL reference in Markdown or CLI | Minimal code | Breaks fail-closed verification and provenance | Rejected |
| Copy upstream workspace files into downstream tree | Works with existing tree hashing | Bloats downstream tree and loses upstream run provenance | Rejected |

## Decision

Introduce `EvidenceSubjectKind` (`workspace_tree`, `external_snapshot`,
`federated_bundle`) in `gts-model` and `EventBody::FederatedAttested` to bind
verified external Proof Bundles into a run's event log.

Add `Action::Federate` / `CapabilityKind::Federate` in `gts-capability`
(allowed for `Review`, `Operator`, and `Meta`; denied for `Object`), and expose
`App::federate_bundle` + `gts federate <NODE> --bundle <PATH> --public-key <SPKI.pem>`:

1. Verify the bundle using `verify_bundle_internal` with the supplied SPKI key.
2. Fail closed if bundle verification fails, the Ed25519 signature is missing
   or invalid, or the upstream bundle's `delivery_ok` verdict is `false`.
3. Record `subject_run_id`, `bundle_sha256`, `manifest_sha256`, `merkle_root`,
   `public_key_sha256`, and the current workspace `tree_sha256` in
   `EventBody::FederatedAttested`.

## Assumptions

- A1: Upstream trust domains distribute signed bundles and SPKI public keys out of band.
- A2: Attesting an upstream bundle verifies its cryptographic integrity and delivery verdict at attestation time without re-running upstream tests locally.
- A3: `ExternalSnapshot` and generic `Research`/`Operation` execution adapters can build on `EvidenceSubjectKind` in subsequent gates.

## Consequences

- Positive: enables cross-trust-domain federated sub-bundles without distributed locks or consensus.
- Positive: establishes `EvidenceSubjectKind` as the foundation for `Research` and `Operation` profiles.
- Negative: federated bundle freshness tracks downstream `tree_sha256` at attestation time and relies on upstream key trust.
- Risk: compromised upstream signing keys remain trusted until revoked out of band.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Valid signed delivered bundle attests cleanly and records exact digests | Integration test | federated bundle tests | PASS |
| V-2 | Unsigned, tampered, wrong-key, or undeliverable bundles fail closed | Negative tests | federated bundle tests | PASS |
| V-3 | `Object` role cannot attest federated bundles | Role boundary test | federated bundle tests | PASS |
| V-4 | Existing workspace checks remain green | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Key revocation or trust-store management becomes required.
- Generic `Research` / `Operation` `ExternalSnapshot` producers are implemented.
- Parallel `worktree` sharding requires node-scoped `WorkspaceTree` digests.

## Rollback

Remove `EventBody::FederatedAttested`, `Action::Federate`, `App::federate_bundle`,
and `gts federate`; keep existing local bundle export, signing, and verification.
