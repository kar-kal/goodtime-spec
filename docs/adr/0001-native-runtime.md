# ADR-0001: Native runtime

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

The product must combine workflow orchestration and software assurance without
creating two competing sources of truth. An adapter that shells out to existing
tools would duplicate policy, transactions, identity and evidence semantics.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Native unified runtime | One policy, one transaction, one fact model | Higher initial implementation cost | Chosen |
| Adapter over goodtime-go and specd | Fast prototype | Double state, lock ordering, stale translation, duplicated policy | Rejected |
| Fork one tool and bolt on the other | Reuse code | Inherits incompatible assumptions and history | Rejected |

## Decision

Implement a new Rust runtime. Workflow, assurance, authorization, storage and
delivery share one application core and one binary. External programs may be
evidence producers, never workflow authorities.

## Assumptions

- A1: The core domain can be modeled without platform-specific session types.
- A2: Evidence producer contracts can remain narrower than workflow policy.
- A3: A modular monolith can preserve boundaries as the runtime grows.

## Consequences

- Positive: consistent exit semantics, atomic facts, no cross-tool lock order.
- Negative: slower initial feature parity; all core invariants must be owned here.
- Risk: the core may grow into a monolith unless dependency rules are tested.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | No external workflow CLI is invoked | Source scan and dependency review | architecture boundary test; Cargo.toml | PASS |
| V-2 | One binary compiles and ships skills independently of other tools | Release build | cargo build --release | PASS |
| V-3 | Core policy is not duplicated in adapters | Dependency direction test | gts-app dependency test | PASS |

## Revisit triggers

- A required capability cannot be expressed without platform-specific policy.
- External tools begin to own validation or delivery decisions.
- Dependency direction tests fail repeatedly.

## Rollback

Keep the native core. Replace only an internal adapter or evidence provider.
Do not move workflow authority back to an external CLI.
