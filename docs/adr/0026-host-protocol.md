# ADR-0026: Versioned NDJSON JSON-RPC host protocol

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

The broker needs a cross-language, local, long-lived protocol for spawn, wait,
cancel, notification, approval, attestation, and evidence callbacks.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| NDJSON JSON-RPC 2.0 over stdio | Local, cross-language, no listener, easy fake tests | Manual framing and cancellation semantics | Chosen |
| MCP as core protocol | Agent-native tool surface | Tool protocol is not a host lifecycle protocol | Rejected |
| gRPC | Strong contracts and streaming | Heavy local deployment and code generation | Rejected |
| HTTP/WebSocket | Familiar remote model | Unnecessary listener and security surface | Rejected |

## Decision

Use `goodtime-spec.host/v1` with newline-delimited JSON-RPC 2.0 frames over
stdio. Stdout carries protocol frames only. Frames are bounded, request ids are
monotonic within a peer, unsupported methods and capabilities fail closed, and
operation ids provide idempotent replay.

## Assumptions

- A1: Plugins are trusted local processes in v1.
- A2: Stdio is sufficient for local interactive hosts.
- A3: JSON-RPC ids can be used for request correlation, while operation ids bind logical mutations.
- A4: Protocol evolution can remain backward-compatible within v1.

## Consequences

- Positive: simple deployment and language-neutral adapters.
- Negative: no built-in remote transport or OS sandbox.
- Risk: malformed frames and cancellation races need strict tests.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Frames roundtrip deterministically | Unit test | protocol tests | PASS |
| V-2 | Oversized frames are rejected | Negative test | protocol test | PASS |
| V-3 | Version mismatch fails initialization | Broker test | broker test | PASS |
| V-4 | Unsupported method fails closed | Broker test | broker test | PASS |
| V-5 | Operation replay returns original response | Broker test | broker test | PASS |
| V-6 | Wrong actor/scope is rejected | Broker test | broker test | PASS |
| V-7 | EOF drains responses and terminates cleanly | Process test | broker test | PASS |

## Revisit triggers

- Remote plugins become required.
- Stdio backpressure or framing becomes a bottleneck.
- Adversarial plugin threat model requires signing or sandboxing.

## Rollback

Keep the protocol local and optional. Disable plugin-host rather than accepting
malformed or unverified requests.
