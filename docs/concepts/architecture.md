# Architecture

`goodtime-spec` is a modular monolith with one kernel transaction boundary and a
small set of process entry points. A run is declared in Nexus; workflow facts
and evidence observations are appended to a hash-chained event log. Status and
delivery are derived from events, the current workspace tree, independent
review, gates, and the run's assurance profile.

## Process entry points

| Binary | Role | Run state |
|---|---|---|
| `gts` | Core CLI: declarations, evidence, review, delivery, checkpoints, workers, OpenCode install | Reads and mutates through `gts-kernel` |
| `gts-verify` | Standalone directory/compressed bundle verifier | Read-only |
| `gts-identity` | Ed25519 key generation, review attestations, work leases, lease-use proofs | Writes keys and signed claims only |
| `gts-worker` | Persistent remote test/command executor | Executes work; state lives in the event log |

The runtime also exposes a framed stdio plugin host. `gts-broker` composes that
host over `gts-kernel`; the OpenCode adapter and the agent skill are clients of
the same CLI and plugin protocol. The adapter is installed separately from the
skill at `$PREFIX/share/goodtime-spec/opencode`, and the installer registers it
in the global OpenCode config. It creates child sessions without a custom agent;
role metadata, session permissions, broker actors, and attestations carry the
review boundary.

## Layers

```text
Interfaces
  gts · gts-verify · gts-identity · gts-worker
  plugin-host (stdio JSON-RPC) · OpenCode adapter · agent skill

Runtime composition
  gts-runtime
    CLI arguments and command dispatch
    broker composition and plugin-host framing
    pooled remote workers and durable journals
    typed SDK and OpenCode installer

Application
  gts-kernel
    App use cases, policy, lifecycle, delivery
    ports: clock · test runner · store · tree · artifacts
           evidence · workspace · bundle destination

Domain and assurance
  gts-model · gts-nexus · gts-workflow · gts-evidence · gts-capability

Storage, proof, and trust
  gts-store · gts-artifact · gts-proof · gts-identity · gts-verify

Protocol
  gts-host-protocol · gts-broker
```

The core dependency direction is one-way:

```text
gts-cli → gts-runtime → gts-kernel
                         ├→ gts-model / gts-nexus
                         ├→ gts-workflow / gts-evidence
                         ├→ gts-store / gts-artifact / gts-proof
                         ├→ gts-capability
                         └→ gts-identity / gts-verify
```

`gts-verify` does not depend on `gts-kernel` or `gts-runtime`. It can verify a
bundle on a machine that has no runtime, no write access to the original
workspace, and no authority process.

## Crates

- `gts-model`: declarations, typed events, hash-chain primitives, graph validation.
- `gts-nexus`: strict parser and deterministic serializer for `run.nexus`.
- `gts-capability`: role/action authorization plus typed single-use capability reservations.
- `gts-workflow`: event replay and node/run status projections.
- `gts-evidence`: tree snapshots, test execution, freshness and assurance checks.
- `gts-store`: advisory locking, optimistic concurrency, journaling and atomic IO.
- `gts-artifact`: content-addressed evidence storage.
- `gts-proof`: Merkle snapshots and bundle manifests.
- `gts-identity`: Ed25519 principal keys, review attestations, work leases, and
  signed lease-use proofs.
- `gts-verify`: standalone directory/compressed bundle verification, including
  checkpoints, witnesses, leases, receipts, reviews, and revocations.
- `gts-host-protocol`: versioned stdio JSON-RPC DTOs and framing.
- `gts-broker`: policy delegation, capability negotiation and idempotency.
- `gts-kernel`: the application authority for workflow, evidence, delivery,
  leases, and lifecycle. Clock, test execution, store state, tree capture,
  artifact writes, evidence assessment, workspace reads, bundle export inputs,
  and state reads are replaceable kernel ports. Bundle entries stream from
  workspace and artifact sources with per-entry hash verification, and bundle
  output is delegated to a destination port.
- `gts-runtime`: CLI dispatch, plugin-host framing, broker composition, remote
  pooled persistent test/command workers, signed worker grants and receipts, a
  durable idempotent journal, a versioned control channel, a typed SDK,
  multi-run authority composition, and the OpenCode installer.
- `gts-cli`: thin binary entry point into the runtime.

## Transaction boundary

Every run-state mutation crosses `gts-kernel::App` and commits through the store
port:

