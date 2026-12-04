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
| Run ASan on the whole workspace and Miri on every crate Miri can execute | Broadest practical coverage; explicit exclusions; bounded CI time | Nightly job; five crates cannot run under Miri | Chosen |
| Run Miri on the whole workspace | Uniform rule | Miri cannot model process spawn, git, or several filesystem operations; the job would always fail | Rejected |
| Keep the existing Proptest/load coverage only | No nightly dependency | Leaves discovery and UB coverage at ADR-0114 levels | Rejected |

## Decision

1. Add `fuzz/` with four libFuzzer targets: `nexus` parses arbitrary UTF-8
   text, `event_log` deserializes and validates an event log, `archive` streams
   arbitrary archive bytes through the bundle verifier, and `bundle_manifest`
   deserializes manifests and signatures.
2. Add `tools/fuzz.sh <target> [runs]` as an opt-in local runner.
3. Add `tools/miri.sh`, which runs library unit tests for every crate Miri can
   execute: artifact, capability, host protocol, identity, model, Nexus, proof,
   runtime installer, verifier, and workflow.
4. Disable hardware crypto target features for Miri so Ed25519 and SHA tests
   take portable code paths: `-sha2` on aarch64 and `-sha,-avx2` on x86_64.
5. Add `tools/sanitize.sh`, which runs the complete workspace test suite,
   including integration tests, with AddressSanitizer and leak detection
   disabled.
6. Add `tools/hardening_scope.py`, which fails if any workspace crate is not
   classified as Miri-covered or Miri-excluded. The exclusions are `gts-broker`
   (process spawn), `gts-evidence` (git and real workspace capture),
   `gts-kernel` (semantic command execution), `gts-store` (directory fsync is
   rejected on Linux), and `goodtime-spec` (binary crate with no library test
   target).
7. Add a `hardening` CI job that runs all four fuzz targets for 1,000 runs, the
   Miri matrix, and full-workspace ASan on Linux. The default `verify.sh` gate
   remains fast; `verify.sh` only checks the coverage classification.

## Assumptions

- A1: The Miri-covered crates include the attacker-controlled parsing path and
  the portable trust primitives.
- A2: A 1,000-run fuzz smoke test is a regression signal, not proof of
  correctness; longer campaigns remain an operator choice.
- A3: Disabling Miri isolation is required because Proptest touches the
  current directory; the tests do not use the network.
- A4: AddressSanitizer leak detection would report intentional test-harness
  allocations, so it is disabled while memory-error detection stays enabled.
- A5: Disabling hardware crypto features changes performance, not semantics;
  the normal and ASan suites still exercise the accelerated paths.

## Consequences

- Positive: parser crashes, UB, and heap errors get a dedicated signal.
- Positive: ASan covers the whole workspace, including integration tests.
- Positive: every crate has an explicit Miri classification, so coverage
  cannot silently shrink.
- Positive: the default developer gate stays fast.
- Negative: the CI hardening job needs a nightly toolchain and adds runtime.
- Negative: broker, evidence, kernel, store, and the CLI binary remain outside Miri
  because their tests spawn processes or invoke git.
- Negative: fuzz corpora are local artifacts and are not committed.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Arbitrary Nexus input does not crash the parser | libFuzzer | `tools/fuzz.sh nexus 1000` completed without a crash | PASS |
| V-2 | Arbitrary event-log JSON does not crash parsing/validation | libFuzzer | `tools/fuzz.sh event_log 1000` completed without a crash | PASS |
| V-3 | Miri-covered crates have no detected UB | Miri | `tools/miri.sh` passed the 10-crate matrix | PASS |
| V-4 | The whole workspace has no detected address errors | ASan | `tools/sanitize.sh` passed the complete workspace suite | PASS |
| V-5 | CI runs the hardening checks | Workflow inspection | `hardening` job in `.github/workflows/ci.yml` | PASS |
| V-6 | Every crate has a Miri classification | Coverage check | `tools/hardening_scope.py` reports 10 covered, 5 excluded | PASS |
| V-7 | Hardware crypto does not block Miri | Feature flags | `gts-identity` passed 9 tests with `-sha2` | PASS |
| V-8 | Arbitrary archive bytes do not crash the streaming verifier | libFuzzer | `tools/fuzz.sh archive 1000` completed without a crash | PASS |
| V-9 | Arbitrary manifest/signature JSON does not crash deserialization | libFuzzer | `tools/fuzz.sh bundle_manifest 1000` completed without a crash | PASS |

## Revisit triggers

- Miri gains support for process spawn, git, or the excluded filesystem
  operations.
- A fuzz target finds a crash or a sanitizer finds a memory error.
- The hardening job exceeds the CI time budget.
- The parser moves to a different crate.

## Rollback

Remove `fuzz/`, the three scripts, the coverage check, and the `hardening` job.
Proptest and the load test from ADR-0114 remain. Runtime formats and public APIs
are unchanged.
