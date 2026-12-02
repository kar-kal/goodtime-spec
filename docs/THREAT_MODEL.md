# Threat model

- Status: current
- Date: 2026-12-02
- Related: `docs/architecture.md`, `docs/operations.md`, ADR-0096

## Scope and method

This model covers the local authority, remote worker execution, evidence
bundles, the verifier, the remote store adapter, and the release pipeline. It
is threat-driven rather than exhaustive: each threat names the assets it
affects, the trust boundary it crosses, the mitigation, and the residual risk.

## Assets

| Asset | Why it matters |
|---|---|
| Event log and `run.nexus` | Source of truth for workflow and evidence; hash-chained and tree-bound. |
| Authority private key | Signs leases, grants, rotations, and review/worker trust. |
| Worker private keys and grants | Authorize remote execution and bind receipts. |
| Evidence bundles | Carry state, events, workspace, artifacts, and signatures for offline verification. |
| Capability tokens and approvals | Gate delivery, effects, leases, and artifact GC. |
| Tenant/run roots and remote store state | Isolate concurrent runs and tenants. |
| Worker journal | Prevents duplicate side effects after crashes. |
| Release binaries and SBOM | Supply-chain integrity and reproducibility. |

## Actors and trust boundaries

- Owner/operator/meta/review/object principals, validated by `ActorIdentity`.
- Workers, authenticated by token, signed response key, or enrolled grant.
- Plugins and SDK clients, constrained by host capabilities.
- External verifier, which trusts only bundle contents and supplied keys.
- Remote store backend, which owns tenant state durability and CAS.
- Release CI and the manual upload step.

Boundaries: CLI/SDK to broker, broker to kernel, kernel to worker transport,
kernel to remote store, bundle to verifier, and CI to release artifact.

## Threats and mitigations

### T1. Authority key theft

- Impact: forged leases, grants, rotations, and reviews.
- Mitigations: 0600 private-key creation, doctor permission warning, explicit
  rotation events, rotation-window checks, trust-anchor verification, and the
  documented hardware-key path.
- Residual: software keys remain exportable; a compromised OS session can sign.
- Evidence: `authority_rotation_preserves_old_leases_and_rejects_reissue_after_rotation`,
  `doctor_warns_about_group_accessible_authority_key`, ADR-0092.

### T2. Forged or replayed evidence

- Impact: false delivery, stale review, or unauthorized effect.
- Mitigations: event hash chain, optimistic store commits, tree binding,
  capability tokens with operation ids, review attestations, and bundle
  signatures/verification.
- Residual: an actor with the authority key can mint valid evidence.
- Evidence: store/event validation suites, bundle verifier tests, capability
  tests.

### T3. Worker request replay or duplicate side effects

- Impact: commands or effects execute twice.
- Mitigations: durable request journal, started markers, expired tombstones,
  response replay, fsync-boundary fault matrix, process-group cleanup.
- Residual: true device power loss is not tested; tombstone retention defines a
  replay window.
- Evidence: `journal_*` tests, `remote_worker_replays_a_request_id_without_reexecution`,
  ADR-0085/0088.

### T4. Unauthorized worker execution

- Impact: untrusted code runs with authority data or produces evidence.
- Mitigations: worker token, signed requests/responses, enrolled grants,
  action/run/node scopes, revocation, control-channel versioning, TLS/mTLS
  transport, receipts.
- Residual: a compromised worker host can still return false outputs for its
  authorized actions.
- Evidence: `signed_worker_*`, `worker_grant_enforces_run_and_node_scope`,
  `control_channel_*`, receipt verifier tests.

### T5. Cross-tenant or cross-run access

- Impact: one tenant reads or mutates another tenant's state, artifacts, or
  evidence.
- Mitigations: isolated `runs/<slug>` roots, shared authority only, slug/symlink
  checks, tenant-scoped remote store keys, tenant validation, per-run
  capabilities and event logs.
- Residual: the local single-host mode is filesystem-only; production isolation
  uses one non-root container per tenant with separate data mounts and internal
  networks.
- Evidence: `multi_run_authority_*`, `remote_store_isolates_*`, ADR-0090/0091.

### T5b. History rewrite after authority key theft

