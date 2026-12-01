# ADR-0057: Kernel clock and test-execution ports

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`gts-kernel` still called the system clock directly and invoked local test/process
execution through `gts_evidence::run_test` and `run_command`. That made time and
execution non-deterministic and kept the authority plane tied to a local process.
Remote workers and hermetic tests need an explicit boundary for these effects.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `Clock` and `TestRunner` traits to the kernel with local defaults | Small, testable boundary; remote runners can supply observations; no behavior change by default | Two trait objects in `App`; only clock and execution are ported in this slice | Chosen |
| Pass closures or function pointers for each call | Less structure | Hard to compose and test; no named contract | Rejected |
| Port store, artifacts, clock, and execution in one rewrite | Complete I/O inversion | Too large and high risk; delays verification | Deferred |
| Keep direct calls and use environment hooks | No API change | Non-deterministic; hidden process coupling | Rejected |

## Decision

1. Add `Clock` with `SystemClock` default. `now()` is used for run creation, lease
   issuance/rotation/expiry, semantic timestamps, and cycle creation.
2. Add `TestRunner` with `LocalTestRunner` default. It exposes:
   - `run_test(root, graph, test_id) -> ObservationData`
   - `run_command(argv, root, timeout) -> CommandOutput`
3. `App` stores `Arc<dyn Clock>` and `Arc<dyn TestRunner>` and provides
   `with_clock` / `with_test_runner` builders.
4. Local observation, red evidence, semantic gates, and effect execution call the
   test runner instead of `gts-evidence` functions directly.
5. Default constructors install the system clock and local runner; existing
   behavior and event shapes are unchanged.
6. Store, artifact storage, and filesystem tree capture remain direct in this
   slice. They need separate ports because their APIs are wider and touch event
   commits and bundle delivery.

## Assumptions

- A1: A test runner can return a complete `ObservationData`; remote execution can
  implement the same contract.
- A2: Clock values are RFC3339 UTC strings; lease/semantic parsing fails closed on
  invalid clock output.
- A3: Trait objects are acceptable in `App`; no serialization of `App` exists.

## Consequences

- Positive: Run creation and lease times are deterministic under a fixed clock.
- Positive: Tests can replace process execution without spawning children.
- Positive: Remote workers have a concrete execution contract to implement.
- Negative: `App` now carries two trait objects; construction must use the
  builders when custom ports are needed.
- Negative: Store and artifact I/O are still local and must be ported later.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A fixed clock controls run creation and lease times | Kernel integration test | `clock_port_controls_run_creation_and_lease_time` | PASS |
| V-2 | A custom test runner replaces local process execution | Kernel integration test | `test_runner_port_replaces_local_process_execution` | PASS |
| V-3 | Default local behavior is unchanged | Full workspace suite | `cargo test --workspace` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Remote execution needs structured stdout/stderr transport instead of
  `ObservationData`.
- Clock needs monotonic durations or injected deadlines.
- Store/artifact ports are introduced.
- Kernel moves to a no-std or WASM target.

## Rollback

Remove the port fields and builders, call `gts_model::now()` and the
`gts-evidence` functions directly, and delete the port tests. No event or bundle
migration is required.
