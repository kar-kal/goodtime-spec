# ADR-0038: Cross-process bounded capability grants and host capability negotiation

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`CapabilityRegistry` currently stores single-use capability tokens only in
process-local memory without expiration or explicit revocation. That blocks
multi-process broker restarts and external worker processes from consuming
issued grants. Additionally, `gts-broker` needs explicit capability negotiation
for parallel isolated `worktree` execution so hosts lacking isolation support
fail closed instead of mutating a shared workspace.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Durable file-backed `CapabilityRegistry` with TTL & revocation + `host.capabilities`/`host.worktree` negotiation | Survives process replacement, bounds grant lifetime, enforces fail-closed host isolation | Atomic grant file IO when durable store is enabled | Chosen |
| Keep process-local memory tokens forever | Zero IO | Tokens lost on broker/process restart; cannot span worker processes | Rejected |
| Unsigned static bearer tokens in environment variables | Simple | Violates exact single-use, actor-bound, and TTL-bounded capability law | Rejected |

## Decision

Extend `gts-capability` with:
1. Optional TTL expiration (`expires_at_unix`) and explicit `revoke(token)`
   returning `CapabilityError::Expired` or `CapabilityError::Revoked`.
2. Optional durable JSON grant store (`CapabilityRegistry::open(path)`) using
   atomic write-and-rename so issued tokens survive process replacement while
   preserving single-use and RAII rollback semantics.

Extend `gts-host-protocol` and `gts-broker` with:
1. `CAP_HOST_CAPABILITIES` (`capability.issue` with TTL, `capability.revoke`)
   for broker-mediated cross-process grants.
2. `CAP_HOST_WORKTREE` and optional `worktree` field on `SpawnParams`: spawning
   a parallel isolated worker without negotiating `host.worktree` fails closed.

## Assumptions

- A1: Local host clocks are monotonic enough for coarse-grained TTL bounds in seconds.
- A2: The durable grant file resides inside `.goodtime/` and is excluded from workspace tree hashing.

## Consequences

- Positive: capability tokens can cross process boundaries and expire or be revoked cleanly.
- Positive: hosts cannot silently ignore `worktree` isolation requests.
- Negative: durable grant persistence adds one atomic file write per grant mutation when enabled.
- Risk: unrevoked tokens remain valid until consumed or `expires_at_unix` elapses.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Durable grants survive process replacement and remain single-use | Unit test | capability durability tests | PASS |
| V-2 | Expired and revoked tokens fail closed | Unit tests | capability TTL/revocation tests | PASS |
| V-3 | Broker enforces `host.capabilities` and fails closed when `worktree` is unnegotiated | Broker tests | broker negotiation tests | PASS |
| V-4 | Existing workspace checks remain green | Full verification | clippy and workspace tests | PASS |

## Revisit triggers

- Remote network workers require asymmetric/HMAC-signed stateless tokens instead of a shared `.goodtime/` grant file.
- Full `git worktree` merge-and-reverify orchestration is added to `gts-app`.

## Rollback

Revert durable grant persistence, TTL/revocation fields, and `host.capabilities` /
`host.worktree` negotiation; keep in-memory `CapabilityRegistry::default()`.
