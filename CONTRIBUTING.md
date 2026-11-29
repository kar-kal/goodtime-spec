# Contributing

1. Keep the native runtime invariant: no external `specd` or `goodtime-go` CLI.
2. Add typed declarations to `gts-model`; never store derived status.
3. Put policy in `gts-app`, not in CLI handlers.
4. Bind every side effect to cleanup, locking, or journal recovery.
5. Add a failing regression test before changing a gate or evidence rule.
6. If a change alters architecture or policy, update the owning ADR and the
   decision register in the same commit.
7. Record rejected alternatives and assumptions; do not document only the choice.
8. Run `./tools/verify.sh` before committing. Decision contracts are checked by
   the same gate.

## Current milestone

Complete the Code + Docs vertical slice. Deferred: OpenCode adapter, generic
research/operation profiles, automatic migration, built-in mutation engines,
and remote multi-user services.
