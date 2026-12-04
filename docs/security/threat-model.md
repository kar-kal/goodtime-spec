# Threat model

- Status: current
- Date: 2026-12-02
- Related: `../concepts/architecture.md`, `../guides/operations.md`, ADR-0096

## Scope and method

This model covers the local authority, evidence bundles, the verifier, and the
release pipeline. It
is threat-driven rather than exhaustive: each threat names the assets it
affects, the trust boundary it crosses, the mitigation, and the residual risk.

## Assets

| Asset | Why it matters |
|---|---|
| Event log and `run.nexus` | Source of truth for workflow and evidence; hash-chained and tree-bound. |
| Authority private key | Signs leases, rotations, and review trust. |
| Evidence bundles | Carry state, events, workspace, artifacts, and signatures for offline verification. |
| Capability tokens and approvals | Gate delivery, effects, leases, and artifact GC. |
| Run roots | Isolate concurrent runs. |
| Release binaries and SBOM | Supply-chain integrity and reproducibility. |

## Actors and trust boundaries

- Owner/operator/meta/review/object principals, validated by `ActorIdentity`.
- Plugins, constrained by host capabilities.
- External verifier, which trusts only bundle contents and supplied keys.
- Release CI and the manual upload step.

Boundaries: CLI to broker, broker to kernel, bundle to verifier, and CI to
release artifact.

## Threats and mitigations

### T1. Authority key theft

- Impact: forged leases, rotations, and reviews.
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

### T3. Cross-run access

- Impact: one run reads or mutates another run's state, artifacts, or evidence.
- Mitigations: isolated `runs/<slug>` roots, shared authority only, slug/symlink
  checks, per-run capabilities and event logs.
- Residual: the local mode is filesystem-only; it is not a multi-tenant security
  boundary.
- Evidence: `multi_run_authority_*`, ADR-0090.

### T4. History rewrite after authority key theft

- Impact: attacker re-signs a different event chain and tree.
- Mitigations: signed checkpoints, external anchors, and independent witness quorum.
- Residual: a forgery before the first external anchor is not detectable; the
  anchor store must be independent.
- Evidence: `checkpoint_binds_authority_and_history`, `checkpoint_anchors_bundle_history_and_tree`,
  ADR-0097.

### T5. Bundle tampering or substitution

- Impact: verifier accepts altered state or wrongly attributes execution.
- Mitigations: manifest hashes, Merkle root, event head, optional Ed25519
  signature, no-follow reads, archive limits, workspace/tree checks.
- Residual: an unsigned bundle is only as trustworthy as its delivery channel;
  verification without an authority key reports `authority_ok: None`.
- Evidence: verifier suite, `empty_workspace_bundles_verify_in_directory_and_archive_form`.

### T6. SSO or hardware-provider compromise

- Impact: operator impersonation or signing outage.
- Mitigations: SSO is limited to operator authentication/enrollment; evidence
  signatures stay authority-owned; hardware adoption requires Ed25519 and an
  `AuthoritySigner` port; fail closed on provider errors.
- Residual: no SSO/HSM integration is shipped; token replay and provider
  availability are untested.
- Evidence: `docs/security/trust-anchors.md`, ADR-0092.

### T7. Supply-chain compromise

- Impact: malicious dependency or release binary.
- Mitigations: crates.io-only sources, license/bans/advisory policy, Windows
  target CI, reproducible release measurement, SBOM, SHA256SUMS, manual upload.
- Residual: advisory freshness depends on CI network; reproducibility is
  measured on one host/toolchain, not cross-platform.
- Evidence: `deny.toml`, `tools/dependency_audit.sh`, `tools/reproducible.sh`,
  `test_release.py`, `test_release_workflow.py`.

### T8. Release artifact substitution or accidental publication

- Impact: users run a binary not backed by reviewed evidence.
- Mitigations: release workflow is `workflow_dispatch` only, `contents: read`,
  `id-token: write` for Sigstore keyless signing, uploads artifacts only, forbids `gh release`/publish/push/deploy, and the
  acceptance test packages the actual built binary with a manifest and sums.
- Residual: a human can still upload the wrong artifact manually; the workflow
  deliberately has no publish credentials.
- Evidence: `test_workflow_is_manual_verify_then_package_upload_only`,
  `test_built_binary_release_package_is_evidence_backed`.

### T9. Denial of service or storage exhaustion

- Impact: artifact or event growth blocks delivery.
- Mitigations: archive limits, bounded evidence reads, artifact GC.
- Residual: no disk quota or global rate limit; a local operator can still fill
  the disk.
- Evidence: archive limit tests, bounded evidence tests, artifact GC tests.

### T10. Crash or power loss during writes

- Impact: mixed state or duplicate side effects.
- Mitigations: fsync/rename store commits, journal atomic writes, started
  recovery on load, process-crash and I/O-error fault matrices.
- Residual: real device power loss is unverified; filesystem behavior is
  assumed.
- Evidence: `real_process_crash_matrix_recovers_committed_state`,
  `checkpoint_io_faults_never_expose_mixed_state`.

### T11. Plugin capability escalation

- Impact: a plugin invokes commands beyond its granted scope.
- Mitigations: broker initialization capabilities, per-command capability
  checks, actor validation, session binding, operation-id replay defenses.
- Residual: in-process transports share the authority process; transport
  authentication for non-local clients is not implemented.
- Evidence: broker capability tests.

## Out of scope

- Compromised hardware/firmware, side channels, and physical access.
- SSO/HSM/TPM implementations and attestation.
- Remote execution, SDK transport, multi-tenant isolation, and quotas.
- Real power-loss hardware testing.

## Review triggers

- A new transport, remote execution backend, or multi-tenant service is reintroduced.
- Hardware key or SSO integration.
- Release publication automation.
- Any incident that invalidates an assumption above.
