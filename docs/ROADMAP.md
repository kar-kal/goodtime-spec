# Roadmap and stage gates

The roadmap is a sequence of falsifiable gates, not a feature wish list.

## Gate 0 — Native foundation (passed)

- Rust workspace and single binary.
- Nexus declarations and hash-chained facts.
- Atomic store, recovery and optimistic concurrency.
- Code + Docs vertical slice.
- Independent review and delivery.

Exit evidence: `./tools/verify.sh`, release build, integration tests.

## Gate 1 — Evidence law (next)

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

## Gate 2 — Authority and lifecycle

- Typed single-use capabilities.
- Exact approval challenges.
- Child session lifecycle, cancellation and timeout.
- Strict dual review, escalation, plan revision and cycle close.
- Idempotent mutations.

Exit evidence: replay, wrong-actor, wrong-scope, partial-failure and cancellation
tests.

No-go: a role can exceed its authority or a retry duplicates a fact.

## Gate 3 — Proof infrastructure

- Content-addressed evidence artifacts.
- Merkle snapshots and independent verification mode.
- Deterministic replay and projection versioning.
- Real process-crash fault injection.

Exit evidence: independent verifier reproduces delivery verdicts from exported
facts; crash matrix leaves recoverable or explicitly terminal states.

No-go: verification requires trusting the same process that produced the claim.

## Gate 4 — Platform neutrality

- Versioned host protocol and broker.
- OpenCode reference adapter.
- Sandboxed or replaceable execution backends.
- Third-party assurance providers.

Exit evidence: two platforms execute the same policy without policy duplication;
live conformance suite passes.

No-go: adding a platform requires changing workflow rules.
