# ADR-0070: Worker response caps and active cancellation

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0071 adds per-request cancellation and idempotent replay.

## Context

ADR-0069 pooled workers and correlated requests by id, but the reader thread used
unbounded `read_line`, so a malicious or broken worker could force arbitrary
allocation. There was also no way to stop active work: timeouts only fired after
the transport deadline, and idle connections were unaffected.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Bound each response line and expose `cancel_active` | Prevents unbounded allocation; provides an emergency stop | Cancellation is pool-wide, not per request | Chosen |
| Only bound responses | Smaller change | No active cancellation | Rejected |
| Full per-request cancellation protocol | Precise cancellation | Requires worker-side request dispatch and cancellation semantics | Deferred |
| Kill the whole process group from the caller | Strong stop | Process-group ownership and platform differences | Deferred |

## Decision

1. Replace unbounded response reading with `read_bounded_line`; default maximum
   response is 16 MiB.
2. `RemoteTestRunner::with_max_response_bytes` and CLI
   `--worker-max-response-bytes` override the limit.
3. Oversized responses fail the request, discard the connection, and kill the
   worker.
4. Track active request ids to a shared child handle. `cancel_active()` kills all
   currently active workers, clears the active map, and lets each in-flight call
   fail closed.
5. Idle pool connections are not killed by `cancel_active`; they remain reusable.
6. Cancellation is pool-wide for now; per-request cancellation needs a worker-side
   dispatcher.

## Assumptions

- A1: A 16 MiB response cap is above the current command output cap after hex
  encoding.
- A2: Killing an active child is an acceptable fail-closed cancellation.
- A3: In-flight calls will observe disconnect/read errors and discard their
  connections.

## Consequences

- Positive: Response allocation is bounded.
- Positive: Operators can stop all active remote work.
- Positive: Oversized or cancelled connections are removed from the pool.
- Negative: Cancellation is not selective by request id.
- Negative: Cancellation does not gracefully stop a worker-side command.
- Negative: Idle workers are unaffected.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Oversized worker responses fail closed | Runtime integration test | `remote_worker_rejects_oversized_responses` | PASS |
| V-2 | Active workers can be cancelled | Runtime integration test | `remote_worker_cancel_active_stops_inflight_requests` | PASS |
| V-3 | Existing pool, timeout, test, and command paths still work | Runtime integration tests | worker suite | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Per-request cancellation or deadlines are required.
- Response streaming replaces line responses.
- Worker-side command cancellation needs a graceful protocol.
- Cancellation must cover idle or process-group descendants.

## Rollback

Remove the bounded reader, max-response option, child registry, and
`cancel_active`; restore unbounded `read_line` and timeout-only cancellation. No
event or bundle migration is required.
