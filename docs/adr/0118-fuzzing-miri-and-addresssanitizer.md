# ADR-0118: Fuzzing, Miri, and AddressSanitizer coverage

- Status: accepted
- Date: 2026-12-04
- Validation: PASS

## Context

ADR-0114 added Proptest properties and a load test, but deferred libFuzzer,
Miri, and sanitizers. The parser and event-log model consequently had no
coverage-guided input generation, no undefined-behaviour interpreter, and no
address-sanitizer pass. The repository already had a nightly toolchain in CI
for no other purpose; adding a separate hardening job keeps the default gate
fast.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Run fuzz targets, Miri, and ASan on the pure model/parser crates | Finds crashes, UB, and memory errors where input is attacker-controlled; bounded CI time | Nightly job; not whole workspace | Chosen |
| Instrument the whole workspace | Broadest coverage | Filesystem/FFI/subprocess tests are slow or unsupported under Miri/ASan; unstable CI | Rejected |
| Keep the existing Proptest/load coverage only | No nightly dependency | Leaves discovery and UB coverage at ADR-0114 levels | Rejected |

## Decision

1. Add `fuzz/` with two libFuzzer targets: `nexus` parses arbitrary UTF-8
   text, and `event_log` deserializes and validates an event log.
2. Add `tools/fuzz.sh <target> [runs]` as an opt-in local runner.
3. Add `tools/miri.sh`, which runs the model and Nexus library tests under
   Miri with isolation disabled.
4. Add `tools/sanitize.sh`, which runs the model and Nexus library tests with
   AddressSanitizer and leak detection disabled.
5. Add a `hardening` CI job that runs both fuzz targets for 1,000 runs, Miri,
   and ASan on Linux. The default `verify.sh` gate remains unchanged.
6. Do not claim whole-workspace Miri or sanitizer coverage. Crates that own
   processes, sockets, and filesystem state remain covered by their regression
   suites.

## Assumptions

- A1: The model and Nexus crates cover the attacker-controlled parsing path.
- A2: A 1,000-run fuzz smoke test is a regression signal, not proof of
  correctness; longer campaigns remain an operator choice.
- A3: Disabling Miri isolation is required because Proptest touches the
  current directory; the tests do not use the network.
- A4: AddressSanitizer leak detection would report intentional test-harness
  allocations, so it is disabled while memory-error detection stays enabled.

## Consequences

- Positive: parser crashes, UB, and heap errors get a dedicated signal.
- Positive: the default developer gate stays fast.
- Positive: the hardening scope and its limits are explicit.
- Negative: the CI hardening job needs a nightly toolchain and adds runtime.
- Negative: filesystem, socket, and subprocess code is outside Miri/ASan.
- Negative: fuzz corpora are local artifacts and are not committed.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Arbitrary Nexus input does not crash the parser | libFuzzer | `tools/fuzz.sh nexus 1000` completed without a crash | PASS |
| V-2 | Arbitrary event-log JSON does not crash parsing/validation | libFuzzer | `tools/fuzz.sh event_log 1000` completed without a crash | PASS |
| V-3 | Model and Nexus tests have no detected UB | Miri | `tools/miri.sh` passed 7 Nexus tests | PASS |
| V-4 | Model and Nexus tests have no detected address errors | ASan | `tools/sanitize.sh` passed 7 Nexus tests | PASS |
| V-5 | CI runs the hardening checks | Workflow inspection | `hardening` job in `.github/workflows/ci.yml` | PASS |

## Revisit triggers

- Miri or ASan can run a broader crate without unsupported operations.
- A fuzz target finds a crash or a sanitizer finds a memory error.
- The hardening job exceeds the CI time budget.
- The parser moves to a different crate.

## Rollback

Remove `fuzz/`, the three scripts, and the `hardening` job. Proptest and the
load test from ADR-0114 remain. Runtime formats and public APIs are unchanged.
