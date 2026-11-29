# ADR-0020: Operation ids make event mutations idempotent

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Network retries and agent tool retries can repeat the same logical mutation.
State-machine rejection prevents some duplicates, but review and evidence events
can otherwise be appended twice with different timestamps.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Caller-supplied operation id stored on events | Cross-process idempotency, exact replay detection | Event schema change and payload comparison | Chosen |
| In-memory dedupe only | Simple | Lost across CLI invocations | Rejected |
| Rely on state transitions | No new field | Does not cover repeatable observations/reviews | Rejected |
| Content-hash dedupe | Automatic | Different legitimate repeats collapse | Rejected |

## Decision

Add optional `operation_id` to events. A repeated id with the same actor and
ordered event bodies returns the original events; a different payload is
rejected. Declaration mutations reject an already-applied operation id instead
of applying twice.

## Assumptions

- A1: Callers can provide stable ids for logical retries.
- A2: Event bodies and actor identity are sufficient replay fingerprints.
- A3: Multi-event commands share one operation id and preserve order.

## Consequences

- Positive: safe retries without duplicate facts.
- Negative: clients must manage operation ids for exactly-once behavior.
- Risk: old events lack ids and cannot be retroactively deduplicated.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Same event operation returns original event | Idempotency test | app test | PASS |
| V-2 | Same id with different payload is rejected | Negative test | app test | PASS |
| V-3 | Declaration mutation cannot apply twice | Negative test | app test | PASS |
| V-4 | Multi-event command replays as one unit | Idempotency test | app test | PASS |
| V-5 | Operation id is hash-chained | Event chain test | model test | PASS |

## Revisit triggers

- Payload comparison becomes too expensive.
- Commands need transactional result replay beyond events.
- Operation ids must survive process restarts in an external queue.

## Rollback

Keep the field optional. Disable idempotent replay for a command rather than
accepting duplicate or mismatched operations.
