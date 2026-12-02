# Roadmap and stage gates

The roadmap is a sequence of falsifiable gates, not a feature wish list.

## Gate 0 — Native foundation (passed)

- Rust workspace and single binary.
- Nexus declarations and hash-chained facts.
- Atomic store, recovery and optimistic concurrency.
- Code + Docs vertical slice.
- Independent review and delivery.

Exit evidence: `./tools/verify.sh`, release build, integration tests.

## Gate 1 — Evidence law (passed)

- Semantic survivor dispositions and review retention (implemented; new-measurement inheritance remains deferred).
- Observed versus attested provenance (implemented).
- Custom/external runner constitution (implemented).
- Evidence scope configuration (implemented).
- Report/next/doctor diagnostics (implemented).
- Legacy schemas retired; only events v3 is read/written (Gate 1 complete).

Exit evidence: adversarial evidence tests, v3 hash-chain checks, provenance
checks, and decision audit.

No-go: evidence can be forged, stale, or silently narrowed without a failing
check.

## Gate 2 — Authority and lifecycle (passed)

- Typed single-use capabilities (implemented).
- Exact approval challenges (implemented).
- Logical child session lifecycle, cancellation and timeout (implemented; OS process control deferred to Gate 4).
- Strict dual review, escalation, plan revision and cycle close (implemented).
- Idempotent mutations (implemented).

Exit evidence: replay, wrong-actor, wrong-scope, partial-failure and cancellation
tests.

No-go: a role can exceed its authority or a retry duplicates a fact.

## Gate 3 — Proof infrastructure (passed)

- Content-addressed evidence artifacts (implemented).
- Merkle snapshots and independent verification bundles (implemented).
- Deterministic replay and projection versioning (implemented).
- Real process-crash fault injection (implemented for process exit; power-loss remains open).

Exit evidence: independent verifier reproduces delivery verdicts from exported
facts; crash matrix leaves recoverable or explicitly terminal states.

No-go: verification requires trusting the same process that produced the claim.

## Gate 4 — Platform neutrality (passed)

### Gate 4A — Protocol and broker (passed)

- Platform-neutral ports (implemented).
- Versioned stdio host protocol and broker (implemented).
- Capability negotiation, idempotency, session lifecycle and approval bridge (implemented).
- Fake platform and plugin-host process contract tests (implemented).

### Gate 4B — OpenCode reference adapter (passed)

- Thin TypeScript plugin over the Rust broker (implemented).
- Real child session spawn/wait/cancel and canonical workspace binding (implemented).
- Permission, exact approval, report attestation and opt-in evidence callbacks (implemented).
- Live OpenCode 2.4.2 conformance with an isolated local mock provider (implemented).

Exit evidence: architecture-boundary tests, fake-platform broker contracts,
adapter typecheck and unit tests, real Rust broker lifecycle tests,
`npm run test:live`, and `./tools/verify.sh`. One real reference platform is
sufficient; a second real platform is not an exit requirement.

No-go: adding a platform requires changing workflow rules.

## Gate 5 — Production hardening (in progress)

- Self-host a real milestone through `gts` declarations, roles, evidence, review, delivery, and bundle export (passed for Run 001-bounded-test-execution).
- Bound ordinary test execution with timeout and process-tree cancellation (implemented; Windows runtime CI remains open).
- Renew closed archived cycles in-place with exact capability and archive binding (implemented; real Run 003 created).
- Triage upstream dependency advisories and harden release packaging (plugin 2.4.3; 21 moderate findings from two upstream advisories; gaxios override documented).
- Extend durability evidence with synchronous Store checkpoint faults (implemented; exact old/new state recovery; power-loss remains open).
- Add explicit Ed25519 bundle signing with externally managed PKCS#8/SPKI keys (implemented; real Run 005).
- Add bundle-backed artifact retention with exact archive binding and atomic audited GC (implemented; real Run 006).
- Add deterministic streaming tar.gz bundles with bounded safe verification (implemented; real Run 006).
- Produce deterministic release candidates with SHA256SUMS, manifest, SBOM, and manual upload-only CI (implemented; real Run 007).
- Harden release source binding, staging, CycloneDX 1.5 validation, and signed manifests (implemented; real Run 008).

