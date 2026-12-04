# ADR-0082: Remote pool health, queued cancellation, and process-group cleanup

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

The worker pool bounds concurrency with a condvar, but exposes no health, cannot
cancel a request that is still waiting for a connection, and kills only the
direct worker process. A worker that spawns shell or build children leaves
descendants running after cancellation or timeout.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Expose pool health, track queued ids, and kill process groups | Observable state; cancellable queue; no orphan descendants | Unix process-group semantics; health is a snapshot | Chosen |
| Keep cancellation limited to in-flight requests | No new state | Queued work cannot be withdrawn; descendants leak | Rejected |
| Kill only the direct worker | Portable | Grandchildren survive | Rejected |
| Use an external supervisor per worker | Strong lifecycle control | New runtime dependency and deployment surface | Deferred |

## Decision

1. Spawn each worker as its own process-group leader on Unix
   (`CommandExt::process_group(0)`), so all descendants inherit the group.
2. Terminate workers with `SIGKILL` to the process group, falling back to
   `Child::kill` when the group is already gone; always reap the direct child.
3. Add `PoolHealth { active, idle, queued, max }` and
   `RunnerHealth { pool, active_requests, queued_requests, control_* }`.
4. Track request ids waiting for a connection in a queued set. `cancel(id)`
   removes an active request and kills its group, or marks a queued request
   cancelled. The caller checks the mark after acquiring a connection and
   fails with `worker request was cancelled`.
5. `cancel_active` covers both active and queued requests.
6. Keep the existing condvar pool bound; health is a read-only snapshot.

## Assumptions

- A1: A worker and its normal children do not call `setsid` to escape the group.
- A2: A health snapshot is advisory and may change immediately after it is read.
- A3: A cancelled queued request is discarded rather than replayed.

## Consequences

- Positive: Operators can see active, idle, queued, and maximum workers.
- Positive: Queued work can be withdrawn before it starts.
- Positive: Cancellation and timeout no longer leak worker descendants.
- Negative: Unix-specific process-group behavior needs a non-Unix fallback.
- Negative: Process-group kill can terminate unrelated processes that joined
  the group.
- Negative: Health counts are not a durable metric history.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Health reports active, idle, and queued work | Runtime integration test | `pool_health_reports_active_idle_and_queued_work` | PASS |
| V-2 | A queued request can be cancelled before it starts | Runtime integration test | `queued_request_can_be_cancelled_before_it_starts` | PASS |
| V-3 | Cancellation kills worker descendants | Runtime integration test | `cancel_kills_worker_descendants_in_the_process_group` | PASS |
| V-4 | Existing worker, control, and workspace paths still pass | Worker suite and full verification | 35 worker tests; `./tools/verify.sh` | PASS |

## Revisit triggers

- Cross-host supervisors or container-based workers.
- Metrics history, alerting, or per-worker health details.
- Process-group escape policy, cgroups, or Windows job objects.
- Cancellation of replay attempts or journal-backed retries.

## Rollback

Remove the health types and queued/cancelled sets and restore direct-child
termination. No event or bundle migration is required.
