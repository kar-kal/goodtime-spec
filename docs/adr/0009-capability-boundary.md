# ADR-0009: Role and capability authorization boundary

- Status: accepted
- Date: 2026-11-29
- Validation: OPEN

## Context

Future agents will act concurrently with different authority. Role checks are a
necessary first boundary but cannot bind a grant to an exact run, node, round,
tree or payload.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Role checks now, typed capabilities next | Incremental safety | Temporary replay and scope gaps | Chosen |
| Full capability system before vertical slice | Strong security early | Slower proof of core value | Deferred |
| Trusted local sessions only | Simple | Not suitable for future multi-agent use | Rejected |

## Decision

Start with explicit actor roles enforced in the application layer. Gate 2 replaces
broad role authority with single-use typed capabilities bound to exact requests.

## Assumptions

- A1: Early use is trusted local operation.
- A2: Role checks can be migrated without changing the fact model.
- A3: Capabilities can reference events without storing secrets in the graph.

## Consequences

- Positive: object self-certification is already blocked.
- Negative: current approvals are not yet single-use or payload-bound.
- Risk: users may overestimate current security guarantees.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Object cannot review or observe | Capability tests | gts-capability tests | PASS |
| V-2 | Wrong actor cannot mutate declarations | Role tests | existing suite | PASS |
| V-3 | Capability replay is rejected | Single-use registry | not implemented | OPEN |
| V-4 | Approval binds exact payload | Approval challenge tests | not implemented | OPEN |

## Revisit triggers

- Untrusted agents or remote workers are introduced.
- A role can perform an action outside its intended scope.
- Approval or evidence replay becomes possible.

## Rollback

Disable remote or untrusted execution. Keep local operator mode explicit until
capability enforcement is complete.
