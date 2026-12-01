# ADR-0095: Windows CI, reproducible builds, and dependency policy

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

The CI matrix already listed Windows, but the workspace did not compile its
tests there: several Unix-only imports and `std::os::unix` uses were not
cfg-gated. There was no reproducible-build measurement and no committed
dependency advisory/license/source policy.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| cfg-gate Unix-only tests and run the existing matrix on Windows | Real Windows compile/test coverage | Windows-only failures depend on CI | Chosen |
| Add a separate Windows compile-only job | Fast signal | Does not run the runtime tests | Rejected as the only gate |
| Compare two release builds with remapped paths and `SOURCE_DATE_EPOCH=0` | Measurable reproducibility | Rebuilds dependencies twice | Chosen |
| Use `cargo deny` for advisories, licenses, bans, and sources | One policy file and CI gate | Advisory DB needs network freshness | Chosen |

## Decision

1. Gate Unix-only tests and imports with `cfg(unix)`; keep portable tests on
   all platforms.
2. Require `cargo clippy --workspace --all-targets --target
   x86_64-pc-windows-gnu -- -D warnings` to pass locally; the CI matrix runs
   `./tools/verify.sh` on `windows-latest`.
3. Add `tools/reproducible.sh`: two clean `gts` release builds with
   `SOURCE_DATE_EPOCH=0` and `--remap-path-prefix=<root>=/build/goodtime-spec`,
   then compare SHA-256 hashes.
4. Add `deny.toml` with an explicit license allow-list, crates.io-only sources,
   and advisory checking; add `tools/dependency_audit.sh`.
5. Add a CI `supply-chain` job for `cargo deny` and reproducible builds.
6. Keep release packaging manual-upload-only; this slice adds measurement, not
   publication.

## Assumptions

- A1: Windows runtime tests run in GitHub Actions, not on the local macOS host.
- A2: Reproducibility is measured for the same host, toolchain, and target.
- A3: The advisory database is fetched fresh in CI; local runs may use a cached
  database.

## Consequences

- Positive: Windows is a real compile/test target rather than a matrix entry.
- Positive: Release binaries have a repeatable hash measurement.
- Positive: Dependency licenses, sources, and advisories have a committed policy.
- Negative: Cross-platform binary reproducibility is not measured.
- Negative: Advisory freshness depends on CI network access.
- Negative: Windows-only test failures remain visible only in CI.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The workspace compiles cleanly for Windows | Windows target Clippy | `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` | PASS |
| V-2 | Release builds are byte-reproducible | `tools/reproducible.sh` | `6016ee913a19a8696ea78b8cf25fb8ca36c5227827505e3e37c881f383014d89` twice | PASS |
| V-3 | Dependency policy passes | `cargo deny check bans licenses sources` | bans/licenses/sources ok | PASS |
| V-4 | No known advisories in the cached database | `cargo deny check advisories` | advisories ok | PASS |
| V-5 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Cross-platform or cross-toolchain reproducibility.
- SBOM signing or release publication.
- Advisory exceptions or a pinned database snapshot.
- Windows-only runtime behavior or path semantics.

## Rollback

Remove the supply-chain CI job, scripts, and `deny.toml`; restore any
Unix-only test gating that is no longer needed. No runtime or bundle format
changes.
