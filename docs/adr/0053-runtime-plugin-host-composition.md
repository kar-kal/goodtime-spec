# ADR-0053: Runtime composition owns the plugin-host transport

- Status: accepted
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0056 moves CLI dispatch into the same runtime crate.

## Context

ADR-0052 made `gts-app` a facade over `gts-kernel`, but the CLI still owned the
plugin-host frame loop: it opened the application with durable grants, built the
broker, read bounded NDJSON frames, decoded requests, wrote responses, and mapped
I/O errors to exit codes. That is runtime composition, not argument translation,
and it kept `gts-broker` as a direct CLI dependency. Kernel integration tests
also still lived under `gts-app`, so the facade carried policy tests and test
dependencies despite containing no policy.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `gts-runtime` with an openable `Runtime` and `serve_plugin_host`, and move kernel tests to `gts-kernel` | Explicit composition layer; CLI becomes thin; kernel tests live with policy | One more crate and a test-directory move | Chosen |
| Leave plugin-host in the CLI | Smallest change | Keeps runtime composition and broker dependencies in the CLI | Rejected |
| Put the frame loop in `gts-broker` | No new crate | Mixes transport framing with policy delegation; broker becomes an entry point | Rejected |
| Leave tests under `gts-app` | No file movement | Facade keeps policy tests and dev dependencies, contradicting the boundary | Rejected |

## Decision

1. Add `gts-runtime`. It depends on `gts-kernel`, `gts-broker`, and
   `gts-host-protocol`, and never on `gts-cli`.
2. `Runtime::open` composes the kernel application with durable grants.
   `Runtime::serve_plugin_host` owns bounded NDJSON reading, frame decoding,
   broker dispatch, response encoding, and flushing.
3. `RuntimeError` carries an exit code: I/O errors map to 3; protocol, frame,
   request, and application errors map to 1.
4. `gts-cli` delegates `plugin-host` to `gts-runtime`, drops its direct
   `gts-broker` dependency, and keeps `gts-host-protocol` only as a test
   dependency for frame-bound tests.
5. Move `gts-app/tests` to `gts-kernel/tests` and import `gts_kernel` directly.
   `gts-app` keeps no tests or dev dependencies.
6. Add dependency tests that fail if the CLI starts composing the broker or the
   runtime starts depending on the CLI.

## Assumptions

- A1: Runtime composition is the right owner for plugin framing and broker
  construction; the kernel remains the policy authority.
- A2: Kernel integration tests may use the filesystem and lower crates; a later
  port-trait slice can make them hermetic.
- A3: CLI exit-code behavior remains compatible (`1` for protocol failures,
  `3` for I/O).

## Consequences

- Positive: The CLI only translates arguments, maps results, and delegates
  runtime composition.
- Positive: The facade is now policy-free and test-free.
- Positive: Plugin-host transport is reusable outside the CLI.
- Negative: `gts-app` is still a facade rather than the runtime, so imports are
  split between `gts_app` and `gts_runtime` until a later consolidation.
- Negative: Kernel tests still use filesystem fixtures.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The CLI delegates plugin-host composition and does not depend on the broker | Architecture test | `cli_delegates_plugin_host_composition_to_the_runtime` | PASS |
| V-2 | The runtime does not depend on the CLI | Architecture test | `cli_delegates_plugin_host_composition_to_the_runtime` | PASS |
| V-3 | Existing plugin-host framing and capability behavior is unchanged | CLI integration tests | `fake_platform_drives_session_lifecycle_over_stdio`; `oversized_frame_is_rejected_before_unbounded_allocation`; `malformed_frame_terminates_plugin_host` | PASS |
| V-4 | Durable grants still cross the plugin-host process boundary | CLI integration test | `capability_issued_by_plugin_host_is_consumed_by_a_separate_cli_process` | PASS |
| V-5 | Policy tests no longer live under the facade | Kernel test move | `gts-kernel/tests`; `gts-app` has no dev dependencies | PASS |
| V-6 | The workspace still passes Rust and adapter verification | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- CLI dispatch itself moves into `gts-runtime`.
- A remote transport replaces stdio plugin-host framing.
- Kernel tests gain port-based hermetic fixtures.
- `gts-app` and `gts-runtime` are consolidated.

## Rollback

Move the plugin-host loop back into `gts-cli`, restore its broker and host
protocol dependencies, move kernel tests back to `gts-app`, and remove the
`gts-runtime` workspace member. No event or bundle migration is required.
