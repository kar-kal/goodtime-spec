# ADR-0008: External test and mutation evidence producers

- Status: accepted
- Date: 2026-11-29
- Validation: OPEN

## Context

Test and mutation engines are language-specific, potentially destructive and
expensive. The workflow core should own evidence contracts and authority, not
implement every language's analysis machinery.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| External producers behind typed contracts | Broad ecosystem, replaceable tools | Trust and provenance must be explicit | Chosen |
| Built-in all mutation engines | Tight integration | Massive scope and maintenance burden | Rejected |
| No mutation evidence | Simple | Weak test-suite sensitivity signal | Rejected |
| Adapter CLI as workflow authority | Fast reuse | Violates native runtime | Rejected |

## Decision

Tests execute through structured runner bindings. Mutation reports are produced
outside the core and recorded as evidence with tree and report hashes. Future
`semantic run` may launch a gate, but the core remains the policy authority.

## Assumptions

- A1: Evidence producers can return machine-checkable receipts.
- A2: Attested evidence can be distinguished from observed evidence.
- A3: Review can compensate for proxy evidence limitations.

## Consequences

- Positive: language diversity without core bloat.
- Negative: provenance and survivor review are mandatory.
- Risk: an external producer can lie; observed execution is not semantic proof.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Built-in runner executes bound test | Code vertical slice | unittest observation | PASS |
| V-2 | Mutation report is tree- and hash-bound | Semantic stale tests | integration suite | PASS |
| V-3 | Observed gate execution is recorded | semantic run contract | not implemented | OPEN |
| V-4 | Survivors require human disposition | review model | ADR-0011 integration tests | PASS |

## Revisit triggers

- Provider receipts cannot express provenance or scope.
- Built-in providers become necessary for security or portability.
- Attested evidence is repeatedly mistaken for observed proof.

## Rollback

Replace a producer adapter. Do not move workflow or delivery policy into the
producer.
