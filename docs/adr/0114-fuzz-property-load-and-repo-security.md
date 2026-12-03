# ADR-0114: Fuzz/property tests, load checks, and repository security

- Status: accepted
- Date: 2026-12-03
- Validation: PASS

## Context

The core had strong regression and fault tests, but no property-based coverage
for parsers and path validation, no scale check for long event chains, and no
automated dependency or secret scanning on the public repository.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Proptest path/parser properties, a 10k-event load test, Dependabot, and GitHub secret scanning | Catches malformed input and dependency/secret regressions | CI time and a new dev dependency | Chosen |
| Rely only on example-based tests | No new dependencies | Misses range/edge inputs | Rejected |
| Add a full libFuzzer suite | Strongest discovery | Nightly toolchain and corpus infrastructure | Deferred |

## Decision

1. Add Proptest properties for archive path validation and arbitrary Nexus
   input (must not panic).
2. Add a 10,000-event hash-chain load test with a generous budget to catch
   quadratic behavior.
3. Add `.github/dependabot.yml` for Cargo, the OpenCode npm package, and GitHub
   Actions.
4. Enable Dependabot security updates, secret scanning, and secret scanning
   push protection on the public repository.
5. Keep `cargo-deny` as the dependency policy gate.
6. Do not add a full fuzzing corpus or nightly CI in this round.

## Assumptions

- A1: Proptest with a bounded case count is acceptable in the normal test suite.
- A2: The load test budget is generous enough for Windows CI.
- A3: GitHub secret scanning is available for the public repository.

## Consequences

- Positive: Path traversal and parser panic regressions get broader coverage.
- Positive: Long event chains have a visible scale check.
- Positive: Dependency and secret alerts are automated.
- Negative: Proptest increases dev dependency surface.
- Negative: A 10k-event test adds a small amount of test time.
- Negative: LibFuzzer/Miri/sanitizers remain future work.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Arbitrary archive paths are accepted only when safe | Proptest | `arbitrary_paths_are_accepted_only_when_all_components_are_normal` | PASS |
| V-2 | Arbitrary Nexus text never panics | Proptest | `arbitrary_text_never_panics` | PASS |
| V-3 | 10k events validate within budget | Load test | `ten_thousand_events_validate_without_quadratic_blowup` | PASS |
| V-4 | Repository security scanning is enabled | GitHub API | Dependabot, secret scanning, push protection enabled | PASS |

## Revisit triggers

- A fuzz target or corpus is added.
- Miri/sanitizer CI is introduced.
- Event counts exceed the load-test assumptions.
- GitHub security features change.

## Rollback

Remove the Proptest/load tests and Dependabot configuration, and disable the
repository security settings. The runtime format is unchanged.
