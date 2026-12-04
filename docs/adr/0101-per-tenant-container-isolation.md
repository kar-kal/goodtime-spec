# ADR-0101: Per-tenant container isolation

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

`MultiRunAuthority` isolates runs by root path, slug, and symlink checks, but
runs under the same host user can still read each other's directories. Gate 16
needs a deployment boundary, not only a namespace convention.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| One container per tenant with separate data dirs and internal networks | Filesystem, process, capability, and network boundaries | Container runtime required; images need maintenance | Chosen |
| Same-host directories only | No infrastructure | A compromised tenant process reads siblings | Rejected |
| Separate physical hosts per tenant | Strongest isolation | Cost and orchestration overhead | Deferred |
| One container for all tenants | Simple | No cross-tenant boundary | Rejected |

## Decision

1. Add `deploy/tenant/Dockerfile`: Debian slim, non-root UID 10001, only the
   `gts` binary, workdir `/data/tenant`.
2. Add `deploy/tenant/compose.yaml` with two services:
   - separate host data directories mounted at `/data/tenant`;
   - separate internal Docker networks;
   - read-only root filesystem;
   - `cap_drop: ALL`;
   - `no-new-privileges:true`;
   - `/tmp` tmpfs;
   - non-root UID/GID from the host.
3. Add `deploy/tenant/check.sh` to start both containers and assert:
   - each tenant sees only its own marker;
   - sibling mount paths do not exist;
   - the root filesystem is not writable;
   - the other tenant's service name does not resolve;
   - no shared `/host-tenants` path exists.
4. Add a CI `tenant-isolation` job that builds the release binary and runs the
   container check.
5. Add static manifest tests to `verify.sh` for environments without Docker.

## Assumptions

- A1: Docker/Compose is available in CI and production; macOS can use the native `container` CLI.
- A2: The host data directories are created with the container UID/GID.
- A3: Internal Docker networks do not provide cross-service DNS.

## Consequences

- Positive: A tenant process cannot see sibling mounts or service names.
- Positive: Root filesystem writes and capability escalation are blocked.
- Positive: Local static checks catch manifest drift.
- Negative: This is container isolation, not VM or hardware isolation.
- Negative: No Kubernetes/Helm manifests or secret manager.
- Negative: Local macOS has no Docker, so container execution is CI-only.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Both tenants have separate mounts, networks, and hardening | Static manifest test | `test_release_tenant` | PASS |
| V-2 | Cross-tenant, read-only, and DNS checks exist | Script inspection test | `test_cross_tenant_and_read_only_checks_are_present` | PASS |
| V-3 | Container check is wired into CI | CI job inspection | `tenant-isolation` job | PASS |
| V-4 | macOS native containers isolate the same tenants, including DNS | `deploy/tenant/check_apple.sh` | `apple container isolation: ok`; sibling name lookup fails both ways | PASS |
| V-5 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Kubernetes/Helm or VM isolation.
- Secret management and per-tenant quotas.
- Windows container support.
- Network policy beyond internal DNS isolation.

## Rollback

Remove `deploy/tenant` and the CI job. The logical `MultiRunAuthority`
isolation remains; no runtime or bundle format changes.
