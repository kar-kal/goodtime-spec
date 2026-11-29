# ADR-0003: Code + Docs vertical slice first

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

The hardest product claim is that evidence remains valid for current code.
Generic workflow features alone cannot validate that claim. A broad first release
would hide core gaps under many shallow profiles.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Code + Docs vertical slice | Tests traceability, freshness, review and delivery | Delays generic profiles | Chosen |
| Generic workflow first | Broader apparent scope | Evidence core remains unproven | Rejected |
| OpenCode adapter first | Fast platform demo | Platform coupling before policy maturity | Rejected |

## Decision

Prove a complete Code path with red evidence, observations, semantic measurement,
independent review and delivery. Prove a Docs path with a tree-bound exemption.
Defer generic research and operation profiles.

## Assumptions

- A1: Code assurance exercises the core abstractions needed by other profiles.
- A2: Docs exemption prevents code-only bias.
- A3: Platform integration is separable from domain policy.

## Consequences

- Positive: the first milestone has a falsifiable end-to-end contract.
- Negative: early UX is specialized; generic users must wait.
- Risk: Code assumptions may leak into the generic workflow core.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Code run reaches delivery | Integration test | vertical_slice code test | PASS |
| V-2 | Docs run reaches delivery without mutation | Integration test | vertical_slice docs test | PASS |
| V-3 | Code change invalidates delivery evidence | Stale refresh test | vertical_slice stale test | PASS |
| V-4 | Scope did not require an external workflow CLI | Architecture scan | ADR-0001 test | PASS |

## Revisit triggers

- A generic profile requires a different fact model rather than another policy.
- Docs exemption becomes a bypass for code changes.
- Platform work is blocked by missing generic abstractions.

## Rollback

Narrow the milestone further rather than adding profiles. Extract a generic
port only after two profiles demonstrate the need.
