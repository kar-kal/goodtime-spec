# ADR-0019: Event-sourced lifecycle for sessions, escalation, plan revision, and cycle close

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Gate 2 requires lifecycle control beyond node status: worker sessions must be
cancellable and time-bound, blockers must escalate with an audit trail, plan
changes must be explicit, and a run must be closable without erasing history.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Lifecycle events projected by the runtime | Replayable, platform-neutral, no stored status | More event variants and commands | Chosen |
| Mutable session/plan tables | Familiar | Second truth and crash complexity | Rejected |
| Defer lifecycle to platform adapter | Less core work | Policy duplication and weak guarantees | Rejected |

## Decision

Add typed lifecycle events and projections. Logical worker sessions bind parent,
node and round and support complete, cancel and timeout. Escalations carry reason,
impact and options; resolution requires an exact approval capability and a later
plan revision. Plan revisions are explicit events. Cycle close requires approval
and archives run state while preserving the event history in the archive.

## Assumptions

- A1: Gate 2 models logical host sessions; OS process control belongs to Gate 4 adapters.
- A2: Session identity is supplied by the host and is stable.
- A3: Cycle close is terminal for the current workspace state.
- A4: Archiving state is sufficient before multi-run workspaces exist.

## Consequences

- Positive: complete lifecycle semantics without platform coupling.
- Negative: no real child process is spawned by the core.
- Risk: archive rollback and multi-run renewal need later design.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Session complete/cancel/timeout transitions are enforced | Lifecycle tests | app tests | PASS |
| V-2 | Session is bound to parent/node/round | Negative tests | app tests | PASS |
| V-3 | Escalation blocks node until retry | Workflow test | lifecycle test | PASS |
| V-4 | Escalation resolution requires exact approval | Capability test | lifecycle test | PASS |
| V-5 | Resolved escalation requires later plan revision | Policy test | lifecycle test | PASS |
| V-6 | Cycle close requires approval and archives state | Integration test | lifecycle test | PASS |
| V-7 | Closed run cannot mutate or deliver | Negative test | lifecycle test | PASS |

## Revisit triggers

- Real process cancellation must be coordinated in the core.
- Multi-run workspaces require in-place renewal.
- Archive rollback becomes a compliance requirement.

## Rollback

Keep lifecycle events read-only. Disable cycle close or session mutation commands
rather than deleting history or bypassing approval.
