# Roadmap and stage gates

The roadmap records falsifiable stage gates, not a feature wish list. Decision
history lives in `docs/adr/`; current behavior lives in the concept and guide
documents.

## Current state

`goodtime-spec` is a local-first, event-sourced runtime:

- three binaries: `gts`, `gts-verify`, `gts-identity`;
- one local execution model: `gts-evidence` runs tests and commands directly;
- signed work leases, review attestations, checkpoints, witnesses, and bundles;
- a broker and OpenCode adapter without remote worker management;
- full-workspace ASan, a ten-crate Miri matrix, four fuzz targets, and the
  release main-only guard.

## Completed gates

| Gate | Outcome |
|---|---|
| 0 Native foundation | Rust workspace, Nexus declarations, hash-chained facts, atomic store, review and delivery. |
| 1 Evidence law | Tree-bound observations, attested/observed provenance, evidence scope, diagnostics, events v3. |
| 2 Authority and lifecycle | Capabilities, approvals, child sessions, strict review, escalation, cycle close, idempotency. |
| 3 Verifiable proof | Directory/compressed bundles, Merkle roots, manifests, standalone verifier. |
| 4 Remote execution | Removed by ADR-0121; local execution remains. |
| 5 Worker identity | Removed by ADR-0121; work leases remain. |
| 6 Durable operations | Worker journal removed by ADR-0121; store journaling and crash recovery remain. |
| 7 Trust and scale | Checkpoints, witnesses, rotation, multi-run authority, artifact retention. |
| 8 Productization | Installer, skill, OpenCode adapter, release packaging. |
| 9–13 Execution provenance and transport | Historical; remote worker and SDK paths removed by ADR-0121. |
| 14 Software trust hardening | Signed checkpoints, witness quorum, key rotation, bundle signatures. |
| 15 Release acceptance | Manual release workflow, Sigstore, SHA256SUMS, install smoke, main-only guard. |

## Removed scope

ADR-0121 removed:

- remote worker execution, worker grants/receipts, control channel, and journal;
- the typed SDK;
- tenant containers;
- the Linux VM power-loss harness.

Old artifacts containing worker events are not supported. The macOS APFS image
power-loss check remains.

## Next gates

1. **Archive fuzzing depth**: longer campaigns and corpus growth for the bundle
   and manifest parsers.
2. **Concurrency**: ThreadSanitizer on the store, broker, and local execution
   paths.
3. **Reproducibility**: make the Windows archive reproducible or narrow the
   claim to the binary.
4. **Independent acceptance**: reviewer and witness keys held outside the
   repository.
5. **Platform matrix**: Linux aarch64 and an explicit MSRV job.

## Rules

- A gate advances only when its executable checks pass.
- Evidence is bound to the workspace tree; code movement makes it stale.
- Decisions are superseded, not rewritten.
- No gate may reintroduce removed scope without a new ADR.
