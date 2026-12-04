# ADR-0069: Worker pool and request ids

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0070 adds response caps and active cancellation.

## Context

ADR-0068 made one worker connection persistent but serialized every request
behind a single mutex. That removed per-request spawn cost but prevented
concurrent observations or commands, and a timed-out request had no identity to
distinguish it from a late response.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Pool connections with request ids | Bounded concurrency; late-response detection; per-request timeout reset | Pool state and id matching | Chosen |
| One connection with a request queue | Simple ordering | No concurrency | Rejected |
| Spawn per request | No pool state | Process overhead returns | Rejected |
| Unbounded connections | Maximum concurrency | Resource exhaustion | Rejected |

## Decision

1. Add a monotonically increasing `id` to `WorkerRequest` and echo it in
   `WorkerResponse`.
2. `RemoteTestRunner` owns a `WorkerPool` with a configurable maximum (default 4).
3. Each connection handles one request at a time. The pool hands an idle
   connection to a caller or spawns one up to the limit, then waits for a
   returned connection when full.
4. A caller validates response protocol and request id. Mismatch, timeout,
   protocol error, or write error discards the connection (child killed and
   reaped); the next request gets a fresh worker.
5. `RemoteTestRunner::with_pool_size` and CLI `--worker-pool-size` configure the
   limit.
6. The worker loop echoes the request id for every response, including protocol
   and request errors.

## Assumptions

- A1: Requests are independent and do not need ordering across connections.
- A2: A response id mismatch means the connection is unusable.
- A3: A pool of four workers is a reasonable local default.

## Consequences

- Positive: Parallel observations/commands can use separate workers.
- Positive: Late or mismatched responses are detected by id.
- Positive: Timeout recovery is isolated to one connection.
- Negative: No cancellation of an in-flight request.
- Negative: Response size is still not capped by the reader.
- Negative: Retry policy and idempotency classification are not implemented.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Two requests run in parallel on the pool | Runtime integration test | `remote_worker_pool_handles_parallel_calls` | PASS |
| V-2 | Multiple requests reuse a connection | Runtime integration test | `remote_worker_handles_multiple_requests_on_one_connection` | PASS |
| V-3 | Timeout still fails closed | Runtime integration test | `remote_worker_transport_timeout_fails_closed` | PASS |
| V-4 | Existing test/command paths still work | Runtime integration tests | `remote_worker_returns_a_typed_observation`; `remote_worker_returns_command_output_and_hash` | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Request cancellation or deadlines per call.
- Worker pool sizing needs dynamic load control.
- Response size caps or streaming responses.
- Retry/idempotency policy for failed workers.

## Rollback

Remove request ids, the pool, and the CLI size flag; restore one serialized
connection. No event or bundle migration is required.
