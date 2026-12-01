# ADR-0056: Move CLI dispatch into the runtime

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

ADR-0053 moved plugin-host framing into `gts-runtime`, but the CLI still owned
the clap command tree and the full command-to-kernel dispatch: roughly 1,700
lines of argument types, actor parsing, operation mapping, and output handling.
That made `gts-cli` the real runtime composition point again, while
`gts-runtime` only covered plugin-host transport. The CLI crate also retained
direct application, evidence, and model dependencies for dispatch.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Move the clap command tree and dispatch into `gts-runtime`; leave `gts-cli` as a thin binary | One runtime composition owner; CLI binary has no policy or broker deps; plugin host and commands share the runtime crate | Runtime now depends on clap and the application facade | Chosen |
| Define a second typed runtime command API and translate clap to it | Runtime stays frontend-agnostic | Duplicates ~40 command variants and adds a large translation layer for no behavior gain yet | Deferred |
| Leave dispatch in the CLI | Smallest change | Keeps runtime composition split across two crates | Rejected |

## Decision

1. Move the clap `Cli`/`Command` tree and `dispatch` into `gts-runtime::cli`.
2. Expose `gts_runtime::run() -> ExitCode`; `gts-cli` becomes a three-line
   binary entry point.
3. `gts-runtime` may depend on clap, `gts-app`, `gts-evidence`, `gts-model`,
   `gts-broker`, and `gts-kernel`. The kernel and facade remain free of clap and
   CLI dependencies.
4. Keep CLI integration tests in the `goodtime-spec` package as black-box tests
   against the `gts` binary; application/model/key crates are test-only
   dependencies of that package.
5. Add an architecture test that the binary dependency section contains only
   `gts-runtime`, and that the broker dependency lives in the runtime.
6. Do not change command names, flags, output shapes, exit codes, or workflow
   behavior in this slice.

## Assumptions

- A1: A single runtime crate is the right owner for the command surface until a
  second frontend needs a typed command API.
- A2: Black-box CLI tests are more valuable than importing the clap command tree
  from the test crate.
- A3: Clap remains an entry-point concern; it does not enter the kernel or
  verification plane.

## Consequences

- Positive: One runtime composition crate owns CLI dispatch and plugin-host
  transport.
- Positive: The CLI binary is trivial and cannot accidentally depend on policy
  internals.
- Positive: Kernel and facade dependency boundaries are unchanged.
- Negative: `gts-runtime` now depends on clap; a future non-CLI frontend will
  either reuse the binary layer or require a typed runtime API.
- Negative: The command tree is no longer visible in the binary crate.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The binary depends only on the runtime | Architecture test | `cli_delegates_plugin_host_composition_to_the_runtime` | PASS |
| V-2 | The runtime owns the broker and clap dependencies | Architecture test | `cli_delegates_plugin_host_composition_to_the_runtime` | PASS |
| V-3 | Kernel and facade remain free of clap and CLI dependencies | Architecture test | `application_core_does_not_depend_on_cli_or_agent_platform` | PASS |
| V-4 | Command behavior and exit codes are unchanged | CLI integration suite | full `cargo test --workspace`; existing CLI tests | PASS |
| V-5 | Plugin-host behavior is unchanged | CLI integration suite | `fake_platform_drives_session_lifecycle_over_stdio`; frame-bound tests | PASS |
| V-6 | The workspace still passes Rust and adapter verification | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- A second frontend (HTTP, desktop, remote) needs a typed runtime API.
- Command dispatch grows beyond one module.
- Clap is replaced or the CLI becomes generated.
- Remote invocation moves dispatch behind a broker method.

## Rollback

Move `crates/gts-runtime/src/cli.rs` back to `crates/gts-cli/src/main.rs`,
restore the CLI dependency list, and remove `gts_runtime::run`. No workflow or
bundle migration is required.