```text
command
  → App validates the request and current projection
  → append typed events
  → StorePort::commit_expected(expected fingerprint)
      → acquire advisory lock
      → recover interrupted journal entries
      → reject a stale fingerprint (optimistic concurrency)
      → atomically write and sync the transaction journal
      → atomically replace run state
      → atomically replace the event log
      → remove the journal and sync the directory
```

`commit_expected_checked` performs a caller-supplied post-check while the store
lock is still held, which is used for operations such as artifact GC where the
referenced set must not change between the check and the commit. A conflict is
reported as `Conflict`; it never overwrites another writer's state.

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

## Execution and trust

- Strict review quorum counts attested principals; the runtime and `gts-verify`
  both reject tampered or mismatched review claims.
- Strict execution uses Ed25519 work leases issued by the local authority and
  signed use proofs from the worker. Leases bind run, node, round, tree, session,
  actions, and expiry. `gts-verify --authority-key` pins the issuer offline.
- The broker forwards `lease.issue`, `lease.revoke`, and optional `lease` /
  `lease_use` start arguments without owning worker keys or bypassing
  application authorization.
- Lease revocation is an event; `start` and `produce` fail closed after
  revocation, while `gts-verify` checks revocation ordering offline.
- Authority rotation is a signed chain; historical lease issuers remain valid
  before their rotation, and `gts-verify` walks the chain from an initial key.
- Worker grants are action-scoped and can be revoked live or pushed through the
  versioned control channel. Signed receipts bind the grant, request, output,
  and tree, and survive offline verification.
- Capabilities are typed, single-use reservations. Failed commits restore them.
- Signed checkpoints anchor the event prefix and tree outside the authority's
  sole control. `gts-verify --checkpoint` checks the prefix and, when the bundle
  is exactly at that seq, the tree/Merkle root. Independent witnesses can
  co-sign a checkpoint and satisfy a configurable threshold.

## Current module layout

Large runtime and application modules are split by concern while preserving
their public paths.

```text
gts-runtime/src/cli/
  args.rs          clap definitions
  run.rs           application composition and routing
  commands/        one dispatcher per command group
  checkpoint.rs    checkpoint and witness commands
  entrypoints.rs   opencode, authority, and plugin-host entry points
  util.rs          output, JSON, and error helpers

gts-runtime/src/worker/
  protocol.rs      wire types and signing payloads
  connection.rs    one worker process and bounded reads
  pool.rs          idle/active pool state and cancellation
  runner.rs        TestRunner implementation and request lifecycle
  codec.rs         hex and response verification

gts-evidence/src/
  lib.rs           tree anchors and public exports
  runner.rs        command execution, timeouts, process tracking
  assess.rs        test and semantic assessment

gts-broker/src/
  lib.rs           broker state and request entry
  session.rs       session, wait, cancel, notify
  approval.rs      approvals and capabilities
  app.rs           app.invoke routing and authorization
  args.rs          argument helpers
  tests.rs         broker contract tests

gts-identity/src/
  lib.rs           schemas, errors, and helpers
  checkpoint.rs    checkpoints and witnesses
  review.rs        keys and review attestations
  rotation.rs      authority rotation
  worker.rs        worker grants and receipts
  lease.rs         work leases and use proofs

gts-kernel/src/
  lib.rs           App type, errors, and shared helpers
  app.rs           App use cases
  bundle/mod.rs    bundle module root
  bundle/export.rs export, signing, verification, federation
  bundle/retention.rs  retention planning, GC, trash cleanup
  bundle/keys.rs   public-key revocation
  bundle_support.rs  bundle helpers and trusted file IO
  tests.rs         kernel unit tests

gts-model/src/
  types.rs         declarations and enums
  events.rs        typed events and hash chain
  graph.rs         RunGraph validation
  util.rs          IDs, time, hashing

gts-verify/src/
  lib.rs           verifier entry points
  support.rs       checkpoint, witness, receipt, file helpers
  archive.rs       streaming archive validation
```

## Boundaries

- Platform adapters provide capabilities only; they never own workflow,
  evidence, approval, or delivery policy.
- The default `gts` binary has no PostgreSQL, rustls, or rcgen dependency.
- Local-first state lives under `.goodtime/`; `run.nexus` remains the declaration
  source.
- Remote execution is optional. The local CLI and embedded ports remain
  first-class without a broker or worker pool.

See `../security/threat-model.md` for assets, threats, and residual risks,
`../guides/operations.md` for runbooks and release acceptance, and `../decisions/register.md`
for the decision history.
