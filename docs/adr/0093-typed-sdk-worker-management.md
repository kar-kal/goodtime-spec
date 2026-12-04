# ADR-0093: Typed SDK and broker worker management

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

The broker exposed a stringly typed `app.invoke` command surface, and worker
enrollment, revocation, registry, and audit were only reachable through the
Rust API or CLI. External plugins had no typed client and no worker-management
methods. Gate 13 needs a product-facing command API without duplicating policy
outside the broker.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add typed SDK methods over `app.invoke` and broker worker commands | Reuses broker authorization, capabilities, and idempotency; one policy path | Broker still parses JSON args internally | Chosen |
| Build a separate SDK that calls `App` directly | Strong typing end to end | Bypasses broker capabilities, sessions, and replay protection | Rejected |
| Add a new RPC method per command | Explicit protocol | Large protocol surface and duplicate dispatch | Deferred |
| Keep CLI only | No new code | No embeddable or plugin-facing API | Rejected |

## Decision

1. Add `CAP_HOST_WORKERS` (`host.workers`) and require it for
   `worker.enroll` and `worker.revoke`.
2. Extend `app.invoke` with:
   - `worker.enroll` -> `{grant, event}`
   - `worker.revoke` -> event
   - `workers` -> `WorkerRegistryReport`
   - `audit` -> `AuditReport`
3. Add `gts_runtime::sdk`:
   - `Transport` trait
   - `InProcessTransport` over `Broker`
   - `FrameTransport` over the versioned host framing
   - `Client` with typed `init`, `worker_enroll`, `worker_revoke`,
     `worker_registry`, `audit`, `rotate_authority`, and generic `invoke`
   - request-id checks and explicit RPC/decode errors
4. Derive `Deserialize` on registry, audit, and worker request/health types so
   SDK results are typed rather than raw JSON.
5. `FrameTransport` enforces `MAX_FRAME_BYTES` and newline framing; it can be
   used with sockets, pipes, or a process stdio pair.
6. Keep the CLI unchanged; a later slice can share the typed command layer
   with the CLI and broker internals.

## Assumptions

- A1: The host JSON-RPC protocol remains the external command transport.
- A2: Broker capabilities and actor roles remain the authorization boundary.
- A3: Callers initialize the broker and select capabilities explicitly.

## Consequences

- Positive: Plugins and tools get a typed worker-management API.
- Positive: Forbidden worker mutations fail with a capability error.
- Positive: The SDK works in-process and over a real framed socket.
- Negative: Broker args are still validated as JSON internally.
- Negative: Only worker management, audit, and authority rotation are typed
  in this slice.
- Negative: No HTTP transport, retries, or generated client bindings.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | SDK drives enrollment, registry, audit, revocation, and rotation | Runtime integration test | `sdk_drives_worker_management_and_audit` | PASS |
| V-2 | Worker mutations require `host.workers` | Runtime integration test | `sdk_requires_the_worker_management_capability` | PASS |
| V-3 | SDK works over the real host framing | Unix-socket integration test | `sdk_speaks_the_host_protocol_over_a_socket` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Sharing the typed command layer with the CLI.
- Generated SDK bindings or an HTTP transport.
- Additional typed commands beyond worker management and audit.
- Authentication and transport security for non-local SDK clients.

## Rollback

Remove the SDK module, `CAP_HOST_WORKERS`, and the new broker commands. The
existing `app.invoke` commands and CLI behavior are unchanged.
