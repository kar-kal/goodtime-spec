# ADR-0006: Tree-bound evidence freshness

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

A passing test is historical. It says nothing about code changed afterward.
Freshness must be decided by content, not timestamps, filenames or git status.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Content tree digest | Deterministic, language-neutral | Hashing cost and scope policy | Chosen |
| Timestamp invalidation | Cheap | False positives and clock dependence | Rejected |
| Git commit only | Simple | Misses uncommitted and untracked code | Rejected |
| Trust user declaration | Flexible | Evidence can silently go stale | Rejected |

## Decision

Bind observations and semantic evidence to a deterministic workspace tree
snapshot. Inside git, include tracked and untracked-not-ignored files; outside
git, walk deterministically. Exclude runtime state, review artifacts and build
output.

## Assumptions

- A1: Content changes are the primary freshness dimension.
- A2: Default excludes cover common generated artifacts.
- A3: Git and no-git snapshots can share one digest contract.

## Consequences

- Positive: stale evidence cannot authorize current delivery.
- Negative: large repositories pay hashing cost; scope mistakes can invalidate or hide evidence.
- Risk: smudge filters and submodules need explicit policy.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Content change changes digest | Unit test | tree digest test | PASS |
| V-2 | Stale observation blocks delivery | Integration test | stale refresh test | PASS |
| V-3 | Review reports do not invalidate code evidence | Vertical slice | Code integration test | PASS |

## Revisit triggers

- Hashing dominates runtime on realistic repositories.
- Users cannot express required generated dependencies safely.
- Git canonicalization differs from actual runtime bytes in a harmful way.

## Rollback

Keep content anchoring. Optimize with git-vouched hashes, manifests or incremental
snapshots; do not fall back to timestamps.
