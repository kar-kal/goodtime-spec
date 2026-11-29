# ADR-0011: Semantic survivor dispositions are append-only events

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

A mutation report is a measurement and must remain unchanged. A survivor may be
equivalent code, an accepted risk, a real test gap, or unknown. The runtime must
record that human decision without rewriting the measurement or inventing a
mutable side table.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Append-only SemanticReviewed events | Replayable review history; report stays immutable; latest review is derived | More events and projection logic | Chosen |
| Mutable disposition map beside provider | Simple lookup | Second mutable truth; crash and merge complexity | Rejected |
| Rewrite measurement with dispositions | One document | Destroys measurement provenance; review and measurement conflated | Rejected |
| Reject every survivor forever | Mechanically strict | Cannot represent equivalent or accepted risk | Rejected |

## Decision

Add a `SemanticReviewed` event bound to provider, mutant, tree digest,
disposition, reason, reviewer, and actor. The latest review for a provider/mutant
is the current disposition. `equivalent` and `accepted` satisfy a survivor;
`test_gap` and `unknown` keep R16 red. `no_tests` and `other` cannot be
reviewed away.

## Assumptions

- A1: Review is a historical fact, not mutable provider state.
- A2: A provider/mutant pair is stable within one measurement.
- A3: Stale or unknown providers must reject review rather than attach it.
- A4: New measurements do not inherit old reviews automatically.

## Consequences

- Positive: auditability, deterministic replay, no report rewriting.
- Negative: clients must fold review events; report schema needs stable mutant ids.
- Risk: duplicate or contradictory reviews require latest-event semantics.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Survivor without review blocks delivery | Code vertical slice | R16 assertion | PASS |
| V-2 | equivalent/accepted review satisfies survivor | Integration test | semantic review test | PASS |
| V-3 | test_gap/unknown keep R16 red | Integration test | semantic review test | PASS |
| V-4 | Stale provider and unknown mutant reject review | Negative tests | semantic review test | PASS |
| V-5 | Review event is hash-chained and replayable | Event chain suite | existing chain test | PASS |
| V-6 | New measurement does not inherit old review | Integration test | provider replacement test | PASS |

## Revisit triggers

- Review history becomes a replay performance problem.
- Stable mutant ids cannot be produced by supported mutation tools.
- Contradictory review semantics cannot be explained by latest-event folding.

## Rollback

Keep review events. Add a projection or index if lookup becomes expensive; do not
turn dispositions into mutable provider fields.
