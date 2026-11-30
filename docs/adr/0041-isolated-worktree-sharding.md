# ADR-0041: Isolated worktree sharding for parallel object workers

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`goodtime-spec` binds all evidence to the workspace `tree_sha256`. When
multiple `Object` workers edit the same workspace concurrently, each worker's
edits invalidate the other's evidence. `gts-broker` already enforces
`CAP_HOST_WORKTREE` negotiation, so the core now needs explicit git worktree
allocation and reconciliation primitives.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Isolated `git worktree` under `.goodtime/worktrees/` + `WorktreeAssigned`/`WorktreeReconciled` events | Physical isolation per worker, excluded from main `tree_sha256`, audited merge & cleanup | Requires git repository and committed worktree changes before reconciliation | Chosen |
| Allow parallel workers to edit one shared directory | Zero git overhead | Tree-bound evidence constantly goes stale across workers | Rejected |
| Copy whole workspace without git | Works outside git | Slow for large repos and lacks three-way merge conflict detection | Rejected |

## Decision

Add `EventBody::WorktreeAssigned` and `EventBody::WorktreeReconciled` in
`gts-model`, and `Action::ManageWorktree` (`Meta`, `Operator`) in `gts-capability`.

Expose `App::allocate_worktree`, `App::reconcile_worktree`, and `gts worktree allocate|reconcile`:
1. `allocate_worktree` creates an isolated `git worktree` under
   `.goodtime/worktrees/<node>-<session>` on branch `gts/<node>/<session>` from
   `HEAD`, and records `WorktreeAssigned`.
2. `reconcile_worktree` fails closed if the worktree has uncommitted changes or
   cannot merge cleanly into the main workspace; on clean merge it removes the
   worktree, deletes the branch, captures the updated main `tree_sha256`, and
   records `WorktreeReconciled`.

## Assumptions

- A1: Parallel workers operate in a git-initialized workspace and commit their node changes in the assigned worktree before reconciliation.
- A2: `.goodtime/` remains in `SAFETY_DIRS`, so active worktrees inside `.goodtime/worktrees/` never pollute the main workspace tree digest.

## Consequences

- Positive: concurrent workers can produce in isolation without invalidating each other's trees.
- Positive: merged results are automatically re-anchored to the main `tree_sha256` for downstream observation and review.
- Negative: non-git workspaces cannot use `git worktree` sharding.
- Risk: merge conflicts between two parallel workers still require manual or `Meta` resolution before reconciliation succeeds.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Two parallel worktrees isolate edits and reconcile cleanly into main workspace | Integration test | worktree sharding tests | PASS |
| V-2 | Uncommitted worktree changes and `Object` role calls fail closed | Negative tests | worktree sharding tests | PASS |
| V-3 | Existing workspace checks remain green | Full verification | clippy and workspace tests | PASS |

## Revisit triggers

- Remote container/VM sharding replaces local `git worktree` for distributed workers.
- Automatic conflict-resolution policies are introduced.

## Rollback

Remove `EventBody::WorktreeAssigned`, `EventBody::WorktreeReconciled`,
`Action::ManageWorktree`, `App::allocate_worktree`/`reconcile_worktree`, and
`gts worktree`.
