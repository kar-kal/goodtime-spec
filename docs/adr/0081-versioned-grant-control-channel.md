# ADR-0081: Versioned grant control channel with fail-closed disconnect

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

Grants were installed at runner construction or polled through a closure. Neither
path carries a version, an acknowledgement, or a disconnect signal, so a remote
authority cannot know whether a revocation reached the runner, and a broken
control path can leave stale grants active. Gate 10B needs an explicit control
channel with version ordering and fail-closed behavior.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Versioned in-process control channel with ACKs | Explicit delivery, ordering, fail-closed semantics; no new transport yet | Not usable across hosts until a transport adapter exists | Chosen |
| Keep polling `grant_source` | No new API | No ACK, no version, revocation can lag indefinitely | Rejected as the control path |
| Build a network listener now | True cross-host channel | Needs framing, authentication, reconnect, and deployment policy | Deferred |
| Rely on worker request signatures only | No control state | A revoked grant still authorizes until the next poll | Rejected |

## Decision

1. Add `ControlAuthority` / `ControlUpdate` / `ControlAck`.
   - `ControlAuthority::push` increments a monotonic version, sends the full
     grant set, and waits for an ACK.
   - The ACK carries the version, success, and an error string.
2. Add `RemoteTestRunner::with_control_channel(receiver)`.
   - The runner applies pushed grants and records the applied version.
   - Until the first successful update the runner is disconnected.
   - While a channel is required and disconnected, every call fails with
     `worker control channel is disconnected`.
   - Losing the sender, or applying an invalid update, marks the runner
     disconnected and cancels in-flight requests.
3. Reject updates whose version is not newer than the applied version.
   A rejected replay leaves the current grants and connection intact.
4. Pin pushed grants to the configured authority key when one is present.
   A grant signed by another issuer is rejected.
5. Select a matching grant for a request only when all matching grants share
   one worker key and that key is trusted; the grant id then travels in the
   request and receipt. Runtime receipt verification also requires the grant to
   be present, active, in scope, and bound to the receipt worker key.
6. The channel is an in-process `std::sync::mpsc` contract in this slice.
   A transport adapter can carry the same update/ACK messages later.

## Assumptions

- A1: The authority process and runner share a process boundary in this slice.
- A2: A full grant-set replacement is small enough to send per update.
- A3: A 5 second ACK timeout is acceptable for local control updates.

## Consequences

- Positive: Revocation has an explicit acknowledgement and a version.
- Positive: A disconnected or failed control path refuses execution.
- Positive: Replayed control updates cannot roll grants back.
- Positive: Grant ids now reach receipts when a single worker grant matches.
- Negative: No cross-host transport, reconnect, or persistence yet.
- Negative: The ACK timeout is fixed.
- Negative: Multiple grants with different worker keys leave receipts unscoped.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A pushed grant is applied, acknowledged, and bound into a receipt | Runtime integration test | `control_channel_pushes_signed_grants_and_receipts_bind_the_grant` | PASS |
| V-2 | A pushed revocation blocks later requests | Runtime integration test | `control_channel_revocation_blocks_later_requests` | PASS |
| V-3 | A disconnected control channel fails closed | Runtime integration test | `control_channel_disconnect_fails_closed` | PASS |
| V-4 | A tampered grant is rejected and disconnects the runner | Runtime integration test | `control_channel_rejects_a_tampered_grant` | PASS |
| V-5 | A replayed version is rejected without changing state | Runtime integration test | `control_channel_rejects_a_replayed_version` | PASS |
| V-6 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Transport-backed control channel with reconnect and authentication.
- Persisted grant versions across runner restarts.
- Multiple worker grants with distinct keys per runner.
- Configurable ACK timeouts and backpressure.

## Rollback

Remove the control types and `with_control_channel`; runners fall back to
`with_worker_grant` and `with_grant_source`. No event or bundle migration is
required.
