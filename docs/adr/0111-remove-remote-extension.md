# ADR-0111: Remove the remote extension

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

ADR-0110 moved remote stores, the TLS control channel, and remote artifacts
into the optional `gts-remote` crate. A follow-up audit found that the crate
had no product entry point: no CLI command constructed its backends, remote
artifacts had no production object-store implementation, and the only remaining
coupling was `gts-remote -> gts-runtime` for the control target. The code
therefore imposed PostgreSQL/rustls maintenance, advisory, and test costs
without serving the core delivery loop.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Remove the remote extension entirely | Smallest dependency and concept surface; no extension-to-product edge | Loses the executed remote store/control/artifact code | Chosen |
| Keep it as an optional crate | Preserves the implemented APIs | Maintains unused code, heavy deps, and a product dependency | Rejected |
| Wire it into the CLI and add a production backend | Makes remote a real product capability | Larger scope and a deployment story not yet requested | Deferred |

## Decision

1. Delete `crates/gts-remote` and its workspace member.
2. Remove the PostgreSQL test job from CI.
3. Keep remote worker execution, signed grants, leases, receipts, and remote
   workspace handles in the core runtime; they are used by the local execution
   plane.
4. Keep ADR-0099, ADR-0100, ADR-0108, and ADR-0109 as design history, marked
   superseded by this ADR.
5. Keep the core artifact deletion path (`ArtifactPort::delete`) and the
   tenancy/container checks; they do not depend on the removed crate.
6. Remove remote store/control/artifact examples and claims from the current
   architecture, operations, threat model, and README.
7. If remote store/control/artifacts return, reintroduce them as a separately
   versioned extension with a real CLI entry point and backend, not as an
   always-present workspace member.

## Assumptions

- A1: Current users need local verifiable delivery, not a hosted multi-tenant
  service.
- A2: Remote worker execution is distinct from a remote state/control service
  and remains useful.
- A3: ADRs are history; deleting code does not require deleting the rationale.

## Consequences

- Positive: The workspace has no PostgreSQL/rustls/rcgen dependency.
- Positive: No extension crate depends on the product runtime.
- Positive: One fewer optional path to maintain and audit.
- Negative: Remote state/control/artifact APIs are no longer available in-tree.
- Negative: Reintroducing them later requires a new crate and release surface.
- Negative: Historical ADRs describe code that no longer exists; the status
  notes make that explicit.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The remote crate is gone | Workspace inspection | no `crates/gts-remote`; no workspace member | PASS |
| V-2 | The default binary and workspace have no PostgreSQL/rustls/rcgen | `cargo tree` | no matching edges | PASS |
| V-3 | The core still passes | Full verification | `./tools/verify.sh` | PASS |
| V-4 | Remote worker execution still works | Worker tests | `cargo test -p gts-runtime --test worker` | PASS |

## Revisit triggers

- A hosted or multi-tenant service becomes a product requirement.
- A production object-store backend and CLI entry point are funded.
- A user needs the remote store/control API in-tree.

## Rollback

Restore `crates/gts-remote`, its workspace member, the PostgreSQL CI job, and the
documentation excerpts from git history. The core crates and event formats are
unchanged.