Exit evidence: a self-hosted run delivers and verifies independently; hung tests
terminate without committing evidence; release and dependency checks are recorded.

## Gate 6 — Evidence subject abstraction & general profiles (passed)

- Abstract evidence subjects (`WorkspaceTree`, `ExternalSnapshot`, `FederatedBundle`) in `gts-model` (ADR-0036).
- Attest externally signed, delivered Proof Bundles via `App::federate_bundle` and `gts federate` with fail-closed verification (ADR-0036).
- Support `RunKind::Research` and `RunKind::Operation` with `SnapshotAttested` provenance and mandatory approval-gate enforcement for `Operation` (ADR-0037).

Exit evidence: `federated_bundle` and `snapshot_profiles` integration/negative tests, plus full `./tools/verify.sh`.

No-go: an unsigned, tampered, or undeliverable federated bundle is accepted, or an `Operation` run delivers without a preflight snapshot and approved gate.

## Gate 7 — Cross-process capabilities & worktree concurrency (passed)

- Add durable file-backed capability grants (`CapabilityRegistry::open`) with bounded TTL expiration and explicit revocation (ADR-0038).
- Add `CAP_HOST_CAPABILITIES` (`capability.issue` / `capability.revoke`) and `CAP_HOST_WORKTREE` fail-closed negotiation in `gts-broker` (ADR-0038).
- Implement isolated `git worktree` allocation and reconciliation (`App::allocate_worktree` / `reconcile_worktree`, `gts worktree`) under `.goodtime/worktrees/` (ADR-0041).

Exit evidence: capability durability/TTL/revocation tests, broker negotiation tests, parallel `worktree` isolation/reconcile tests, and full `./tools/verify.sh`.

No-go: expired or revoked tokens succeed, unnegotiated `worktree` spawns bypass isolation, or dirty worktrees reconcile silently.

## Gate 8 — Effect Proxy & adaptive proof reporting (passed)

- Implement two-phase `Effect Proxy` (`EffectPrepared` -> hash-bound approved gate -> `EffectExecuted`) denying `Object` execution and replay (ADR-0039).
- Add upward-only fragility escalation (`Verdict::Fail` history upgrades node to dual distinct reviewers) and `App::proof_report` / `gts report --proof` (ADR-0040).

Exit evidence: `effect_proxy` and `adaptive_proof` integration/negative tests, plus full `./tools/verify.sh`.

No-go: `Object` can execute prepared effects, modified command digests execute, or adaptive rules downgrade baseline gates.

## Platform review — 2026-12-02

Current position: 93 commits, 78 ADRs, 17 crates, about 30k Rust LOC, and 266
Rust tests. Verification, identity, kernel, runtime, and execution planes exist
as explicit boundaries. WorkLease issuance, revocation, authority rotation,
remote worker pooling, durable replay, signed worker identity, enrollment, and
scoped grants are implemented and covered by tests.

The remaining work is no longer about the local workflow engine. It is about
making execution provenance independently verifiable, making remote execution
operable across hosts, and hardening durability and trust distribution.

## Gate 9 — Verifiable execution provenance (passed)

- Signed worker receipts are stored in observation, semantic, and effect events.
- `gts-verify` checks receipt signatures, request/action/run/node binding, output
  and tree hashes, grant enrollment, revocation order, action scope, and grant
  worker key.
- Negative coverage: tampered observation/effect receipts, missing grants,
  revocation before evidence, and revocation after evidence.

Exit evidence: `valid_worker_receipt_survives_offline_verification`,
`valid_semantic_worker_receipt_survives_offline_verification`,
`valid_effect_worker_receipt_survives_offline_verification`, and the negative
receipt/grant/revocation tests.

No-go: an observation, semantic run, or effect can claim remote provenance
without a receipt that the verifier can check.

## Gate 10 — Remote execution transport (passed)

- Replaced the local workspace path with a workspace handle and an explicit
  artifact upload/download contract.
