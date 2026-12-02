# ADR-0106: Cross-platform CI hardening and dependency refresh

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

The first real GitHub Actions run exposed issues that local macOS checks could
not see: a new clippy lint on Rust 1.100, unmaintained and vulnerable crypto
dependencies in the advisory database, missing cargo-built helper binaries on a
clean runner, Windows path and CRLF assumptions in tests, a Windows artifact
write race, and worker tests that ignored the per-command timeout.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Fix portability and dependency findings | CI is a real gate on all three platforms | More code and test changes | Chosen |
| Ignore advisories and skip Windows-only failures | Faster green build | Hides real supply-chain and platform defects | Rejected |
| Run only Linux CI | Cheap | No Windows or macOS runtime evidence | Rejected |

## Decision

1. Replace `chrono` with `time` and keep second-precision RFC3339 timestamps.
2. Upgrade `ed25519-dalek` to 3.0 and `pkcs8` to 0.11, which moves
   `curve25519-dalek` to 5.1.0 and clears RUSTSEC-2026-0620.
3. Use `CARGO_BIN_EXE_*` for the store crash, store GC, and worker helpers.
4. Treat concurrent artifact writes as idempotent when another writer wins the
   content-addressed rename.
5. Honor the per-command timeout in the worker transport.
6. Make test fixtures portable:
   - pass paths as shell arguments instead of embedding backslashes;
   - build remote bundle keys with `Path::join`;
   - disable `core.autocrlf` in worktree tests;
   - write semantic gate output as bytes;
   - use a worker startup delay instead of a shell wrapper;
   - allow slower Windows process startup.
7. Re-exec the release virtualenv as a child on Windows instead of `os.execv`.
8. Run workspace tests with `--no-fail-fast` so one run reports all failures.

## Assumptions

- A1: CI runners are allowed to download crates, advisories, Python, and npm
  packages.
- A2: Windows paths may contain backslashes and Git may convert line endings
  unless `core.autocrlf` is disabled.
- A3: The per-command timeout is the intended bound for command transport.

## Consequences

- Positive: The same test suite passes on Linux, macOS, and Windows CI.
- Positive: The advisory database reports no findings.
- Positive: Worker command timeouts are enforced on every platform.
- Positive: Concurrent artifact writes are safe on Windows.
- Negative: The suite runs more Windows-specific branches and takes longer.
- Negative: The worker startup delay is a test-oriented option.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | No known dependency advisories remain | `./tools/dependency_audit.sh` | `advisories ok, bans ok, licenses ok, sources ok` | PASS |
| V-2 | The workspace passes locally | Full verification | `./tools/verify.sh` exit 0; 320 Rust tests; 22 release tests | PASS |
| V-3 | Linux, macOS, and Windows CI pass | GitHub Actions run 46852448302 | all seven jobs success | PASS |
| V-4 | Windows worker and artifact behavior is exercised | Windows CI job | worker, artifact, worktree, and bounded tests pass | PASS |

## Revisit triggers

- A new Rust stable lint or advisory.
- Git line-ending policy changes.
- Worker protocol timeout semantics.
- New Windows-only process or filesystem behavior.

## Rollback

Revert the dependency and test changes. The event schema, bundle format, and
store format are unchanged.
