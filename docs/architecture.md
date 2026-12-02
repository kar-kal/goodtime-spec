# Architecture

`goodtime-spec` is a modular monolith with one binary and one transaction boundary.

## Crates

- `gts-model`: declarations, typed events, hash-chain primitives, graph validation.
- `gts-nexus`: strict parser and deterministic serializer for `run.nexus`.
- `gts-capability`: role/action authorization plus typed single-use capability reservations.
- `gts-workflow`: event replay and node/run status projections.
- `gts-evidence`: tree snapshots, test execution, freshness and assurance checks.
- `gts-store`: advisory locking, optimistic concurrency, journaling and atomic IO.
- `gts-artifact`: content-addressed evidence storage.
- `gts-proof`: Merkle snapshots and bundle manifests.
- `gts-verify`: standalone, runtime-independent directory/compressed bundle verification.
- `gts-identity`: Ed25519 principal keys and signed review attestations.
- Strict review quorum counts attested principals; the runtime and `gts-verify`
  both reject tampered or mismatched review claims.
- Strict execution uses Ed25519 work leases issued by the local authority and
  signed use proofs from the worker; leases bind run, node, round, tree, session,
  actions, and expiry. `gts-verify --authority-key` pins the issuer offline.
- The broker forwards `lease.issue`, `lease.revoke`, and optional `lease` /
  `lease_use` start arguments without owning worker keys or bypassing
  application authorization.
- Lease revocation is an event; `start` and `produce` fail closed after
  revocation, while `gts-verify` checks revocation ordering offline.
- Authority rotation is a signed chain; historical lease issuers remain valid
  before their rotation, and `gts-verify` walks the chain from an initial key.
- `gts-port`: platform-neutral capability contracts.
- `gts-host-protocol`: versioned stdio JSON-RPC DTOs and framing.
- `gts-broker`: policy delegation, capability negotiation and idempotency.
- `gts-kernel`: workflow authority, evidence, delivery, leases, and lifecycle;
  clock, test execution, store state, tree capture, artifact writes, and
  evidence assessment, workspace reads, bundle export inputs, and state reads are
  replaceable kernel ports; bundle entries stream from workspace and artifact
  sources with per-entry hash verification, and bundle output is delegated to a
  destination port.
- `gts-app`: runtime-facing facade that re-exports the kernel; no policy.
- `gts-runtime`: CLI dispatch, plugin-host framing, broker composition, remote
  pooled persistent test/command worker protocol with bounded responses,
  per-request cancellation, durable bounded idempotent replay, transport retries,
  worker token authentication, signed authority/worker identity, action-scoped
  enrollment grants with live and push revocation, authority trust anchors, a
  derived worker registry, multi-run authority composition over isolated roots,
  a versioned remote store adapter with in-memory and PostgreSQL backends, an evaluated trust-anchor path for hardware
  keys and SSO, a typed SDK over the host protocol, CLI authority management, per-tenant
  container isolation, Sigstore keyless release verification, Windows-target CI,
  reproducible release measurement, a dependency policy, a versioned grant
  control channel, a TLS-capable networked HMAC control transport, run/node scopes, signed
  execution receipts, remote workspace handles, kernel
  test/effect composition, a crash-consistent worker journal with status
  reporting, fsync/I/O fault evidence, and block-image reattach checks, remote-capable bundle sinks,
  tenant-scoped remote artifacts with physical GC, and archive inventory, pooled worker health, audit export, and process-group
  cleanup.
- `gts-cli`: thin binary entry point into the runtime.

Signed checkpoints can anchor the event prefix and tree outside the authority's
sole control; `gts-verify --checkpoint` checks the prefix and, when the bundle
is exactly at that seq, the tree/Merkle root. Independent software witnesses can
co-sign a checkpoint and satisfy a configurable threshold.

See `THREAT_MODEL.md` for assets, threats, and residual risks, and
`OPERATIONS.md` for runbooks and release acceptance.

## Truth model

| Fact | Owner |
|---|---|
| Requirements, scenarios, nodes, tests, gates | `run.nexus` |
| Workflow history | event log |
| Test observations | event log |
| Semantic measurements | event log + external report |
| Review reports | workspace artifact + event hash |
| Current node status | `gts-workflow` projection |
| Current assurance | `gts-evidence` projection |
| Delivery | intersection of workflow, assurance, review, gates and artifacts |

No command stores a second copy of a derived status.
