# ADR-0028: Bounded test execution and process-tree cancellation

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Ordinary `observe` and `red` commands execute test runners without a deadline.
A hung test can block the runtime indefinitely. The semantic gate already has
a bounded command runner, but ordinary tests do not reuse it and termination
only targets the direct child.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Per-test timeout plus shared bounded runner and process-tree termination | Reuses proven code and bounds ordinary tests | Schema field and platform process control | Chosen |
| Global fixed timeout only | Minimal change | No per-test control and still needs termination | Rejected |
| External sandbox supervisor | Strong isolation and cancellation | New process, deployment and policy surface | Rejected |
| Keep unbounded execution | No implementation work | A hung test can block delivery permanently | Rejected |

## Decision

Add `timeout_secs` to each test declaration with a default of 600 seconds and
require a positive value. Nexus v1 accepts the field optionally so existing
runs remain readable. CLI, broker, and OpenCode tool inputs can override the
default per test.

`run_test` delegates to the existing bounded `run_command` implementation.
Stdout and stderr are redirected to temporary files, so a descendant holding a
pipe cannot extend cleanup. One absolute deadline covers the runner leader and
observed descendants. Unix runners start in a new process group; the runner polls
the process table and tracks transitive descendants even after reparenting. At
cleanup it freezes an observed process group before killing it, then terminates
observed detached descendants, then polls for up to two seconds until the group
and tracked identities are quiescent. Process identities use microsecond start times on
macOS, `/proc` start ticks on Linux, and normalized `ps` output elsewhere; they
are revalidated before termination. Windows polls Toolhelp process snapshots,
tracks parent chains, and uses `taskkill /T /F` for the leader and tracked tree.
Both platforms require a 100 ms empty-descendant confirmation window after leader
exit before reporting success.

Output capture reads at most 1 MiB plus one byte to detect truncation. A runner
output file larger than 64 MiB fails closed instead of being drained. A timeout
or output-limit error returns before capability reservation or event append, so
no red or observation fact is committed. Semantic gates reuse the same bounded
execution behavior.

Interactive cancellation is not introduced in this ADR. Timeout-triggered
process-tree cancellation is the scope of this gate. Unix termination is
best-effort for observed processes: any descendant that detaches before a poll
captures its parent chain, including one created between polls, is outside the
termination guarantee. This can affect ordinary tests that accidentally daemonize
as well as untrusted runners.

## Assumptions

- A1: Supported platforms can create and terminate a runner process group or tree.
- A2: Existing Nexus v1 readers tolerate additive declaration fields.
- A3: A positive per-test deadline is sufficient for the first production-hardening gate.
- A4: Temporary output files prevent inherited pipes from extending cleanup, and bounded reads prevent large files from extending execution.

## Consequences

- Positive: hung ordinary tests can no longer block the runtime indefinitely.
- Positive: semantic and ordinary execution share output bounds and termination behavior.
- Negative: very long test suites must declare a larger timeout.
- Risk: platform process-group semantics differ and require targeted tests.
- Risk: Windows runtime behavior has cross-compile and regression coverage but has not been executed locally; Windows CI remains required.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Test declarations carry a positive timeout with a backward-compatible default | Model/Nexus tests | timeout model and roundtrip tests | PASS |
| V-2 | A timed-out runner is terminated within the declared bound | Integration test | bounded runner timeout test | PASS |
| V-3 | Same-group, reparented, and observed detached descendants are terminated | Unix integration tests | bounded runner descendant tests | PASS |
| V-4 | Timeout commits no red or observation event | Application test | timeout event-count test | PASS |
| V-5 | CLI, broker, and OpenCode tools propagate per-test timeout | Contract tests | CLI/broker/adapter tests | PASS |
| V-6 | Existing test and semantic execution remains green | Full verification | `./tools/verify.sh` | PASS |
| V-8 | Leader exit cannot bypass the deadline through descendants or output handles | Integration tests | leader-exit and app no-event tests | PASS |
| V-9 | Large output is not drained past the deadline and commits no evidence | Integration tests | sparse-output and app no-event tests | PASS |
| V-10 | Descendant liveness and termination use PID plus start identity | Source review and Unix tests | process identity tracking tests | PASS |
| V-11 | Windows branch cross-compiles and includes leader-exit/PID-death regression | Cross-target check and test review | `cargo check -p gts-evidence --target x86_64-pc-windows-gnu`; Windows test in `bounded.rs` | PASS |
| V-12 | Cleanup waits for group and tracked identities to quiesce | Unix integration test | 300-descendant fanout test | PASS |
| V-7 | A self-hosted gts run delivers independent proof | Live self-hosting run | Run 001-bounded-test-execution events, review, check, delivered bundle | PASS |

## Revisit triggers

- Interactive cancellation becomes a product requirement.
- A supported platform cannot reliably terminate process trees.
- Test suites require deadlines longer than the configured maximum.
- Sandboxing becomes necessary for untrusted test code.

## Rollback

Keep the optional `timeout_secs` declaration field for schema compatibility,
restore the previous unbounded `run_test` path, and retain the bounded semantic
runner. Raise existing test timeouts if process-group termination proves
unsafe on a platform. Do not claim hung-test protection after rollback.
