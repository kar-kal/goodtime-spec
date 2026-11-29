# ADR-0027: OpenCode is a thin reference plugin, not a policy owner

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Gate 4B needs a real Agent platform integration without duplicating Rust workflow
and evidence policy in TypeScript.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Thin TypeScript plugin over the Rust broker | Real platform capabilities with one policy owner | RPC and session mapping | Chosen |
| Implement policy in TypeScript | Fast local iteration | Policy drift and duplicate state | Rejected |
| Embed OpenCode SDK in Rust | Single language | Permanent platform coupling | Rejected |
| CLI-only integration | Simple | No child sessions or interactive approval | Rejected |

## Decision

The OpenCode adapter starts one `gts plugin-host` per plugin instance, maps
opaque OpenCode session ids to actor roles, creates child sessions, requests
permissions and user approval, attests review reports, and forwards typed
application commands to the broker. Tools are exposed through OpenCode Code Mode
as `tools.gts.*`. Evidence execution is disabled by default.

The adapter canonicalizes workspace paths before comparing session locations, so
platform path aliases cannot bypass the workspace boundary. Review agents are
configured by the host project rather than assumed to be built into OpenCode.
OpenCode is the single real reference platform for Gate 4; the fake host provides
platform-neutral contract coverage.

## Assumptions

- A1: OpenCode session metadata can carry opaque worker bindings.
- A2: Plugin and broker are trusted local peers.
- A3: Live OpenCode conformance can be tested separately with a local mock provider.
- A4: Platform-specific permission prompts remain in the adapter.
- A5: OpenCode V2 session APIs remain stable for the supported adapter version.

## Consequences

- Positive: real OpenCode integration without core policy duplication.
- Positive: live conformance requires no external model account or network call.
- Negative: TypeScript runtime and protocol compatibility surface.
- Risk: live platform behavior can diverge from fake context tests.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Adapter contains no workflow rule evaluation | Source scan for core state/rule constructs | `rg 'NodeStatus|RunStatus|EventBody|commit_expected|delivery blocked|R[0-9]+' adapters/opencode/src` has no matches | PASS |
| V-2 | Broker starts lazily once per plugin instance | Unit test | `adapters/opencode/tests/tools.test.ts` | PASS |
| V-3 | Child sessions carry role/node/round metadata and canonical workspace binding | Unit and live tests | `host.test.ts`; `live.test.ts` | PASS |
| V-4 | Object cannot self-review or attach evidence | Negative unit/integration tests | `host.test.ts`; `vertical_slice.rs`; broker capability tests | PASS |
| V-5 | Approval binds exact challenge details, one operator identity, and a later user message | Unit and real-broker integration tests | `host.test.ts`; `runtime.test.ts`; `capabilities.rs` | PASS |
| V-6 | Report attestation verifies child binding and exact hash | Unit/integration tests | `host.test.ts`; `lifecycle.rs` | PASS |
| V-7 | Evidence execution is opt-in | Unit/broker tests | `tools.test.ts`; `host.test.ts`; broker capability tests | PASS |
| V-8 | Cancel and plugin close interrupt children and revoke broker bindings | Unit test | `host.test.ts` cancel/close contract | PASS |
| V-9 | Real OpenCode executes object/review lifecycle and delivery | Live process with local mock provider | `npm run test:live` on OpenCode 2.4.2 | PASS |
| V-10 | Completed child sessions cannot mutate but operation replay still works | Broker integration test | `completed_external_sessions_cannot_mutate_but_operation_replay_survives` | PASS |
| V-11 | Pool shutdown is failure-safe and rejects new work | Unit tests | `tools.test.ts` close/dispose tests | PASS |

## Revisit triggers

- OpenCode cannot provide stable session metadata or session APIs.
- Plugin overhead becomes dominant.
- A second platform requires adapter policy duplication.
- Code Mode tool exposure changes incompatibly.

## Rollback

Disable the OpenCode plugin. The Rust core, CLI, and broker protocol remain
usable with fake or other platform adapters.
