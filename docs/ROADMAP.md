# Roadmap and stage gates

The roadmap is a sequence of falsifiable gates, not a feature wish list.

## Gate 0 — Native foundation (passed)

- Rust workspace and single binary.
- Nexus declarations and hash-chained facts.
- Atomic store, recovery and optimistic concurrency.
- Code + Docs vertical slice.
- Independent review and delivery.

Exit evidence: `./tools/verify.sh`, release build, integration tests.

## Gate 1 — Evidence law (passed)

- Semantic survivor dispositions and review retention (implemented; new-measurement inheritance remains deferred).
- Observed versus attested provenance (implemented).
- Custom/external runner constitution (implemented).
- Evidence scope configuration (implemented).
- Report/next/doctor diagnostics (implemented).
- Schema migration contract (implemented; Gate 1 complete).

Exit evidence: adversarial evidence tests, migration roundtrips, provenance
checks, and decision audit.

No-go: evidence can be forged, stale, or silently narrowed without a failing
check.

## Gate 2 — Authority and lifecycle (passed)

- Typed single-use capabilities (implemented).
- Exact approval challenges (implemented).
- Logical child session lifecycle, cancellation and timeout (implemented; OS process control deferred to Gate 4).
- Strict dual review, escalation, plan revision and cycle close (implemented).
- Idempotent mutations (implemented).

Exit evidence: replay, wrong-actor, wrong-scope, partial-failure and cancellation
tests.

No-go: a role can exceed its authority or a retry duplicates a fact.

## Gate 3 — Proof infrastructure (passed)

- Content-addressed evidence artifacts (implemented).
- Merkle snapshots and independent verification bundles (implemented).
- Deterministic replay and projection versioning (implemented).
- Real process-crash fault injection (implemented for process exit; power-loss remains open).

Exit evidence: independent verifier reproduces delivery verdicts from exported
facts; crash matrix leaves recoverable or explicitly terminal states.

No-go: verification requires trusting the same process that produced the claim.

## Gate 4 — Platform neutrality (in progress)

### Gate 4A — Protocol and broker (passed)

- Platform-neutral ports (implemented).
- Versioned stdio host protocol and broker (implemented).
- Capability negotiation, idempotency, session lifecycle and approval bridge (implemented).
- Fake platform and plugin-host process contract tests (implemented).

### Gate 4B — OpenCode reference adapter (passed)

- Thin TypeScript plugin over the Rust broker (implemented).
- Real child session spawn/wait/cancel and canonical workspace binding (implemented).
- Permission, exact approval, report attestation and opt-in evidence callbacks (implemented).
- Live OpenCode 2.4.2 conformance with an isolated local mock provider (implemented).

Exit evidence: adapter typecheck and unit tests, real Rust broker lifecycle tests,
`npm run test:live`, and `./tools/verify.sh`.

### Gate 4C — Execution backends and assurance providers (next)

- Replaceable local/remote execution.
- Third-party evidence providers.
- Sandbox or signing if required by the threat model.

Exit evidence: two platforms execute the same policy without policy duplication;
live conformance suite passes.

No-go: adding a platform requires changing workflow rules.