- Impact: attacker re-signs a different event chain and tree.
- Mitigations: signed checkpoints, external anchors, and independent witness quorum.
- Residual: a forgery before the first external anchor is not detectable; the
  anchor store must be independent.
- Evidence: `checkpoint_binds_authority_and_history`, `checkpoint_anchors_bundle_history_and_tree`,
  ADR-0097.

### T6. Bundle tampering or substitution

- Impact: verifier accepts altered state or wrongly attributes execution.
- Mitigations: manifest hashes, Merkle root, event head, optional Ed25519
  signature, worker receipts, grant trust anchors, no-follow reads, archive
  limits, workspace/tree checks.
- Residual: an unsigned bundle is only as trustworthy as its delivery channel;
  verification without an authority key reports `authority_ok: None`.
- Evidence: verifier suite, `untrusted_authority_fails_worker_grant_verification`,
  `empty_workspace_bundles_verify_in_directory_and_archive_form`.

### T7. SSO or hardware-provider compromise

- Impact: operator impersonation or signing outage.
- Mitigations: SSO is limited to operator authentication/enrollment; evidence
  signatures stay authority-owned; hardware adoption requires Ed25519 and an
  `AuthoritySigner` port; fail closed on provider errors.
- Residual: no SSO/HSM integration is shipped; token replay and provider
  availability are untested.
- Evidence: `docs/TRUST_ANCHOR_EVALUATION.md`, ADR-0092.

### T8. Supply-chain compromise

- Impact: malicious dependency or release binary.
- Mitigations: crates.io-only sources, license/bans/advisory policy, Windows
  target CI, reproducible release measurement, SBOM, SHA256SUMS, manual upload.
- Residual: advisory freshness depends on CI network; reproducibility is
  measured on one host/toolchain, not cross-platform.
- Evidence: `deny.toml`, `tools/dependency_audit.sh`, `tools/reproducible.sh`,
  `test_release.py`, `test_release_workflow.py`.

### T9. Release artifact substitution or accidental publication

- Impact: users run a binary not backed by reviewed evidence.
- Mitigations: release workflow is `workflow_dispatch` only, `contents: read`,
  `id-token: write` for Sigstore keyless signing, uploads artifacts only, forbids `gh release`/publish/push/deploy, and the
  acceptance test packages the actual built binary with a manifest and sums.
- Residual: a human can still upload the wrong artifact manually; the workflow
  deliberately has no publish credentials.
- Evidence: `test_workflow_is_manual_verify_then_package_upload_only`,
  `test_built_binary_release_package_is_evidence_backed`.

### T10. Denial of service or storage exhaustion

- Impact: worker/journal/artifact or event growth blocks delivery.
- Mitigations: bounded response sizes, pool limits, journal entry/byte limits,
  expired-tombstone bounds, archive limits, artifact GC.
- Residual: no disk quota or global rate limit; a local operator can still fill
  the disk.
- Evidence: response/archive limit tests, journal retention tests, artifact GC
  tests.

### T11. Crash or power loss during writes

- Impact: mixed state or duplicate side effects.
- Mitigations: fsync/rename store commits, journal atomic writes, started
  markers, recovery on load, process-crash and I/O-error fault matrices.
- Residual: real device power loss is unverified; filesystem behavior is
  assumed.
- Evidence: `real_process_crash_matrix_recovers_committed_state`,
  `checkpoint_io_faults_never_expose_mixed_state`,
  `journal_fsync_fault_matrix_never_replays_side_effects`.

### T12. Plugin capability escalation

- Impact: a plugin invokes commands beyond its granted scope.
- Mitigations: broker initialization capabilities, per-command capability
  checks, actor validation, session binding, operation-id replay defenses.
- Residual: in-process transports share the authority process; transport
  authentication for non-local clients is not implemented.
- Evidence: broker capability tests, `sdk_requires_the_worker_management_capability`.

## Out of scope

- Compromised hardware/firmware, side channels, and physical access.
- Network transport security for a future remote authority service.
- SSO/HSM/TPM implementations and attestation.
- Multi-tenant OS/network isolation and quotas.
- Real power-loss hardware testing.

## Review triggers

- New transport, remote store backend, or multi-tenant service.
- Hardware key or SSO integration.
- Release publication automation.
- Any incident that invalidates an assumption above.
