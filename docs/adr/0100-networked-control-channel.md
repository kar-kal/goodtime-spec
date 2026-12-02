# ADR-0100: Networked control channel with HMAC and reconnect

- Status: superseded by ADR-0111
- Date: 2026-12-02
- Validation: PASS

## Context

The versioned grant control channel was an in-process `mpsc` channel. Remote
workers on another host could not receive push revocations or grant updates.
Gate 15B requires a networked channel with authentication, version ACKs,
reconnect catch-up, and fail-closed disconnect behavior.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Length-delimited TCP JSON with HMAC challenge-response | Simple, testable, no TLS dependency; version/ACK semantics map directly | No transport encryption; trusted network required | Chosen |
| WebSocket + mTLS | Encryption and mutual auth | New TLS stack, certificate lifecycle, and deployment policy | Deferred |
| HTTP long-poll | Firewall-friendly | Higher latency and more server surface | Deferred |
| Keep in-process only | No network code | Remote revocation cannot reach a runner | Rejected |

## Decision

1. Add `ControlServer` and `NetworkControlClient` in `gts-runtime`.
2. Protocol frames: `Hello`, `Challenge`, `Authenticate`, `Snapshot`,
   `Update`, `Ack`, `Error`, newline-delimited JSON with a 1 MiB frame limit.
3. Authentication is HMAC-SHA256 over runner id, client nonce, server
   challenge, and applied version. The shared secret is never sent over the
   wire and comparison is constant-time.
4. Server pushes a full grant set with a monotonically increasing version and
   waits for every connected session to ACK that version.
5. Reconnect sends `applied_version`; the server returns a snapshot. Equal
   versions use a reconnect flag to refresh grants without regressing state.
6. On disconnect, the client sends a `disconnect` control event; the runner
   cancels active requests and refuses calls until a snapshot is applied.
7. The server keeps grants in memory; durable state is the authority event log.
8. TLS/mTLS is not included; deploy on a trusted network or add a TLS
   transport before exposing the port.

## Assumptions

- A1: The shared HMAC secret is distributed out of band.
- A2: A single authority owns the control server and version sequence.
- A3: One connection per runner id is sufficient.

## Consequences

- Positive: Push revocation reaches remote runners without polling.
- Positive: Version/ACK and reconnect catch-up are explicit.
- Positive: Wrong secrets and server loss fail closed.
- Negative: No transport encryption or mutual TLS yet.
- Negative: Grants are in memory on the server and re-sent on reconnect.
- Negative: No horizontal control-server coordination.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Versions push, ACK, disconnect, and reconnect catch up | Runtime integration test | `network_control_pushes_versions_and_reconnects` | PASS |
| V-2 | A wrong secret fails closed | Runtime integration test | `network_control_rejects_a_wrong_secret_and_fails_closed` | PASS |
| V-3 | Server loss fails closed | Runtime integration test | `network_control_stop_fails_closed` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- TLS/mTLS transport and certificate rotation.
- Multiple control servers or persistent versions.
- Per-runner secret rotation and audit.
- WebSocket or HTTP transport.

## Rollback

Remove `control_net`, the protocol frames, and the network tests; the in-process
control channel remains. No event or bundle format changes.
