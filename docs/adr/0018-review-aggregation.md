# ADR-0018: Review aggregation is derived and strict profiles require distinct reviewers

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

A review event currently maps directly to node pass/fail. Strict profiles need
two independent reviewers, and re-review after evidence changes must not be
confused with duplicate review or stored status.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Fold reviews per node/round in workflow projection | One state machine, distinct reviewers, replayable | More projection state | Chosen |
| Store aggregate review status on node | Simple lookup | Second mutable truth | Rejected |
| CLI counts reviews before writing pass event | Local simplicity | Policy duplication and race | Rejected |

## Decision

Review events carry the tree digest. The workflow projection tracks distinct
reviewer sessions per node/round. Any fail keeps the node reviewing; pass requires
one reviewer for Light/Standard and two for Strict. Reviews are current only when
their tree matches the assessment tree.

## Assumptions

- A1: Reviewer session identity is stable within a run.
- A2: A failed review vetoes a round until retry.
- A3: Re-review on a new tree is allowed but does not multiply reviewer count.
- A4: Strict means two distinct reviewers, not two reports.

## Consequences

- Positive: strict profile is mechanical, no stored aggregate.
- Negative: clients must understand round-level review aggregation.
- Risk: session identity quality depends on the host adapter.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Standard passes after one review | Existing vertical slices | full suite | PASS |
| V-2 | Strict remains reviewing after one pass | Workflow test | strict review test | PASS |
| V-3 | Strict passes after two distinct reviewers | Workflow test | strict review test | PASS |
| V-4 | Duplicate reviewer does not increase count | App test | strict review test | PASS |
| V-5 | Any failed review vetoes the round | Workflow test | strict review test | PASS |
| V-6 | Stale-tree review blocks current delivery | Existing stale tests | assessment test | PASS |

## Revisit triggers

- Hosts cannot provide stable distinct reviewer identities.
- Review aggregation needs weighted or quorum policies.
- Round semantics become ambiguous under concurrent review.

## Rollback

Keep review events. Replace the aggregation policy; do not store review status on
nodes.
