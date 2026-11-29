# ADR-0013: Execution policy is a versioned run declaration

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Custom runners and external tests can execute arbitrary commands or represent
non-local evidence. They must be default-deny, project-local, and changeable only
by trusted meta/operator actors. A second mutable policy file would complicate
atomic commits and create another source of truth.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Execution policy inside run.nexus | One graph, one transaction, project-local, portable | Policy changes rewrite the declaration file | Chosen |
| Separate constitution file | Independently versioned policy | Second mutable truth and cross-file transaction | Rejected |
| Global/user configuration | Convenient defaults | Not portable; weak project authority | Rejected |
| Code-only constants | Simple | Cannot be governed per run | Rejected |

## Decision

Add a default-deny `ExecutionPolicy` to the run declaration with
`allow_custom_runner`, `allow_external_tests`, and `require_test_file`.
Only meta/operator may change it. Graph validation rejects bindings that violate
the current policy. Missing policy declarations deserialize to safe defaults and
are materialized on the next commit.

## Assumptions

- A1: Policy belongs to the run, not the machine or user.
- A2: Meta/operator are trusted policy authorities in the current stage.
- A3: Rewriting the declaration is acceptable before typed capabilities land.
- A4: Existing pre-policy runs should fail closed rather than inherit permissions.

## Consequences

- Positive: atomic policy/test validation, portable runs, safe defaults.
- Negative: policy history is not yet a first-class event stream.
- Risk: users may expect custom runners to work without explicit opt-in.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Custom and external are denied by default | Integration tests | policy tests | PASS |
| V-2 | Meta can enable and use a custom runner | Integration test | policy test | PASS |
| V-3 | Object/review cannot change policy | Capability test | policy test | PASS |
| V-4 | Disabling a permission with existing bindings rejects atomically | Integration test | policy test | PASS |
| V-5 | require_test_file=false permits file-less bindings | Integration test | policy test | PASS |
| V-6 | Missing policy defaults deny and roundtrips safely | Nexus test | policy roundtrip | PASS |
| V-7 | Status exposes current policy | Status test | policy status test | PASS |

## Revisit triggers

- Policy audit history becomes required for compliance.
- Typed capabilities replace broad meta/operator authority.
- Cross-run shared policy is needed without duplicating declarations.

## Rollback

Keep the policy fields and default-deny behavior. Add policy-change events or a
project inheritance layer; do not move authority to global configuration.
