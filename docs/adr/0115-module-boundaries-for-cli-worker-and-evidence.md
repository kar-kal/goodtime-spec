# ADR-0115: Module boundaries for CLI, worker, and evidence

- Status: accepted
- Date: 2026-12-03
- Validation: PASS

## Context

Three files had grown into mixed-concern modules:

- `gts-runtime/src/cli.rs` (2,225 lines) combined clap definitions, command
  dispatch for every domain, plugin-host bootstrapping, and output helpers.
- `gts-runtime/src/worker.rs` (1,507 lines) combined the wire protocol,
  process connections, pooling, request lifecycle, and the `TestRunner` impl.
- `gts-evidence/src/lib.rs` (1,909 lines) combined tree capture, command
  execution, assessment projections, and filesystem helpers.

The sizes made review and targeted tests harder, while the public entry points
were already small.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Split each file into private submodules with focused exports | Smaller review units; existing callers unchanged | Requires crate-visible items across siblings | Chosen |
| Leave the monoliths | No churn | Review and ownership stay difficult | Rejected |
| Split into new crates | Strongest boundaries | New crates, dependency edges, and public APIs for internal detail | Rejected |

## Decision

1. `cli.rs` becomes `cli/{mod,args,run,util}.rs` plus `cli/commands/` and
   two focused entry modules.
   - `args` holds clap types only.
   - `run` composes the application and routes to domain dispatchers.
   - `commands/{distribution,artifacts,workflow,workforce,flow,assurance}.rs`
     each own one command group.
   - `checkpoint` owns checkpoint create/verify/witness and witness quorum
     verification.
   - `entrypoints` keeps commands that bypass application composition
     (`opencode`, `authority`, `plugin-host`).
   - `util` holds emit, JSON, and error helpers.
2. `worker.rs` becomes `worker/{mod,protocol,connection,pool,runner,codec}.rs`.
   - `protocol` owns request/response types and signing payloads.
   - `connection` owns one worker process and bounded reads.
   - `pool` owns idle/active state, leases, and cancellation registration.
   - `runner` owns the `TestRunner` implementation and request lifecycle.
   - `codec` owns hex and response verification helpers.
3. `gts-evidence/src/lib.rs` becomes `lib.rs`, `runner.rs`, and `assess.rs`.
   - `lib.rs` keeps tree anchors and the public re-exports.
   - `runner.rs` owns command construction, execution, timeouts, and process
     tracking.
   - `assess.rs` owns test and semantic assessment.
4. Preserve public paths: `gts_runtime::run`, `gts_runtime::worker::*`, and
   `gts_evidence::*` keep their existing names.
5. Use `pub(crate)` only for cross-sibling internals; no new public API.

## Assumptions

- A1: Moving items between private modules does not change serialization or CLI
  behavior.
- A2: Existing integration tests exercise the public entry points well enough
  to catch routing mistakes.
- A3: `pub(crate)` visibility on internal structs is acceptable inside a private
  module tree.

## Consequences

- Positive: each module has one reason to change; command groups can be read
  independently.
- Positive: CLI command groups are isolated; the largest imperative CLI file
  is the workflow dispatcher, and the rest is declarative clap surface.
- Positive: worker lifecycle code is separated from its wire format.
- Negative: cross-module access uses `pub(crate)` fields in a few internal
  structs.
- Negative: file moves obscure line-level history.
- Negative: this is a mechanical refactor and does not reduce behavior surface.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | CLI public behavior is unchanged | Workspace and CLI integration tests | `./tools/verify.sh` | PASS |
| V-2 | Worker protocol and pool behavior are unchanged | Runtime tests | `cargo test -p gts-runtime` | PASS |
| V-3 | Evidence capture and assessment behavior are unchanged | Evidence tests | `cargo test -p gts-evidence` | PASS |
| V-4 | No warnings are introduced | Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| V-5 | Public paths are preserved | Existing callers compile | `crates/gts-runtime/src/lib.rs`, `crates/gts-cli` | PASS |

## Revisit triggers

- A submodule grows past roughly 800 lines.
- The CLI needs per-command modules instead of grouped dispatchers.
- A worker protocol version changes.
- A caller outside the crate needs worker internals.

## Rollback

Revert the refactor commit. The file split changes no persisted format,
protocol, or CLI surface, so rollback is a source-only operation.
