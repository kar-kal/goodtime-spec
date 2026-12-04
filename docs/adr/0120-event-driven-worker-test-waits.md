# ADR-0120: Event-driven worker test waits

- Status: superseded by ADR-0121
- Date: 2026-12-04
- Validation: PASS

## Context

The runtime worker tests waited for pool activity, control-channel state, and
worker startup by sleeping for 10 ms in a bounded loop. The 10 s deadline kept
Windows CI from hanging, but the tests still depended on scheduler timing and
could observe a state one step before the state they asserted. Fixed sleeps are
also slower and less deterministic than notifications.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Notify waiters on state changes and wait on a condition variable with a deadline | Deterministic, no fixed polling, portable to Windows | Adds a small signal type and notify calls on state transitions | Chosen |
| Keep bounded 10 ms polling | Minimal code change | Timing-dependent; the original Windows flakiness remains | Rejected |
| Use OS-specific event APIs for every wait | Strongest OS integration | Duplicates platform code and still cannot observe all process-table changes | Rejected |

## Decision

1. Add `StateSignal`, a generation counter with a condition variable, to the
   worker pool.
2. Share one signal between `WorkerPool` and `RemoteTestRunner`.
3. Notify on pool active/idle/queued changes, request registration/removal,
   cancellation, and control-channel connect/disconnect.
4. Add `RemoteTestRunner::wait_for_health(predicate, timeout)`. It observes the
   generation before checking the predicate, then waits for a newer generation;
   a notification between the check and the wait cannot be lost.
5. Replace health, control, and startup polling in the cross-platform worker
   tests with `wait_for_health`.
6. Keep the Unix-only descendant-process wait as bounded polling because no
   portable process-table notification exists. It does not run on Windows.

## Assumptions

- A1: Every state transition that a test observes calls the signal.
- A2: A 10 s deadline is generous for worker startup on CI.
- A3: Notifying while holding the pool state lock is safe because the signal
  uses a separate lock and never waits for the pool.
- A4: The predicates are evaluated from a consistent `RunnerHealth` snapshot.

## Consequences

- Positive: Windows tests no longer depend on 10 ms sleep intervals.
- Positive: A waiter cannot miss a transition between its check and its wait.
- Positive: Test failures report the predicate label instead of a generic
  timeout.
- Negative: Every new observable state transition must call `notify`.
- Negative: The signal adds a mutex and condition variable to the runner.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Worker tests pass with condition-variable waits | `cargo test -p gts-runtime --test worker` | 41 passed, 0 failed | PASS |
| V-2 | Windows CI passes the same tests | CI matrix | `test (windows-latest, stable)` success in CI run 47305628717 | PASS |
| V-3 | No cross-platform test polls a marker file for startup | Source inspection | `wait_for_health` calls replace the 10 ms loops | PASS |

## Revisit triggers

- A test observes a state that has no notification.
- Windows CI still times out.
- The worker pool grows a new lifecycle state.

## Rollback

Remove `StateSignal`, the notify calls, and `wait_for_health`; restore the
bounded polling loops in the tests. Runtime behavior and wire formats are
unchanged.
