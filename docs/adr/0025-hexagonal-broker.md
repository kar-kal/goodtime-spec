# ADR-0025: Hexagonal core with an optional host broker

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Gate 4 needs platform neutrality without turning plugins into the policy owner.
The core must remain embeddable and CLI-only, while external-language platforms
need a stable process boundary.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Rust core + ports + optional broker + thin plugins | Local simplicity and cross-language neutrality | More layering and protocol work | Chosen |
| Plugin-only architecture | Flexible shell | Policy fragmentation and process overhead | Rejected |
| Rust trait only | Clean in-process design | Excludes TypeScript and other hosts | Rejected |
| Direct OpenCode SDK in core | Fast first adapter | Permanent platform coupling | Rejected |

## Decision

Keep workflow, evidence, authority, and proof policy in Rust application crates.
Extract narrow ports for host lifecycle, approval, evidence execution, storage,
artifacts, clock, and notification. Provide a first-class local CLI composition.
Add an optional long-lived broker for out-of-process platforms; plugins own only
platform capabilities. Gate 4 acceptance combines architecture-boundary tests,
fake-platform contract tests, and one real reference adapter; a second real
platform is not required.

## Assumptions

- A1: Most policy can remain synchronous and deterministic.
- A2: External platforms can speak a versioned local protocol.
- A3: CLI operation never requires a plugin.
- A4: Ports can be introduced incrementally without changing stored schemas.

## Consequences

- Positive: platform support does not require core policy changes.
- Negative: more crates and a compatibility surface.
- Risk: ports can become leaky abstractions if platform types enter the core.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Core has no OpenCode dependency | Architecture test | existing architecture tests | PASS |
| V-2 | CLI works without broker or plugin | Existing suite | full suite | PASS |
| V-3 | Fake platform drives lifecycle through broker | Contract test | broker tests | PASS |
| V-4 | Broker delegates policy to application core | Dependency review | gts-broker imports | PASS |
| V-5 | Plugin capabilities are negotiated and fail closed | Protocol test | broker tests | PASS |
| V-6 | Adding a platform requires no core policy change | Architecture and fake/local parity review | architecture tests; broker tests; OpenCode source scan and live conformance | PASS |

## Revisit triggers

- Ports leak platform-specific types.
- Broker latency dominates local workflows.
- A platform cannot express required capabilities safely.

## Rollback

Disable the broker and keep the local CLI/core path. Do not move policy into a
platform adapter.
