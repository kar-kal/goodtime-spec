# ADR-0094: CLI authority management

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

`MultiRunAuthority` provided multi-run state and isolation in the runtime
library, but operators had no CLI surface for creating or listing authority
runs. The CLI always opened a single run root before dispatch. Gate 13 needs a
product surface for the multi-run capability without changing single-run
defaults.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `gts authority create/list` before App composition | Exposes multi-run state; no effect on single-run commands | No tenant selection for later commands yet | Chosen |
| Add an `--authority-root` global to every command | Uniform context | Ambiguous interaction with the existing `--root` run path | Deferred |
| Only expose authority management through the SDK | Library-first | Operators need a shell surface | Rejected |
| Add a network authority service now | Central management | Deployment and authentication are out of scope | Deferred |

## Decision

1. Add `gts authority create --authority-root <path> --name <name> [--kind]
   [--profile]`; it opens `MultiRunAuthority`, creates one isolated run, and
   prints the `AuthorityRun` JSON.
2. Add `gts authority list --authority-root <path>`; it prints the sorted run
   list.
3. Dispatch authority commands before `App::open`, so the global `--root` is
   not required to exist and single-run commands keep their current behavior.
4. Surface duplicate names, invalid slugs, and symlinked runs as CLI errors
   with exit code 1.
5. Leave tenant/run selection for subsequent commands to a later slice.

## Assumptions

- A1: `--authority-root` is an operator-selected filesystem path.
- A2: `--root` remains the run root for non-authority commands.
- A3: Authority management is local; remote services are separate.

## Consequences

- Positive: Operators can create and inspect isolated authority runs.
- Positive: The shared authority key is created with the documented modes.
- Positive: Single-run behavior is unchanged.
- Negative: There is no `--tenant` routing yet for follow-up commands.
- Negative: No online authority service or access control beyond file modes.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | CLI creates and lists isolated runs | CLI integration test | `authority_commands_create_and_list_isolated_runs` | PASS |
| V-2 | Shared key material and per-run state are present | Same test | key files, 0600 private mode, per-run `run.nexus` | PASS |
| V-3 | Duplicate creation fails closed | Same test | exit 1 and `cannot be created` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Tenant selection for run commands.
- Shared typed command layer between CLI, broker, and SDK.
- Remote authority service and authentication.
- Authority backups, migration, or quotas.

## Rollback

Remove the `authority` command and pre-dispatch. The `MultiRunAuthority` API and
single-run CLI remain usable unchanged.
