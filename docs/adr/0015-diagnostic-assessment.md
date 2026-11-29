# ADR-0015: One read-only assessment powers status, report, next, and doctor

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Diagnostic commands often drift into second rule engines. `next` can then
recommend an action that the real gate rejects, and `doctor` can confuse
environment damage with ordinary incomplete work. All read surfaces must share
one assessment while keeping distinct exit-code contracts.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| One assessment projection with command-specific views | No rule drift; next matches delivery | Larger shared read model | Chosen |
| Each command computes its own checks | Local simplicity | Drift and contradictory advice | Rejected |
| Doctor reruns all gates as authority | Comprehensive | Duplicates check and mutates trust semantics | Rejected |

## Decision

Extend the evidence assessment with per-test, per-node, and per-semantic detail.
`status`, `report`, `next`, and `doctor` consume the same assessment.
`report` and `next` are read-only and always exit 0. `doctor` fails only on
structural/environment diagnosis; ordinary gate failures are reported as
warnings. `check` and `delivery-check` remain the gate authorities.

## Assumptions

- A1: Rule evaluation is deterministic for one graph/event/tree snapshot.
- A2: Diagnostic detail can be derived without storing new status.
- A3: Users can distinguish gate failure from damaged runtime state.

## Consequences

- Positive: consistent advice, one rule engine, testable diagnostics.
- Negative: assessment payload grows; CLI views must select relevant fields.
- Risk: doctor may under-report gate failures if warnings are ignored.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | report exposes current/stale/failing/untested tests | Unit/integration test | diagnostics test | PASS |
| V-2 | report exposes semantic strength and freshness | Diagnostics test | diagnostics test | PASS |
| V-3 | next never recommends delivery while check fails | Property-style test | diagnostics test | PASS |
| V-4 | next recommends re-observation for stale delivered runs | Integration test | diagnostics test | PASS |
| V-5 | report/next are read-only and exit 0 | CLI test | diagnostics test | PASS |
| V-6 | doctor separates structural problems from gate warnings | Unit test | diagnostics test | PASS |
| V-7 | status/report/next share one assessment implementation | Architecture test | source/dependency review | PASS |

## Revisit triggers

- Assessment cost makes lightweight status impractical.
- Different surfaces genuinely need different rule applicability.
- Doctor warnings are repeatedly mistaken for a passing gate.

## Rollback

Keep the shared assessment. Split presentation crates or add cached projections;
do not reimplement rules per command.
