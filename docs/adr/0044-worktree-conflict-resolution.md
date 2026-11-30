# ADR-0044: Worktree conflict detection, isolated sync, and explicit reconciliation strategies

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`ADR-0041` introduced isolated `git worktree` sharding (`allocate_worktree` /
`reconcile_worktree`), but when two parallel workers modify overlapping files,
`reconcile_worktree` aborted the merge with an opaque git error, no structured
list of conflicted files, no event-log audit trail, and no isolated workflow to
resolve conflicts without dirtying the main workspace.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Fail-closed `manual` default + `sync_worktree` isolated merge + explicit `--strategy ours\|theirs` + conflict events | Main workspace stays clean on conflict, exact conflicted files recorded in event log, supports both manual isolated resolution and explicit strategy resolution | Semantic or delete/modify conflicts still require manual resolution inside the isolated worktree | Chosen |
| Silently default to `ours` or `theirs` on conflict | Zero user intervention | Violates fail-closed invariants by silently discarding parallel worker output | Rejected |
| Leave conflict markers in the main workspace | Uses raw git workflow directly | Pollutes main `tree_sha256` and blocks other worktrees until resolved | Rejected |

## Decision

1. Add `EventBody::WorktreeConflictDetected` and `EventBody::WorktreeConflictResolved`
   in `gts-model`.
2. Add `WorktreeConflictStrategy` (`Manual` default, `Ours`, `Theirs`) and
   `App::reconcile_worktree_with_strategy`:
   - `Manual` (default) aborts any conflicted merge on main, records
     `WorktreeConflictDetected` with the sorted `conflicted_files`, and fails
     closed with actionable guidance.
   - `Ours` / `Theirs` uses `git merge -X ours|theirs`, fails closed if git
     still cannot resolve (e.g. delete/modify conflicts), and on success records
     `WorktreeConflictResolved` before `WorktreeReconciled`.
3. Add `App::sync_worktree`, `gts worktree sync`, and broker `worktree.sync`
   (gated by `Action::ManageWorktree`):
   - Merges main `HEAD` into the isolated worktree so conflicts stay isolated
     inside `.goodtime/worktrees/<node>-<session>` for manual resolution and
     commit before re-running `reconcile`.

## Assumptions

- A1: Both main workspace and target worktree are clean before `sync` or `reconcile`.
- A2: `Meta` or `Operator` owns conflict strategy selection and isolated sync; `Object` cannot manage worktrees.

## Consequences

- Positive: Parallel merge conflicts never leave the main workspace dirty or silently drop changes.
- Positive: Conflict detection and resolution strategies are audited in the hash-chained event log.
- Negative: Semantic or delete/modify conflicts that `-X ours|theirs` cannot resolve still require `sync` + manual edit inside the isolated worktree.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Default reconcile fails closed on conflict, keeps main clean, and resolves via isolated `sync` | Integration test | `worktree_conflict_fails_closed_then_resolves_via_isolated_sync` | PASS |
| V-2 | Explicit `ours`/`theirs` strategy resolves overlapping edits and records `WorktreeConflictResolved` | Integration test | `worktree_conflict_resolves_with_explicit_strategy` | PASS |
| V-3 | `Object` role and unresolved in-progress merges fail closed | Negative tests | worktree conflict tests | PASS |

## Revisit triggers

- AST-level or semantic three-way merge drivers are added for specific file types.
- Distributed remote workers replace local `git worktree` sharding.

## Rollback

Remove `WorktreeConflictDetected`, `WorktreeConflictResolved`,
`WorktreeConflictStrategy`, `App::sync_worktree`,
`App::reconcile_worktree_with_strategy`, and `gts worktree sync` / `--strategy`.
