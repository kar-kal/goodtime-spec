# ADR-0014: Configurable evidence scope with non-overridable safety paths

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

The default evidence exclusions prevent runtime artifacts from invalidating
their own evidence, but monorepos and generated dependencies need project-specific
scope. A configurable scope must not allow workflow state, review reports, or
Git internals to become code evidence, and must not silently hide real code.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| include + exclude + precise reinclude, safety paths always win | Flexible and safe | Pattern semantics and traversal need care | Chosen |
| Hardcoded scope only | Simple | Cannot represent real project layouts | Rejected |
| Free-form excludes only | Flexible | Can hide code and cannot re-add generated dependencies | Rejected |
| Global scope configuration | Convenient | Not portable per run | Rejected |

## Decision

Add an `EvidenceScope` declaration with `include`, `exclude`, and
`reinclude` glob lists. Defaults include everything and apply conventional
build/cache exclusions. Safety paths (`.git`, `.goodtime`, lock files, and
`reviews`) can never be re-included. Reinclude may override conventional or
project excludes for a precise path. Scope changes alter the digest whenever the
effective file set changes.

## Assumptions

- A1: Glob matching is deterministic and path-based.
- A2: Safety paths are few and unambiguous.
- A3: Users can express generated dependencies as precise reincludes.
- A4: Walking outside git may visit excluded trees but must not hash them.

## Consequences

- Positive: portable project scope, safe defaults, generated dependency support.
- Negative: pattern configuration adds UX and validation surface.
- Risk: broad reinclude patterns can reintroduce build noise or hide mistakes.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Default scope preserves current behavior | Existing tree and vertical-slice tests | full suite | PASS |
| V-2 | Include narrows the effective file set | Unit test | scope test | PASS |
| V-3 | Exclude removes a real code path and changes digest | Unit test | scope test | PASS |
| V-4 | Reinclude restores a precise generated file | Unit test | scope test | PASS |
| V-5 | Safety paths cannot be re-included | Validation test | scope test | PASS |
| V-6 | Scope roundtrips through Nexus | Nexus test | scope roundtrip | PASS |
| V-7 | Meta/operator can change scope; others cannot | Policy test | scope test | PASS |
| V-8 | Scope change with conflicting evidence stales delivery | Integration test | scope freshness test | PASS |

## Revisit triggers

- Glob semantics prove confusing or ambiguous.
- Traversal cost dominates large repositories.
- Users need inheritance across runs or workspaces.

## Rollback

Keep safety paths and content anchoring. Simplify patterns or add presets; do
not return to a hardcoded scope or allow safety reinclude.
