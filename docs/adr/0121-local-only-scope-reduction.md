# ADR-0121: Local-only scope reduction

- Status: accepted
- Date: 2026-12-04
- Validation: PASS

## Context

The project is in a developer-stage cleanup. Remote worker execution, the typed
SDK, tenant containers, and the Linux VM power-loss harness were implemented but
are not part of the product's supported operating model. Keeping their runtime
paths, public APIs, installer binaries, CI jobs, and documentation would leave
half-supported surfaces that are expensive to maintain and easy to misconfigure.

The verifier still needs to read the event schema it produces. The decision
therefore removes producers and runtime features, not the core event log or
bundle format.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Remove remote workers, SDK, tenant containers, and Linux VM power-loss; keep a local-only runtime | Smallest supported surface; one execution model; fewer binaries and CI jobs | Breaking feature removal; old artifacts containing worker events are no longer accepted | Chosen |
| Keep optional features behind flags | No removal | Permanent maintenance and security surface for features nobody supports | Rejected |
| Keep only documentation warnings | Minimal code change | Runtime paths remain and will drift | Rejected |

## Decision

1. Remove the remote worker runtime: worker pool, persistent worker protocol,
   control channel, durable worker journal, worker grants/receipts, worker
   enrollment/revocation, worker health, and the `gts-worker` binary.
2. Remove the typed SDK (`gts_runtime::sdk`).
3. Remove tenant container isolation (`deploy/tenant` and its CI job).
4. Remove the Linux VM power-loss script and its release test. Keep the macOS
   APFS image power-loss check.
5. Remove worker events, worker receipt fields, worker grant types, and worker
   verification from the model and verifier. New artifacts are authoritative;
   old artifacts containing worker events are not supported.
6. Keep work leases, review attestations, checkpoints, witnesses, signed
   bundles, local test execution, the broker, and the OpenCode adapter.
7. Keep three binaries: `gts`, `gts-verify`, and `gts-identity`.
8. Bump the workspace and adapter version to `0.2.0` and publish it as
   `v0.2.0`.

## Assumptions

- A1: There are no external consumers of the removed runtime features.
- A2: Developer-stage artifacts may be regenerated; old worker events do not
  need to remain verifiable.
- A3: Local test execution and the broker cover the supported workflows.
- A4: The macOS image check is sufficient power-loss evidence for the current
  stage.

## Consequences

- Positive: one execution model, three binaries, fewer capabilities and events.
- Positive: installer, release smoke, CLI, broker, adapter, and docs agree.
- Positive: the worker protocol and journal can no longer drift or be
  misconfigured.
- Negative: old bundles containing worker events fail to deserialize.
- Negative: remote execution, SDK clients, and tenant isolation require a new
  ADR and a git restore if reintroduced.
- Negative: Linux VM power-loss coverage is removed.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The workspace compiles without worker/SDK/tenant code | `cargo check --workspace --all-targets` | exit 0 | PASS |
| V-2 | The full suite passes | `./tools/verify.sh` | exit 0 | PASS |
| V-3 | The installer and release package contain three binaries | release/install tests | `install smoke: ok`; release tests pass | PASS |
| V-4 | New bundles verify | `gts-verify` on a fresh bundle | `tools/first_run.sh` | PASS |
| V-5 | CI passes without tenant or worker jobs | CI | runs 47326878693 and 47334225947 | PASS |
| V-6 | Release assets contain three binaries and install | release workflow and local install | run 47331574653; `gts 0.2.0`; `Verified OK` | PASS |

## Revisit triggers

- Remote execution or an external SDK becomes a supported product requirement.
- Multi-tenant hosting becomes a product requirement.
- A physical Linux power-loss claim is required.

## Rollback

Revert this decision and the removal commits, or restore the removed modules
from git history. Reintroduce the features through a new ADR that restores
their events, capabilities, tests, and release binaries together.
