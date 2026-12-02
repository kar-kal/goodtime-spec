# ADR-0110: Core binary and extension boundary

- Status: accepted (superseded in part by ADR-0111)
- Date: 2026-12-02
- Validation: PASS

## Context

The trust work added remote stores, a TLS control channel, tenant deployment,
Sigstore release jobs, and remote artifact adapters. An audit found two pieces
of code with no production caller and one boundary problem:

- `gts-port` defined platform traits but was used only by its own test.
- `StatelessCapabilityAuthority` was an experimental HMAC token authority with
  no production caller; signed grants and leases are the supported path.
- The remote adapters pulled PostgreSQL and rustls into the default `gts`
  binary even though no CLI command uses them.
- Env-controlled crash and I/O fault hooks were compiled into release binaries.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Core crate plus optional `gts-remote` | Clear default binary and optional infrastructure | Remote users add a dependency | Chosen |
| Keep remote modules in `gts-runtime` | Single crate | PostgreSQL/rustls in every binary | Rejected |
| Feature flags in one crate | No new crate | Cargo feature combinations and test duplication | Deferred |
| Delete remote functionality | Smallest tree | Loses executed remote evidence | Rejected |

> ADR-0111 later removed the `gts-remote` crate; the core boundary and
> dead-code removals below still hold.

## Decision

1. The **core product** is: `gts-model`, `gts-nexus`, `gts-store`,
   `gts-workflow`, `gts-evidence`, `gts-capability`, `gts-kernel`,
   `gts-proof`, `gts-verify`, `gts-identity`, `gts-artifact`,
   `gts-runtime`, and the `gts` CLI.
2. Move remote adapters to the optional **`gts-remote`** crate:
   `remote_store`, `control_net`, and `remote_artifacts`. The default
   binary does not depend on PostgreSQL, rustls, or rcgen.
3. Remove the `gts-app` facade; callers use `gts-kernel` directly.
4. Remove `gts-port`; the supported extension contracts are the kernel ports
   (`StorePort`, `ArtifactPort`, `WorkspacePort`, `TreePort`,
   `TestRunner`, `EvidencePort`, `BundleDestinationPort`) and the host
   protocol/broker.
5. Remove `StatelessCapabilityAuthority`; signed work grants and leases are the
   only supported remote execution authorization. ADR-0045 is superseded in
   this part by this ADR.
6. Remove the plaintext control-channel transport; only TLS/mTLS remains.
7. Compile crash and I/O fault hooks only in debug builds. Release binaries
   have no environment-triggered fault paths.
8. Keep deployment and release assets (`deploy/tenant`, Sigstore workflow,
   power-loss scripts) outside the core crates.
9. Keep ADRs as historical records; the decision register states the current
   boundary.

## Assumptions

- A1: Remote store/control/artifact users can depend on `gts-remote`
  explicitly.
- A2: Debug builds are acceptable for fault-injection tests.
- A3: Kernel ports and the host protocol cover current extension needs.

## Consequences

- Positive: The default binary has a smaller dependency and attack surface.
- Positive: Two dead code paths and one redundant control transport are gone.
- Positive: `gts-kernel` is the only application authority; there is no
  re-export crate in the call chain.
- Positive: Release builds cannot be crashed or faulted by environment
  variables.
- Positive: Remote functionality stays available as an explicit extension.
- Negative: Remote users must add a second crate.
- Negative: Removing `gts-port` is a breaking API change for any external
  consumer; none exists in this repository.
- Negative: Fault-injection tests must run in debug mode.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The workspace still builds and passes | Full verification | `./tools/verify.sh` | PASS |
| V-2 | The default binary has no PostgreSQL or rustls dependency | `cargo tree -p goodtime-spec` | no `postgres`/`rustls` edge | PASS |
| V-3 | Remote adapters still pass in isolation | `cargo test -p gts-remote` | all remote tests pass | PASS |
| V-4 | Release builds omit fault hooks | `cargo check --release -p gts-store -p gts-runtime` | release check passes | PASS |

## Revisit triggers

- A CLI command needs remote store/control/artifacts by default.
- An external consumer needs a stable `gts-port`-style SDK.
- A feature flag is preferred over a separate crate.
- Fault injection needs to run against a release binary.

## Rollback

Restore `gts-port`, the stateless authority, and the remote modules in
`gts-runtime`. The default dependency boundary and release fault-hook
compilation are independent changes and can be reverted separately.
