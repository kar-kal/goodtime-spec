# ADR-0071: Per-request cancellation and idempotent replay

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0072 adds a durable journal and transport retries.

## Context

ADR-0070 added pool-wide cancellation and bounded responses, but callers could
not cancel one request, and replaying a request could execute side effects twice.
Remote execution needs a request-level stop and a safe way to repeat a request
whose response was lost.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add id-addressed calls, `cancel(id)`, and a worker response cache keyed by id plus payload hash | Selective cancellation; explicit idempotent replay; detects id misuse | Cache is in-process and not durable | Chosen |
| Keep pool-wide cancellation only | Simple | No request isolation | Rejected |
| Automatic retry on every transport error | Better availability | Can duplicate side effects; unsafe without durable idempotency | Deferred |
| Durable request journal in the worker | Survives restarts | Larger storage and recovery design | Deferred |

## Decision

1. Add `run_test_with_id` and `run_command_with_id`; trait methods allocate an id
   and delegate.
2. Add `cancel(id) -> bool`: it removes the active id, kills that worker, and
   makes the in-flight call fail closed. Other workers are unaffected.
3. `cancel_active()` remains as a bulk operation over active ids.
4. `gts-worker` caches responses by request id and payload hash with bounds:
   - at most 1024 entries and 64 MiB total;
   - entries larger than 4 MiB are not cached;
   - same id + same payload returns the cached response without re-execution;
   - same id + different payload returns a failure and does not execute.
5. Cache entries are in-process only. A worker restart loses them; automatic
   retry remains disabled because replay across a restart is not provably safe.
6. Callers that need idempotent replay must reuse the same request id and payload
   on the same worker process.

## Assumptions

- A1: A request id is unique per logical operation while a worker lives.
- A2: Payload hash equality is sufficient to identify a replay.
- A3: Explicit replay is safer than automatic retry for side-effecting commands.

## Consequences

- Positive: One request can be cancelled without disturbing the pool.
- Positive: Repeated requests with the same id do not re-execute side effects.
- Positive: Id reuse with a different payload is rejected.
- Negative: Cache is bounded and non-durable; oversized responses are not
  replayable from cache.
- Negative: Automatic retry across worker restarts is not implemented.
- Negative: Callers must manage request ids for replay.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | One request can be cancelled by id | Runtime integration test | `remote_worker_can_cancel_one_request` | PASS |
| V-2 | Replaying an id does not re-execute | Runtime integration test | `remote_worker_replays_a_request_id_without_reexecution` | PASS |
| V-3 | Id reuse with a different payload is rejected | Runtime integration test | `remote_worker_rejects_id_reuse_with_a_different_payload` | PASS |
| V-4 | Pool, timeout, caps, and command paths still work | Runtime integration tests | worker suite | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Durable idempotency or retry across worker restarts.
- Request cancellation needs graceful worker-side handling.
- Cache eviction policy needs persistence or metrics.
- Automatic retry policy is introduced with explicit idempotency classes.

## Rollback

Remove id-addressed calls, `cancel`, and the worker cache; restore pool-wide
cancellation and execute every request. No event or bundle migration is
required.
