# ADR-0039: Two-phase Effect Proxy for bounded high-risk side effects

- Status: accepted (the `gts-port` extension was removed by ADR-0110)
- Date: 2026-12-01
- Validation: PASS

## Context

`Operation` runs now require a preflight snapshot and an approved gate, but an
agent or caller could still execute a different command after approval than the
one reviewed. High-risk side effects need a two-phase proxy that binds an
immutable effect digest to an approved gate before execution.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Two-phase `EffectPrepared` -> hash-bound gate -> `EffectExecuted` proxy | Binds exact command & rollback digest to an approved gate; single-use execution; denies `Object` | Two commands for high-risk execution | Chosen |
| Allow `Object` to execute commands directly after gate approval | Fewer steps | Approved gate is not cryptographically bound to exact command bytes | Rejected |
| External shell wrapper scripts | Zero core changes | Unaudited outside event log and easily bypassed | Rejected |

## Decision

Add `EventBody::EffectPrepared` and `EventBody::EffectExecuted` in `gts-model`,
plus `Action::PrepareEffect` (`Object`, `Meta`, `Operator`) and
`Action::ExecuteEffect` / `CapabilityKind::ExecuteEffect` (`Operator`, `Meta`
only) in `gts-capability`.

Expose `App::prepare_effect`, `App::execute_effect`, and `gts effect prepare|execute`:
1. `prepare_effect` records `command`, `rollback_hint`, and canonical `effect_sha256`.
2. `execute_effect` fails closed unless:
   - the actor is `Operator` or `Meta` (`Object` is denied);
   - `expected_effect_sha256` matches the prepared `effect_sha256`;
   - the named `gate` is declared and already `Approved` in the event log;
   - the effect has not already been executed (single-use).
3. Execution records `exit_code` and `output_sha256` in `EventBody::EffectExecuted`.

## Assumptions

- A1: Side-effect commands are representable as explicit `argv` vectors with a non-empty rollback hint.
- A2: Local proxy execution runs in the workspace root; remote proxy backends can implement the same contract later via `gts-port`.

## Consequences

- Positive: eliminates post-approval command drift and binds execution receipts to exact digests.
- Positive: cleanly separates untrusted `Object` preparation from `Operator`/`Meta` execution.
- Negative: requires explicit `prepare` then `execute` steps for proxy-governed actions.
- Risk: commands that mutate external state without idempotency remain non-atomic if the OS process is killed mid-flight.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Prepared effect executes only with matching digest and approved gate | Integration test | effect proxy tests | PASS |
| V-2 | Mismatched digest, unapproved gate, replay, and `Object` execution fail closed | Negative tests | effect proxy tests | PASS |
| V-3 | Existing workspace checks remain green | Full verification | clippy and workspace tests | PASS |

## Revisit triggers

- Remote or containerized `Effect Proxy` backends are added to `gts-port`.
- Streaming output capture or OS timeout bounds are unified with `gts-evidence`.

## Rollback

Remove `EventBody::EffectPrepared`, `EventBody::EffectExecuted`,
`Action::PrepareEffect`/`ExecuteEffect`, `App::prepare_effect`/`execute_effect`,
and `gts effect`.
