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

## Gate 4 — Platform neutrality (passed)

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

Exit evidence: architecture-boundary tests, fake-platform broker contracts,
adapter typecheck and unit tests, real Rust broker lifecycle tests,
`npm run test:live`, and `./tools/verify.sh`. One real reference platform is
sufficient; a second real platform is not an exit requirement.

No-go: adding a platform requires changing workflow rules.

## Gate 5 — Production hardening (in progress)

- Self-host a real milestone through `gts` declarations, roles, evidence, review, delivery, and bundle export (passed for Run 001-bounded-test-execution).
- Bound ordinary test execution with timeout and process-tree cancellation (implemented; Windows runtime CI remains open).
- Renew closed archived cycles in-place with exact capability and archive binding (implemented; real Run 003 created).
- Triage upstream dependency advisories and harden release packaging (plugin 2.4.3; 21 moderate findings from two upstream advisories; gaxios override documented).
- Extend durability evidence with synchronous Store checkpoint faults (implemented; exact old/new state recovery; power-loss remains open).
- Add explicit Ed25519 bundle signing with externally managed PKCS#8/SPKI keys (implemented; real Run 005).
- Add bundle-backed artifact retention with exact archive binding and atomic audited GC (implemented; real Run 006).
- Add deterministic streaming tar.gz bundles with bounded safe verification (implemented; real Run 006).
- Produce deterministic release candidates with SHA256SUMS, manifest, SBOM, and manual upload-only CI (implemented; real Run 007).
- Harden release source binding, staging, CycloneDX 1.5 validation, and signed manifests (implemented; real Run 008).

Exit evidence: a self-hosted run delivers and verifies independently; hung tests
terminate without committing evidence; release and dependency checks are recorded.

## Future work

- Replaceable local/remote execution backends.
- Third-party assurance providers.
- Sandbox or signing for higher-risk execution.
- Generic research/operation profiles.
- Additional real platform adapters when a concrete need appears.
