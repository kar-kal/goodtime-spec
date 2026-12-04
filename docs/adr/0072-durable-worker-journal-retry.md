# ADR-0072: Durable worker journal and retry policy

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0073 adds journal compaction and worker authentication.

## Context

ADR-0071 added idempotent replay only in worker memory. Restarting a worker lost
the cache, so a retry could execute side effects twice. Automatic retry was
disabled for that reason. A durable journal plus a fail-closed "started" marker
can make retries safe across worker restarts.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Persist responses and started markers in a journal directory | Replay survives restart; prevents duplicate execution after an interrupted request | Journal files and lifecycle | Chosen |
| In-memory cache only | No disk | No restart safety | Rejected |
| Retry without durable state | Simpler | Duplicate side effects | Rejected |
| Full database or log service | Stronger concurrency and compaction | New dependency and operational surface | Deferred |

## Decision

1. `gts-worker --journal-dir <path>` enables a durable journal.
2. For each request:
   - response file `<id>.response.json` stores payload hash and response;
   - started file `<id>.started` stores the payload hash before execution.
3. Lookup order:
   - response with matching payload → return cached response;
   - started without response → fail closed, do not re-execute;
   - payload mismatch → fail.
4. After execution, write the response atomically and remove the started marker.
5. `RemoteTestRunner::with_retries(n)` retries only **transport** failures
   (timeout, disconnect, write/read errors) using the same request id. Worker
   protocol/response errors are not retried.
6. Retries default to 0; CLI `--worker-retries` configures them. `--worker-journal`
   passes the journal directory to `gts-worker`.
7. Journal growth and compaction are not yet bounded; the journal must be placed
   outside the evidence scope to avoid changing the workspace tree.

## Assumptions

- A1: A started marker without a response means execution may have occurred, so
  replay is unsafe.
- A2: Response and started files are written before the response is returned.
- A3: Journal concurrency is limited to multiple workers writing distinct ids;
  a same-id concurrent or interrupted request fails closed on its started
  marker.

## Consequences

- Positive: Idempotent replay survives worker restarts.
- Positive: Interrupted requests fail closed instead of re-executing.
- Positive: Transport retries reuse the same id and are safe with the journal.
- Negative: Journal files grow without compaction.
- Negative: Response and started writes are not a single transaction.
- Negative: No cross-host journal sharing or authentication.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Durable replay survives worker restart | Runtime integration test | `remote_worker_replays_from_a_durable_journal_after_restart` | PASS |
| V-2 | Transport failures retry with the same id | Runtime integration test | `remote_worker_retries_transport_failures_with_the_same_id` | PASS |
| V-3 | In-memory replay and id misuse checks still work | Runtime integration tests | `remote_worker_replays_a_request_id_without_reexecution`; `remote_worker_rejects_id_reuse_with_a_different_payload` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Journal compaction, retention, or size limits.
- Power-loss durability evidence is required.
- Cross-host or multi-tenant journals.
- Automatic retry policy for specific idempotency classes.

## Rollback

Remove the journal directory option, started markers, and retry loop; restore
in-memory replay and no automatic retry. No event or bundle migration is
required.
