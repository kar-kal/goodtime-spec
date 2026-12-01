# ADR-0090: Multi-run authority composition

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

An `App` root owns one run's `.goodtime` state, and its authority key lives
inside that root. Multiple concurrent runs therefore could not share one
authority key, and there was no supported way to create or open several runs
under one authority. Cycle renewal archives a run but does not provide
concurrent, isolated run roots.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Compose one authority base with isolated `runs/<slug>` roots and shared key paths | Concurrent runs share an anchor while stores stay isolated; local single-run remains the default | Callers must choose a tenant/run; rotation distribution remains manual | Chosen |
| Put all runs under one `.goodtime` namespace | One directory | Large store, capability, and archive refactor; cross-run isolation harder to audit | Deferred |
| Give every run its own authority key | Simple isolation | No shared anchor or cross-run trust | Rejected |
| Add a database-backed tenant service | Central control | Deployment and migration surface beyond this gate | Deferred |

## Decision

1. Add `MultiRunAuthority` in `gts-runtime`:
   - base contains `authority.pk8.pem`, `authority.spki.pem`, and `runs/`;
   - missing key material is generated once with private mode 0600;
   - an incomplete key pair fails closed.
2. Add `App::with_authority_paths(private, public)`; the default remains
   `<root>/.goodtime/authority.*`, preserving single-run behavior.
3. `create_run(name, kind, profile)` slugifies the name, creates exactly one
   `runs/<slug>` directory, and initializes the run with shared authority paths.
4. `open_run(slug)` validates the slug, rejects symlinked or non-directory run
   roots, and opens a run-scoped `App` with durable capabilities.
5. `list_runs()` enumerates only direct, plain run directories and returns the
   run names from their own state.
6. Each run keeps its own event log, artifacts, workspace, and capability store;
   only the authority key pair is shared.
7. Keep local single-run mode as the default; CLI and remote store composition
   remain later work.

## Assumptions

- A1: A slug is a stable tenant/run identifier for this composition layer.
- A2: Filesystem ownership and permissions isolate tenants until a service
  boundary is introduced.
- A3: Rotation and revocation distribution across runs is handled by a later
  distribution mechanism.

## Consequences

- Positive: Concurrent runs can share one authority anchor.
- Positive: Run state remains isolated by construction.
- Positive: Single-run roots and existing bundles are unchanged.
- Negative: No OS-level or network tenant isolation.
- Negative: Authority rotation in one run is not automatically announced to
  sibling runs.
- Negative: No CLI surface yet for creating or listing authority runs.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Concurrent runs share an anchor but isolate state | Runtime integration test | `multi_run_authority_isolates_runs_and_shares_an_anchor` | PASS |
| V-2 | Duplicate and symlinked runs are rejected | Runtime integration test | `multi_run_authority_rejects_duplicate_names_and_symlinked_runs` | PASS |
| V-3 | Shared-anchor bundles verify with the authority key | Same test | `gts_verify::Verifier::verify_trusted` with `authority_ok: Some(true)` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- CLI or service commands for authority/run management.
- Cross-run authority rotation and revocation distribution.
- Remote store adapters or database-backed tenants.
- OS/network isolation and tenant quotas.

## Rollback

Remove `MultiRunAuthority`, `App::with_authority_paths`, and the composition
tests. Existing single-run roots continue to use their local authority files.
