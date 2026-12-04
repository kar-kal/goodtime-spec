# ADR-0067: Remote command execution contract

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0068 adds a persistent connection and transport timeout.

## Context

ADR-0066 added a remote test runner but `run_command` was unsupported, so
semantic gates and effect execution could not use a worker. Those paths need an
exit code, truncation state, and the SHA-256 of combined stdout/stderr; they also
store the combined output as an artifact.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Return combined output bytes as hex plus a hash | Preserves current artifact semantics; bounded by existing 1 MiB per-stream output cap | Hex doubles transport size | Chosen |
| Return only the hash | Smallest response | Cannot store the output artifact; breaks bundle verification | Rejected |
| Return separate stdout/stderr byte arrays in JSON | Simple mapping | Much larger JSON than hex | Rejected |
| Stream command output | Best for large output | Needs framing and changes the bounded-capture model | Deferred |

## Decision

1. Replace the single worker request shape with a tagged enum:
   - `test { run_id, graph, test_id, workspace }`
   - `command { argv, workspace, timeout_secs }`
2. Add `WorkerCommandOutput { exit_code, output_hex, output_truncated, output_sha256 }`.
3. The worker runs `gts-evidence::run_command`, concatenates stdout then stderr,
   hex-encodes the bytes, and returns their SHA-256.
4. `RemoteTestRunner::run_command` decodes the hex, rehashes it, and returns a
   `CommandOutput` with `output_sha256: Some(hash)`.
5. Add `CommandOutput::combined_sha256()`; kernel semantic and effect paths use it
   instead of recomputing from stdout/stderr. Local output still computes the
   same hash from bytes.
6. Keep the existing bounded command capture (1 MiB per stream) and test timeout.
   Transport-level timeouts and streaming are follow-ups.

## Assumptions

- A1: Combined stdout+stderr is the artifact and hash identity.
- A2: Hex transport overhead is acceptable under the 1 MiB per-stream cap.
- A3: A worker executes commands in the same workspace path model as tests.

## Consequences

- Positive: Semantic gates and effects can run through a remote worker.
- Positive: Output artifacts and bundle hashes remain consistent with local runs.
- Positive: Remote output is rehashed by the client before use.
- Negative: Hex doubles output payload size.
- Negative: Output is buffered, not streamed.
- Negative: No transport timeout or retry around the worker process.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Remote command output and hash are returned | Runtime integration test | `remote_worker_returns_command_output_and_hash` | PASS |
| V-2 | Remote command errors are surfaced | Runtime integration test | `remote_worker_command_errors_are_reported` | PASS |
| V-3 | Local command output keeps the same combined hash | Full workspace suite | `cargo test --workspace` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Command output exceeds the bounded capture.
- Streaming or incremental output is required.
- Transport timeouts, retries, or cancellation are introduced.
- Worker and workspace move to different hosts.

## Rollback

Remove `WorkerRequestKind`, `WorkerCommandOutput`, and `run_command` support;
restore the test-only request shape and local-only semantic/effect execution. No
event or bundle migration is required.
