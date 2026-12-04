# ADR-0068: Persistent worker connection and transport timeout

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0069 adds a bounded worker pool and request ids.

## Context

The first remote runner spawned a worker per request and blocked indefinitely on
the response. That adds process-start latency to every test/command and lets a
wedged worker hang the kernel. A usable execution plane needs a persistent
worker process and a fail-closed transport timeout.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Keep one worker connection per runner, serialize requests, and time out reads | No per-request spawn; bounded hang; simple protocol | No multiplexing; one request at a time | Chosen |
| Spawn per request with a timeout | Simpler lifecycle | Process overhead remains | Rejected |
| Full worker pool with request ids | Concurrency | Larger protocol and scheduling surface | Deferred |
| No timeout | No timer machinery | Hung worker blocks authority | Rejected |

## Decision

1. `gts-worker` loops over stdin requests until EOF and writes one response per
   request.
2. `RemoteTestRunner` owns `Mutex<Option<WorkerConnection>>`:
   - lazily spawns a worker;
   - writes one request and flushes;
   - waits on a reader-thread channel with a transport timeout.
3. On timeout, disconnect, parse error, or write error, the connection is dropped
   (child killed and reaped); the next request spawns a fresh worker.
4. Default transport timeout is 600 seconds; `RemoteTestRunner::with_timeout`
   and CLI `--worker-timeout-secs` override it.
5. Requests remain serialized; the protocol has no request ids or multiplexing.
6. Worker stderr is discarded to avoid pipe deadlock; protocol errors are
   returned as typed response errors.

## Assumptions

- A1: Serialized execution is sufficient for the current authority call sites.
- A2: A transport timeout longer than the test/command timeout is acceptable.
- A3: One worker process per runner is enough until concurrency requirements
  appear.

## Consequences

- Positive: Repeated observations/commands reuse one worker process.
- Positive: A wedged worker fails closed instead of hanging the kernel.
- Positive: Recovery is automatic on the next request.
- Negative: No concurrency within one runner; callers serialize.
- Negative: Response line size is not yet bounded by the reader.
- Negative: No request ids, cancellation, or partial-response recovery.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | One worker handles multiple requests | Runtime integration test | `remote_worker_handles_multiple_requests_on_one_connection` | PASS |
| V-2 | A transport timeout fails closed | Runtime integration test | `remote_worker_transport_timeout_fails_closed` | PASS |
| V-3 | Existing test and command paths still work | Runtime integration tests | `remote_worker_returns_a_typed_observation`; `remote_worker_returns_command_output_and_hash` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Parallel workers or request ids are needed.
- Response size needs an explicit cap.
- Cancellation or per-request deadlines are introduced.
- Worker crash recovery needs retry policy or replay.

## Rollback

Restore per-request worker spawning and remove the connection state, timeout
channel, and CLI flag. No event or bundle migration is required.
