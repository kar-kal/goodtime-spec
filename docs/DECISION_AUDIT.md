# Decision audit — 2026-11-29

## Scope

This audit covers the decisions that shaped the initial native runtime. It
separates what is proven now from what is merely intended.

## Verified now

| Decision | Evidence | Result |
|---|---|---|
| Native runtime | No external workflow CLI dependency; architecture boundary test | PASS |
| Nexus + event log | Deterministic roundtrip; tamper detection; recovery | PASS |
| Code + Docs first | Both vertical slices execute end to end | PASS |
| Rust foundation | fmt, Clippy, tests and release build | PASS |
| Dual projections | stale evidence blocks delivery; refresh preserves delivered history | PASS |
| Tree freshness | content change invalidates observations and semantic evidence | PASS |
| Atomic optimistic store | journal roll-forward and stale-writer rejection | PASS |
| Default evidence scope | review and dist artifacts do not invalidate code evidence | PASS |
| Semantic survivor review | accepted/equivalent pass; test_gap/unknown/no_tests stay red; stale and unknown reviews reject | PASS |
| Observed semantic execution | exact argv/exit/output receipt; nonzero, timeout, tree change and declaration change record nothing | PASS |
| Execution policy | custom/external default deny; trusted policy changes; conflicting downgrade rejects atomically | PASS |
| Evidence scope | include/exclude/reinclude work; safety paths cannot be restored; effective-set change stales evidence | PASS |
| Diagnostics | report/next/doctor share one assessment; next cannot recommend invalid delivery; doctor separates structure from gates | PASS |
| Schema migration | current-only reads; dry-run/backup; event rows preserved; unknown schemas rejected | PASS |

## Open risks

| Risk | Impact | Required evidence before closure |
|---|---|---|
| Capabilities are role-only | Replay and cross-scope authorization are not yet enforceable | single-use typed capability registry and negative tests |
| Policy changes are declaration rewrites | Compliance history is not yet first-class | policy-change events if audit requirements demand them |
| Broad reinclude patterns can reintroduce noise | Users may weaken freshness accidentally | presets or warnings for broad reincludes |
| Crash recovery is simulated, not process-killed | Real fsync/rename failure windows remain uncertain | crash matrix and fault injection |
| Runners have no timeout/cancellation contract | A hung test can block the runtime | bounded execution and cancellation tests |

## Decisions not yet validated

- Mutation algorithm correctness remains outside the runtime; only execution provenance and report shape are validated.
- Platform-neutral host protocol.
- Generic research/operation profiles.

These remain OPEN and must not be presented as existing capabilities.

## Next gate

Gate 1 is complete. Gate 2 starts with authority and lifecycle: typed single-use
capabilities, exact approval challenges, child session lifecycle, strict review,
escalation, plan revision, and cycle close. The first decision must define the
capability binding and replay model before any platform adapter is added.
