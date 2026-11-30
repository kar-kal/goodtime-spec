# ADR-0042: Native goodtime-spec skill and CLI contract verification

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`goodtime` is a prompt-only workflow skill backed by Markdown `PLAN.md` tables.
Using it directly for `goodtime-spec` would create a second workflow state
source and omit native primitives such as `gts red`, `gts worktree`,
`gts effect`, `gts federate`, `gts snapshot`, and `gts report --proof`.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Dedicated `skills/goodtime-spec/SKILL.md` + automated CLI-sync contract check in `verify.sh` | Zero duplicate Markdown state; uses native `gts` primitives; prevents CLI drift | One skill file and small Python checker | Chosen |
| Bridge `goodtime` skill's `PLAN.md` to `run.nexus` | Reuses generic skill | Violates single-truth invariant and complicates state sync | Rejected |
| Unchecked documentation in `README.md` only | Zero maintenance | Agents lack structured role/workflow triggers and docs drift silently | Rejected |

## Decision

Add `skills/goodtime-spec/SKILL.md` inside this repository as the native
agent skill for driving `gts`:
1. Require `gts --version` preflight; fail closed if `gts` is unavailable.
2. Forbid maintaining `PLAN.md` status tables (`run.nexus` + event log only).
3. Bind the four native roles (`meta`, `object`, `review`, `operator`) to their
   exact `gts` commands across `code`, `docs`, `research`, and `operation` runs,
   including `worktree`, `effect`, `federate`, `snapshot`, and `report --proof`.
4. Add `tools/check_skill.py` and `tools/tests/test_skill.py`, wired into
   `./tools/verify.sh`, to verify skill invariants and check every referenced
   `gts` command against `$GTS_BINARY`.

## Assumptions

- A1: Users install the skill by symlinking `skills/goodtime-spec` into their agent skills directory.
- A2: `$GTS_BINARY` is built during `./tools/verify.sh` before running `tools/check_skill.py`.

## Consequences

- Positive: agents get a crisp, zero-drift playbook for the full `gts` runtime.
- Positive: CLI renames or removed subcommands fail `./tools/verify.sh` immediately.
- Negative: adding or renaming a `gts` subcommand referenced by the skill requires updating `SKILL.md` in the same change.
- Risk: `SKILL.md` guides agent behavior but cannot replace runtime role/capability enforcement.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | `skills/goodtime-spec/SKILL.md` satisfies structure, role, and truth invariants | Python checker | `tools/check_skill.py` | PASS |
| V-2 | Every `gts` command in `SKILL.md` resolves against `$GTS_BINARY` | Live binary check | `tools/check_skill.py` (47 commands) | PASS |
| V-3 | Negative mutations (missing preflight, unknown `gts` command) fail closed | Unit tests | `tools/tests/test_skill.py` (3/3) | PASS |
| V-4 | Full workspace verification remains green | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- `adapters/opencode` exposes first-class tools for `worktree`, `effect`, and `proof`.
- Skill distribution moves to a dedicated package registry.

## Rollback

Remove `skills/goodtime-spec/`, `tools/check_skill.py`, `tools/tests/test_skill.py`,
and the skill check line in `tools/verify.sh`.