- Added a versioned grant control channel with ACKs, replay rejection, and
  fail-closed disconnect behavior. A networked transport adapter remains a
  later concern.
- Added `PoolHealth`/`RunnerHealth`, bounded concurrency, queued-request
  cancellation, and process-group termination.
- Kept the local stdio worker as the reference transport.
- Composed the remote runner with kernel test and effect execution, enrolled the
  worker grant in the event log, and materialized downloaded workspace files for
  bundle export.

Exit evidence: `kernel_test_and_effect_execute_on_a_remote_workspace_and_verify`
runs a test and an effect over a separate workspace handle, proves the effect
wrote only remotely, exports a bundle, and verifies both worker receipts offline.
Control-channel tests cover revocation and disconnect; process-group tests cover
descendant cleanup.

Status: passed at the execution-plane level. CLI remote-worker configuration and
networked control transport move to later gates.

## Gate 11 — Durable operations (passed)

- Make the worker journal crash-consistent (fsync/rename, started/expired
  cleanup, retention policy). (Implemented: atomic file and directory syncs,
  durable started markers, started-aware compaction, bounded expired tombstones,
  orphan temp cleanup, and a crash/restart test.)
- Port artifact GC and bundle output to remote-capable ports; remove remaining
  local archive assumptions. (Implemented: entry streaming for destination ports,
  archive bindings through `StorePort`, and directory/archive remote-sink tests;
  an object-store client remains a later adapter.)
- Add worker/journal/doctor observability and audit export. (Implemented:
  `RunnerHealthReport` in doctor, read-only journal status via `gts journal`,
  and structured `gts audit --output`.)
- Add power-loss and process-group fault evidence where feasible. (Implemented:
  journal fsync fault matrix plus existing store crash/I/O-fault matrices;
  process-group cleanup tests. True device power loss remains a revisit trigger.)

Exit evidence: crash/restart matrices, bounded journal retention, remote bundle
destination, and operator-visible worker state.

Status: passed at the process-crash and fsync-boundary level. Hardware power-loss
evidence is explicitly out of scope for this gate and remains a revisit trigger.

## Gate 12 — Trust and scale (passed)

- Add a principal/worker registry with trust anchors and key rotation/revocation
  distribution. (Implemented: derived `WorkerRegistryReport`, trusted grant
  issuers in kernel and verifier, rotation-window checks, `gts workers`, and an
  active-grant distribution payload.)
- Support multi-run/multi-tenant authority state and remote store adapters.
  (Implemented: `MultiRunAuthority` shares one anchor across isolated
  `runs/<slug>` roots; `RemoteStore` provides tenant-scoped versioned state with
  CAS, validation, and remote archives over a backend trait. Network backends
  remain a later adapter.)
- Keep local single-run mode as the default.
- Evaluate hardware-backed keys and platform SSO as optional trust anchors.
  (Evaluated in `docs/TRUST_ANCHOR_EVALUATION.md` and ADR-0092: software
  Ed25519 remains the default; hardware requires an `AuthoritySigner` port and
  native Ed25519; SSO is operator authentication, not an evidence signer.)

Exit evidence: key rotation and revocation across runners, multiple runs sharing
one authority, and no cross-tenant evidence access.

Status: passed. The trust-anchor evaluation is complete; hardware and SSO
integration are optional follow-ups rather than required gate items.

## Gate 13 — Productization (passed)

- Add a typed runtime command API/SDK and broker worker-management methods.
  (Implemented: `gts_runtime::sdk` with in-process and framed transports,
  `host.workers` capability, and worker enroll/revoke/registry/audit broker
  commands. `gts authority create/list` exposes multi-run management. Full CLI
  command-layer sharing and non-local transport security remain.)
- Complete Windows runtime CI, reproducible-build measurement, and dependency
  advisory handling. (Implemented: cfg-gated Windows compilation, Windows CI
  matrix, `tools/reproducible.sh` with a repeatable release hash, and
  `deny.toml` plus `tools/dependency_audit.sh`.)
- Write the threat model, operations guide, and ADR consolidation.
  (Implemented: `docs/THREAT_MODEL.md`, `docs/OPERATIONS.md`, and
  `docs/adr/README.md`.)
