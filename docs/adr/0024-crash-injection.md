# ADR-0024: Real process-crash fault injection for store commits

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Journal recovery is currently tested by constructing a journal manually. That
does not prove behavior when a real process exits between durable writes and
cleanup.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Test-only crash points in a helper process | Exercises actual OS teardown and recovery | Fault-injection hooks in store code | Chosen |
| Unit-test journal construction | Simple | Does not exercise real partial writes | Rejected |
| External filesystem fault injection | Strong | Platform-specific tooling | Rejected |
| No crash testing | Minimal | Core durability claim remains weak | Rejected |

## Decision

Add environment-controlled crash points after journal, run, and event writes and
after journal removal. A small test helper performs a real commit in a child
process and exits without cleanup. The parent verifies that every point recovers
to the committed graph/event state or an explicitly terminal state.

## Assumptions

- A1: Process exit releases advisory locks and file descriptors.
- A2: Atomic rename and fsync semantics hold on supported filesystems.
- A3: Crash hooks are inert unless the environment variable is set.
- A4: A committed journal is always safe to roll forward.

## Consequences

- Positive: durable transaction claim is tested against real process death.
- Negative: test hooks remain in production code paths.
- Risk: power-loss behavior is stronger than process-exit behavior and remains unproven.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Crash after journal recovers both files | Child-process test | crash matrix | PASS |
| V-2 | Crash after run write recovers both files | Child-process test | crash matrix | PASS |
| V-3 | Crash after event write recovers both files | Child-process test | crash matrix | PASS |
| V-4 | Crash after journal removal leaves committed state | Child-process test | crash matrix | PASS |
| V-5 | Normal commit is unchanged | Existing store tests | full suite | PASS |
| V-6 | No temp/journal debris remains after recovery | Crash test | crash matrix | PASS |

## Revisit triggers

- Power-loss testing becomes required.
- Crash hooks interfere with production environments.
- Filesystem semantics differ across CI platforms.

## Rollback

Disable crash hooks by default. Keep journal recovery; do not claim power-loss
safety without stronger evidence.
