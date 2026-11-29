# ADR-0010: Default evidence scope excludes runtime and review artifacts

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

If workflow state, review reports or build output enter the code evidence tree,
writing evidence invalidates itself. If exclusions are too broad, real code can
be hidden from freshness checks.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Safe default excludes plus future config | Works out of the box, avoids self-invalidation | Hardcoded initial scope | Chosen |
| Include everything | Simple | Runtime artifacts constantly stale evidence | Rejected |
| User-defined scope only | Flexible | Unsafe defaults and easy mistakes | Rejected |

## Decision

Exclude `.goodtime`, lock files, reviews, build output and common caches by
default. Require semantic reports to live outside the evidence scope. Add safe
configuration in Gate 1.

## Assumptions

- A1: Most projects use conventional review and output directories.
- A2: Generated code can be re-added explicitly later.
- A3. Review artifacts are not code evidence.

## Consequences

- Positive: evidence generation does not invalidate itself.
- Negative: unconventional layouts require configuration.
- Risk: a real dependency under an excluded directory may be missed.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Review report does not stale code evidence | Code vertical slice | integration test | PASS |
| V-2 | Semantic report outside scope is required | Rejection test | semantic record path check | PASS |
| V-3 | Runtime lock is excluded | Tree snapshot test | tree digest test | PASS |

## Revisit triggers

- Users cannot represent required generated dependencies.
- Excluded code causes a false green delivery.
- Configurable scope introduces safety regressions.

## Rollback

Keep safety exclusions. Add narrow include rules with validation; never allow
runtime state to become code evidence.