- Keep release packaging manual-upload-only and evidence-backed.
  (Implemented: workflow test forbids publish/push/deploy; a real-binary
  acceptance test verifies manifest hashes, archive hash, SHA256SUMS, and SBOM.)

Exit evidence: external frontend can use the runtime without clap; release
candidate rebuilds are measured; docs match the implemented boundaries.

Status: passed. SDK/CLI surfaces, Windows CI, reproducibility, dependency
policy, threat/operations documentation, and manual-upload release acceptance
are complete.

## Execution protocol for the long run

Each slice is one cycle:

1. State the acceptance check and the rollback path.
2. Implement the smallest complete change.
3. Run `./tools/verify.sh`.
4. Commit code and docs separately.
5. Refresh Run 009 with a signed review and verify both bundles.
6. Update this roadmap and report the exact evidence.

Do not start a later gate while an earlier gate has a failing or unverified
acceptance check. Stop only for a real blocker, an owner decision, or a
high-impact action that requires approval.

## Gate 14 — Software trust hardening (passed)

- Add signed checkpoints and external anchors to detect rewritten history with
  software keys. (Implemented: checkpoint signing, `gts checkpoint create/verify`,
  verifier prefix/tree/Merkle binding, and `checkpoint_ok`.)

Exit evidence: a rewritten event head conflicts with a signed checkpoint, and a
2-of-3 witness quorum rejects insufficient or duplicate signers.

Status: passed at the software-key level. FROST, transparency logs, and
hardware witnesses remain future work.
- Add witness quorum for checkpoints. (Implemented: witness signatures, threshold
  verification, duplicate rejection, CLI witness creation, and bundle fields.)

## Gate 15 — Remote operations (passed)

- Add a durable PostgreSQL remote store backend. (Implemented: tenant/key rows,
  `FOR UPDATE` CAS, integration test, and CI service container.)
- Add a network control channel with authentication. (Implemented: framed TCP
  HMAC challenge-response, TLS/mTLS transport, version/ACK push, reconnect
  snapshots, and fail-closed disconnect tests.)

Exit evidence: a durable Postgres store and a networked control channel with
version/ACK/reconnect behavior.

## Gate 16 — Tenant isolation and release identity (passed)

- Add per-tenant process/container isolation with cross-tenant checks.
- Add Sigstore keyless release signing and verification.

Exit evidence: tenant containers cannot read sibling data or resolve sibling
services; release artifacts carry OIDC-bound Sigstore bundles.

## Maintenance — Core and extension boundary (passed)

- Move remote store, TLS control, and remote artifacts into optional `gts-remote`.
- Remove the unused `gts-port` crate and stateless HMAC authority.
- Compile crash/I/O fault hooks only in debug builds.

Exit evidence: default `gts` has no PostgreSQL/rustls dependency; workspace tests pass.

## Gate 17 — Fault and platform hardening (passed)

- Inject store and worker journal fsync, disk-full, and read-only failures.
  (Implemented: `GTS_STORE_IO_FAULT`, `GTS_JOURNAL_IO_FAULT`, and fail-closed
  regression tests.)
- Add VM/block-layer power-loss evidence. (Implemented as a macOS APFS image
  crash + forced detach/reattach check and a Linux guest VM ext4 crash that
  kills the VM without unmounting; physical host power loss remains a
  documented residual risk.)
- Complete Windows runtime test parity and cross-platform hash collection.
  (Implemented: Windows CI matrix plus per-platform build hash artifacts.)

Exit evidence: fsync/disk-full/read-only injection, image reattach recovery,
Linux guest VM kill recovery, a green Linux/macOS/Windows CI matrix, tenant
container execution, keyless Sigstore release artifacts, and cross-platform
hash artifacts.

## Future work

- Replaceable remote/container execution backends and stateless remote capability tokens.
- Automated `goodtime` skill-to-`gts` bridge and OpenCode tool exposure for `federate`/`snapshot`/`effect`/`worktree`.
- Third-party assurance providers and Windows CI runtime verification.
