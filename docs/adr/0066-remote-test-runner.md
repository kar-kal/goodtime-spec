# ADR-0066: Remote test runner and worker protocol

- Status: superseded by ADR-0121
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0067 adds remote command execution.

## Context

`TestRunner` made observation execution replaceable, but the only implementation
was `LocalTestRunner`. The execution plane still had no way to run a test in a
separate worker process. Remote execution needs a typed request/response boundary
that carries the run graph, test identity, workspace reference, and the resulting
observation.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add a stdio JSON worker protocol and a `RemoteTestRunner` | Real process boundary; reuses `TestRunner`; typed observations; testable without network | Per-request process; no command execution yet | Chosen |
| Implement HTTP/gRPC transport now | Network-ready | Large dependency and authentication surface before the worker contract is stable | Deferred |
| Keep only local execution | No new surface | No remote execution plane | Rejected |
| Move the whole kernel into the worker | Full remote authority | Wrong boundary; authority must stay local | Rejected |

## Decision

1. Add `goodtime-spec.worker/v1` with:
   - `WorkerRequest { run_id, graph, test_id, workspace }`
   - `WorkerResponse { ok, observation, error }`
2. Add the `gts-worker` binary in `gts-runtime`; it reads one request line, calls
   `gts-evidence::run_test`, and writes one typed response line.
3. Add `RemoteTestRunner`, implementing `TestRunner::run_test` by spawning the
   worker command, writing the request, reading the response, and verifying the
   protocol.
4. Add a global CLI `--worker-command <path>` that injects `RemoteTestRunner` into the
   application for observation and red evidence.
5. Keep `run_command` unsupported in the remote runner for now; semantic gates
   and effect execution remain local until a command response contract exists.
6. The worker executes the test with the test's own timeout. Transport-level
   timeouts, retries, and long-lived workers are follow-ups.

## Assumptions

- A1: The worker receives a serialized graph and can resolve the test declaration
  without reading local declarations.
- A2: The workspace path is meaningful to the worker; a network worker will need
  a workspace handle instead.
- A3: One request per process is sufficient for the first execution-plane slice.

## Consequences

- Positive: Observations can come from a separate worker process through a typed
  contract.
- Positive: The kernel remains unaware of transport details.
- Positive: The worker reuses the same `run_test` evidence logic.
- Negative: Per-request spawn overhead and no transport timeout.
- Negative: Command execution, streaming output, retries, and authentication are
  not covered.
- Negative: The worker path and workspace are local-process assumptions.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A remote worker returns a typed observation | Runtime integration test | `remote_worker_returns_a_typed_observation` | PASS |
| V-2 | Worker errors are surfaced as runner errors | Runtime integration test | `remote_worker_errors_are_reported` | PASS |
| V-3 | The CLI can inject a worker runner | Build and CLI wiring | `--worker-command` path in `gts-runtime::cli` | PASS |
| V-4 | Local execution remains the default | Full workspace suite | `cargo test --workspace` | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Command execution needs a remote contract.
- Workers become long-lived or pooled.
- Network transport, authentication, or workspace handles are required.
- Output streaming or retry policy is introduced.

## Rollback

Remove the worker module, binary, CLI flag, and runtime tests; restore
`LocalTestRunner` as the only implementation. No event or bundle migration is
required.
