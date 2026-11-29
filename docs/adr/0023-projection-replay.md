# ADR-0023: Versioned deterministic projections and replay

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Independent verification is meaningful only if the same facts always produce
the same projection, and if a future rule change can be distinguished from a
historical verdict.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Explicit projection version on every report and bundle | Reproducible audits and controlled evolution | Version migration discipline | Chosen |
| Unversioned functions | Simple | Historical verdicts become ambiguous | Rejected |
| Store projection outputs | Fast reads | Second truth and stale caches | Rejected |
| Recompute without recording version | Minimal | Cannot explain changed verdicts | Rejected |

## Decision

Add a single `PROJECTION_VERSION` constant owned by the model. Every assessment
and bundle manifest carries it. Bundle verification rejects unsupported versions.
Assessment is deterministic for a fixed graph, event log, and workspace tree.

## Assumptions

- A1: Projection code has no hidden clock or random input.
- A2: Tree capture is deterministic for a fixed scope.
- A3: Version bumps are explicit architecture decisions.
- A4: Old bundles remain verifiable by an older compatible binary.

## Consequences

- Positive: reproducible verdicts and explainable rule evolution.
- Negative: every projection change may require a version bump.
- Risk: semantic version compatibility needs release discipline.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Repeated assessment is byte-identical | Determinism test | app test | PASS |
| V-2 | Report carries projection version | Serialization test | app test | PASS |
| V-3 | Bundle carries same version | Bundle test | existing bundle test | PASS |
| V-4 | Unsupported bundle version is rejected | Negative test | bundle test | PASS |
| V-5 | Replay from bundle matches live verdict | Bundle test | existing bundle test | PASS |

## Revisit triggers

- Projection needs configurable policy beyond the version.
- Historical binaries cannot be retained for audit.
- Determinism leaks through platform-specific behavior.

## Rollback

Keep recomputation. Reject unknown projection versions rather than silently
reinterpreting history.
