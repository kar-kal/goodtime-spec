# ADR-0052: Extract the authority kernel from the application facade

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

The verification plane is independent (`gts-verify`) and the execution plane has
signed leases, but all remaining authority, evidence, delivery, and runtime
composition still lived in one 6,000-line `gts-app` crate. The crate boundary did
not show which code is the workflow authority and which code merely composes it
for a CLI, broker, or platform. That made it possible to add platform or command
concerns to the policy crate without noticing.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Move the authority implementation into `gts-kernel` and leave `gts-app` as a runtime facade | Explicit boundary; CLI/broker imports remain stable; no event or workflow rewrite | One additional crate and re-export layer | Chosen |
| Split individual modules into traits across two crates | Finer dependency inversion | Large rewrite of `App`, high regression risk, no immediate behavior gain | Deferred |
| Rename `gts-app` to `gts-kernel` without a facade | One fewer crate | Breaks every runtime import and blurs future runtime composition | Rejected |
| Leave the monolithic crate and document the boundary | No code movement | No enforcement; the boundary can silently erode | Rejected |

## Decision

1. Add `gts-kernel`, containing the application authority:
   transaction boundary, declarations, workflow mutations, evidence,
   diagnostics, lifecycle, effects, worktrees, leases, and bundle delivery.
2. `gts-kernel` may depend on the verification plane (`gts-verify`) and lower
   crates, but never on `gts-cli`, `gts-broker`, the OpenCode adapter, or clap.
3. Make `gts-app` the runtime-facing facade: it depends only on `gts-kernel` and
   re-exports the public API. CLI and broker continue to import `gts_app`.
4. Add architecture tests that fail if the facade gains policy dependencies or
   the kernel depends back on the facade or runtime crates.
5. Do not change workflow, event, evidence, or bundle semantics in this slice.

## Assumptions

- A1: A compile-time crate boundary is a useful first enforcement mechanism
  before introducing port traits.
- A2: Re-exporting the kernel API through `gts-app` preserves existing runtime
  and adapter imports while the runtime layer is still thin.
- A3: Test-only dependencies may remain on `gts-app`; they do not make the
  kernel depend on runtime code.

## Consequences

- Positive: The authority boundary is now visible in the workspace and enforced
  by dependency tests.
- Positive: Future runtime-only composition can be added to `gts-app` without
  editing the kernel.
- Positive: CLI, broker, and adapter imports remain stable.
- Negative: `gts-app` is temporarily a facade rather than a rich runtime layer.
- Negative: Kernel integration tests still live under `gts-app/tests`; moving
  them is a later cleanup.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The runtime facade depends on the kernel and the kernel does not depend on the facade | Architecture test | `runtime_facade_depends_on_the_kernel_and_policy_does_not_depend_on_the_facade` | PASS |
| V-2 | Kernel and facade do not depend on the CLI, broker, clap, or adapter | Architecture test | `application_core_does_not_depend_on_cli_or_agent_platform` | PASS |
| V-3 | No external workflow CLI is invoked | Architecture test | `runtime_never_invokes_external_workflow_clis` | PASS |
| V-4 | Behavior is unchanged after the move | Full Rust and adapter suites | `./tools/verify.sh` | PASS |

## Revisit triggers

- Runtime-only composition grows beyond re-exports.
- The kernel needs to run without filesystem or store implementations.
- Integration tests move into `gts-kernel`.
- A `gts-runtime` crate is introduced for CLI/broker/plugin composition.

## Rollback

Move `crates/gts-kernel/src` back to `crates/gts-app/src`, restore the original
`gts-app` dependency list, and remove the `gts-kernel` workspace member. No event
or bundle migration is required.
