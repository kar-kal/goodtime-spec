# ADR-0037: ExternalSnapshot evidence and Research / Operation run kinds

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`goodtime-spec` supports `Code` and `Docs` runs, while `Research` and
`Operation` profiles remained deferred in `ROADMAP.md`. Treating `Research` and
`Operation` as mere aliases for `Docs` would lose source-snapshot provenance for
research tasks and preflight/gate enforcement for operational changes.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| `RunKind::Research \| Operation` + `SnapshotAttested` (`ExternalSnapshot`) + `Operation` gate law | Binds external source/preflight snapshots to tree and file hashes; enforces approval gates for `Operation` | New event variant and CLI command | Chosen |
| Treat `Research` and `Operation` as aliases for `Docs` | Zero new events | Allows `Operation` delivery with no preflight snapshot or gate | Rejected |
| Build separate runtimes per task type | Domain-specific UX | Violates single native runtime and duplicates assurance logic | Rejected |

## Decision

Extend `RunKind` in `gts-model`, `gts-nexus`, `gts-broker`, and `gts-cli` with
`Research` and `Operation`. Add `EventBody::SnapshotAttested` carrying
`EvidenceSubjectKind::ExternalSnapshot`, `snapshot_path`, `snapshot_sha256`,
`tree_sha256`, and `summary`.

Add `Action::AttestSnapshot` (allowed for `Review`, `Operator`, and `Meta`;
denied for `Object`) and `App::attest_snapshot` + `gts snapshot <NODE> --file <PATH> --summary <TEXT>`:

1. `Research` runs pass `R16` when a current `SnapshotAttested` event matches
   the workspace `tree_sha256` and `snapshot_path` bytes, or when explicitly
   exempted via `SemanticKind::Exemption`.
2. `Operation` runs require both a current `SnapshotAttested` (preflight /
   rollback snapshot) and at least one declared approval gate (`R17`), which must
   be approved before delivery.

## Assumptions

- A1: External research sources and operational preflight/rollback plans can be serialized into a workspace snapshot file for deterministic hashing.
- A2: Remote execution proxies (`Effect Proxy`) for live side-effect isolation will layer onto `Operation` in a subsequent gate.

## Consequences

- Positive: unlocks `Research` and `Operation` vertical slices using the existing event-sourced assurance engine.
- Positive: `Operation` runs fail closed without both a preflight snapshot and an approval gate.
- Negative: live external API side effects are still executed outside the runtime until `Effect Proxy` is added.
- Risk: callers can attest shallow snapshot files unless independent `review` inspects snapshot depth.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | `Research` run attests snapshot, detects tampering/staleness, and delivers | Integration test | snapshot profile tests | PASS |
| V-2 | `Operation` run requires both preflight snapshot and approved gate | Integration test | snapshot profile tests | PASS |
| V-3 | `Object` role cannot attest external snapshots | Role boundary test | snapshot profile tests | PASS |
| V-4 | Existing workspace checks remain green | Full verification | clippy and workspace tests | PASS |

## Revisit triggers

- `Effect Proxy` two-phase dry-run and execution is introduced.
- Remote URL/dataset fetching requires built-in snapshot collectors.

## Rollback

Remove `RunKind::Research`, `RunKind::Operation`, `EventBody::SnapshotAttested`,
`App::attest_snapshot`, and `gts snapshot`; keep `Code` and `Docs` vertical slices.
