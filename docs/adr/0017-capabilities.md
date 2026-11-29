# ADR-0017: Typed single-use capabilities with exact approval challenges

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Role checks cannot bind authority to an exact run, node, round, tree, test,
provider, gate, or payload. Gate 2 needs replay and cross-scope resistance while
keeping the local CLI usable across processes.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Process-local capability registry; local CLI auto-issues, adapters may pass tokens | Strong binding, single-use, no token persistence in graph | Tokens are process-local; trusted-peer boundary | Chosen |
| Persist raw tokens in run state | Cross-process tokens | Secret leakage and second mutable truth | Rejected |
| Deterministic tokens without a grant | Stateless verification | Replay and exact payload binding are weak | Rejected |
| Role-only checks | Simple | Cannot meet Gate 2 | Rejected |

## Decision

Add a typed capability registry with opaque random tokens, SHA-256 token storage,
exact actor/request equality, single-use consumption, and RAII reservation that
restores a capability if the mutation fails. Local CLI calls auto-issue a
capability in the same process. Platform adapters can request an explicit
approval challenge and pass the token/details to the mutation.

## Assumptions

- A1: The registry is an authorization boundary between trusted local peers, not an OS sandbox.
- A2: Explicit tokens are short-lived and process-local in Gate 2.
- A3: Failed commits must restore reserved capabilities.
- A4: Approval challenges bind gate, operation, scope, actor, and current tree.

## Consequences

- Positive: replay, wrong-actor, wrong-scope, and stale-tree approval are rejected.
- Negative: adapters must keep the same runtime instance or request capabilities through it.
- Risk: process-local tokens must not be presented as cross-machine credentials.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Token is single-use | Replay test | capability tests | PASS |
| V-2 | Wrong actor and wrong scope are rejected | Negative tests | capability tests | PASS |
| V-3 | Failed mutation restores reservation | Fault-injection test | capability tests | PASS |
| V-4 | Approval challenge binds exact gate/operation/scope/tree | Approval tests | app tests | PASS |
| V-5 | Stale-tree approval is rejected | Negative test | app test | PASS |
| V-6 | Local CLI remains usable without explicit tokens | Existing suite | full suite | PASS |
| V-7 | Raw tokens are not written to run/event state | Serialization test | capability test | PASS |

## Revisit triggers

- Cross-process or remote adapters require durable grants.
- Threat model moves from trusted peers to adversarial processes.
- Capability reservations cannot be compensated reliably.

## Rollback

Disable explicit adapter tokens and retain trusted local mode. Do not weaken
single-use or exact-binding checks for remote use.
