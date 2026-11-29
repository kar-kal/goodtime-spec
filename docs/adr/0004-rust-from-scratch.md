# ADR-0004: Rust from-scratch implementation

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

The runtime needs strong typing, predictable failure handling, cross-platform
file IO, a single distributable binary and long-lived protocol support. It must
also remain independent of existing product histories.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Rust from scratch | Typed capabilities, single binary, strong ecosystem | Slower iteration, compile cost | Chosen |
| Python from scratch | Fast iteration, close to specd | Weaker distribution and protocol story | Rejected |
| TypeScript from scratch | Easy OpenCode integration | Core storage and runtime require more dependencies | Rejected |
| Reuse goodtime-go code | Faster start | Coupled history and assumptions | Rejected |

## Decision

Use a Rust workspace with modular crates and one CLI binary. Reuse architectural
ideas, not source code or runtime dependencies.

## Assumptions

- A1: Compile-time cost is acceptable for a long-lived runtime.
- A2: Rust's async and IO ecosystem can support future hosts.
- A3: The team can maintain Rust expertise.

## Consequences

- Positive: typed domain contracts, release binary, strong Clippy gate.
- Negative: higher entry barrier and compile times.
- Risk: overuse of generics or async can obscure policy.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Workspace builds on stable Rust | cargo check/test | verify.sh | PASS |
| V-2 | Warnings are denied | Clippy | verify.sh | PASS |
| V-3 | Optimized binary builds | Release build | cargo build --release | PASS |

## Revisit triggers

- Build times or maintenance cost block stage delivery.
- A required platform cannot interoperate with the Rust core.
- Type abstraction hides policy instead of clarifying it.

## Rollback

Keep the Rust core and protocol. Replace a platform adapter, not the runtime,
unless measured evidence shows the language choice itself is the blocker.
