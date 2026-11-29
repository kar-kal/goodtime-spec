# ADR-0005: Separate workflow and assurance projections

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

A node can finish production while its evidence is stale. A single status field
would either lie or force unnecessary workflow rollback. Historical delivery and
current validity are different facts.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| WorkflowStatus + AssuranceStatus | Truthful history and current validity | Delivery must combine projections | Chosen |
| One mutable status | Simple UI | Conflates process with proof | Rejected |
| Reopen on every code change | Simple invalidation | Destroys useful history and increases friction | Rejected |

## Decision

Derive workflow status from workflow events and assurance status from current
tree, observations, semantic evidence and review. Delivery requires both.

## Assumptions

- A1: Evidence can be refreshed without changing declarations.
- A2: Historical delivery should remain visible after code changes.
- A3: Declaration changes are rarer and can require audited reopen.

## Consequences

- Positive: stale evidence blocks current delivery without erasing history.
- Negative: clients must understand two state dimensions.
- Risk: clients may display workflow PASS as overall success.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Workflow and evidence use different owners | Module dependency review | gts-workflow vs gts-evidence | PASS |
| V-2 | Stale code does not rewrite history | Integration test | stale refresh test | PASS |
| V-3 | Refresh restores current delivery without reopen | Integration test | stale refresh test | PASS |

## Revisit triggers

- Projection divergence cannot be explained by events.
- Clients repeatedly confuse workflow PASS with delivery OK.
- Reopen semantics become unavoidable for simple evidence refresh.

## Rollback

Keep the split. Add a combined read model or API view rather than merging stored
status.
