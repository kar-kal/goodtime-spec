# ADR-0029: Explicit atomic renewal after an archived cycle close

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Cycle close archives the current declaration and event history, but it leaves
`.goodtime/run.nexus` and `.goodtime/events.ndjson` in place. The workspace cannot
start a second self-hosted milestone without manual deletion or a parallel
workspace. Renewal also replaces authoritative state, so it must not silently
inherit the weaker authority of first-time initialization.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Explicit `gts cycle renew` with a renewal capability | Clear authority and lifecycle precondition | New command and capability kind | Chosen |
| Let `init` renew a closed run | Small CLI change | Expands initialization authority and hides replacement | Rejected |
| Delete `.goodtime` after close | Simple | Manual data loss and bypasses archive verification | Rejected |
| Create a parallel workspace | No in-place mutation | Duplicates checkout and weakens self-hosting | Rejected |

## Decision

Add `cycle.renew` as an explicit application command. It requires the renewal
action and a single-use `CycleRenewal` capability bound to the actor, closed Run,
new Run id, workspace tree, and archive hashes. Meta or operator actors may use
it; object and review actors may not.

Renewal is allowed only when the projected status is `Closed` and the final event
is the matching `CycleClosed`. The archive directory must remain inside
`.goodtime/archive`; both archive files must be regular, non-symlink files opened
with no-follow semantics where supported. The archived declaration must equal the
closed declaration, and archived events must equal the exact closed-event prefix
before the terminal close event.

The new Run receives the next three-digit id and an empty event log. Archive
hashes are revalidated immediately before `Store::commit_expected_checked`
replaces the live files. The archive is never modified. Validation, capability, archive, or
conflict failures leave the closed Run and its history unchanged.

## Assumptions

- A1: Cycle close produces a durable archive before the terminal event.
- A2: Run ids retain a three-digit numeric cycle prefix.
- A3: Renewal is an intentional workspace-level operator or meta action.
- A4: Store locking and optimistic conflict detection prevent concurrent live-state overwrite.

## Consequences

- Positive: one workspace can self-host sequential milestones without manual cleanup.
- Positive: replacement requires explicit authority and preserves verifiable prior proof.
- Negative: one additional command and capability kind.
- Risk: manual archive deletion, symlink replacement, or numeric-prefix corruption blocks renewal fail closed.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Closed archived Run renews to the next id with an empty event log | Application integration test | lifecycle renewal test | PASS |
| V-2 | Active and non-terminal closed states cannot be overwritten | Negative tests | active and post-close-event tests | PASS |
| V-3 | Missing, truncated, symlinked files, and symlinked archive roots fail without state changes | Negative tests | archive renewal tests | PASS |
| V-4 | Archive declaration/events match the exact closed prefix and hashes are revalidated under the Store lock | Application/store tests | prefix/hash assertions; `commit_expected_checked` | PASS |
| V-5 | Renewal capability binds actor, parameters, tree, and archive hashes | Capability test | wrong actor/parameters/archive then owner renewal | PASS |
| V-6 | Relative workspace roots close and renew correctly | CLI integration test | `cycle_renewal.rs` | PASS |
| V-7 | Broker and OpenCode expose explicit challenge/renew only to meta/operator | Contract/source tests | broker authorization and adapter tools | PASS |
| V-8 | A real workspace starts a second self-hosted Run after close | CLI lifecycle check | `003-dependency-triage` explicit renewal | PASS |
| V-9 | Existing lifecycle behavior remains green | Full verification | `./tools/verify.sh` | PASS |
| V-10 | Cycle close uses unique archives, commits its original snapshot, and only cleans up pre-commit conflicts | Application/store tests | close conflict, concurrent close, unique archive tests | PASS |

## Revisit triggers

- Multiple concurrent Runs per workspace become necessary.
- Archive rollback or compliance retention becomes required.
- Run ids exceed the three-digit cycle space.

## Rollback

Remove `cycle.renew`, its capability variant, and the CLI/broker/tool surfaces.
Existing archives and closed Runs remain readable; `init` returns to first-run-only
behavior and no history is deleted.
