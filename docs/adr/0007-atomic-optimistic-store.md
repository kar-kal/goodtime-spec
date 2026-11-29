# ADR-0007: Journaled atomic store with optimistic concurrency

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Multiple agents and CLI processes may mutate one run. Lost updates and partial
writes are correctness failures, not performance issues.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Advisory lock + journal + expected fingerprint | Crash recovery and no lost updates | More IO and explicit conflict retries | Chosen |
| Lock only | Simple serialization | Crash can leave partial files | Rejected |
| Optimistic compare only | No long lock | Recovery and multi-artifact commit are harder | Rejected |
| Database dependency | Strong transactions | Adds runtime dependency and deployment complexity | Rejected |

## Decision

Serialize workspace mutations with an advisory lock. Validate and hash the current
snapshot, write a durable journal, atomically replace both artifacts, fsync, then
remove the journal. Reject stale expected fingerprints.

## Assumptions

- A1: Local filesystem atomic rename is available on supported platforms.
- A2: Advisory locks are sufficient for cooperating processes.
- A3: A journal can always be replayed idempotently.

## Consequences

- Positive: recoverable commits and explicit conflict detection.
- Negative: readers may create a lock file; retries are required under contention.
- Risk: OS-specific crash windows are not yet fully fault-injected.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Journal rolls forward after partial files | Recovery test | gts-store tests | PASS |
| V-2 | Stale writer loses no newer update | Conflict test | gts-store conflict test | PASS |
| V-3 | Validation failure writes nothing | App/store tests | existing suite | PASS |

## Revisit triggers

- Real crash tests expose non-replayable journal states.
- Lock behavior differs materially on Windows.
- Multi-workspace transactions become necessary.

## Rollback

Keep journaling and expected fingerprints. Replace the lock backend or add a
transactional store without weakening atomicity.
