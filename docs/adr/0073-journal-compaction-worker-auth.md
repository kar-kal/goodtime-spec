# ADR-0073: Journal compaction and worker authentication

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0074 adds signed request and response identity.

## Context

The durable worker journal grew without bound, and any process that could start a
worker could submit execution requests. Long-running workers need bounded replay
state and a trust boundary between the authority and the worker process.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Compact old responses into expired markers and require a shared worker token | Bounded journal; replay stays fail-closed; simple authentication | Token distribution/rotation remains external | Chosen |
| Delete old responses without markers | Simple compaction | A replay could re-execute side effects | Rejected |
| Keep the journal unbounded | Full replay history | Disk growth | Rejected |
| Per-principal signed worker requests | Stronger identity | Larger identity/protocol change | Deferred |

## Decision

1. Add journal limits:
   - `--journal-max-entries` (default 4096)
   - `--journal-max-bytes` (default 256 MiB)
2. Compaction removes the oldest responses and writes `<id>.expired` containing
   the payload hash. A replay of an expired id fails closed instead of
   re-executing.
3. Started markers are never compacted automatically; an interrupted request
   remains fail-closed.
4. Add an optional `auth` field to `WorkerRequest`. `RemoteTestRunner` sends its
   configured token.
5. `gts-worker` reads `GTS_WORKER_TOKEN`; when set, every request must carry the
   same token or it is rejected before cache/journal/execution.
6. The CLI reads `GTS_WORKER_TOKEN` and configures the runner; the worker inherits
   or receives the same environment variable.
7. Tokens are not placed on the command line. The worker removes
   `GTS_WORKER_TOKEN` from its environment before executing any test or command,
   so child processes cannot inherit the secret.

## Assumptions

- A1: Expired markers are small enough to retain; response bodies are the growth
  concern.
- A2: A shared environment token is acceptable for local worker processes.
- A3: Replay guarantees apply within the retained journal window.

## Consequences

- Positive: Journal size is bounded without enabling duplicate side effects.
- Positive: Unauthorized workers/requests fail before execution.
- Positive: Token handling avoids command-line exposure.
- Negative: Expired ids cannot be replayed.
- Negative: Started markers can accumulate.
- Negative: Token rotation, per-principal auth, and remote distribution are open.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Compaction expires old ids without re-execution | Runtime integration test | `journal_compaction_expires_old_ids_instead_of_reexecuting` | PASS |
| V-2 | A matching token is accepted | Runtime integration test | `remote_worker_accepts_a_matching_auth_token` | PASS |
| V-3 | A missing token is rejected | Runtime integration test | `remote_worker_rejects_missing_auth_token` | PASS |
| V-4 | Journal replay and retry still work | Runtime integration tests | `remote_worker_replays_from_a_durable_journal_after_restart`; `remote_worker_retries_transport_failures_with_the_same_id` | PASS |
| V-5 | Test/command children do not inherit the worker token | Runtime integration test | `worker_token_is_not_inherited_by_command_children` | PASS |
| V-6 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Token rotation or per-principal worker identity.
- Journal power-loss durability evidence.
- Expired/started marker cleanup policy.
- Cross-host worker authentication.

## Rollback

Remove journal limits/compaction and the auth field/token check; restore an
unbounded journal and unauthenticated workers. No event or bundle migration is
required.
