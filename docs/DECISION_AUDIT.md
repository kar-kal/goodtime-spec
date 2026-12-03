# Decision audit — 2026-11-30

## Scope

This audit covers the decisions that shaped the initial native runtime. It
separates what is proven now from what is merely intended.

## Verified now

| Decision | Evidence | Result |
|---|---|---|
| Native runtime | No external workflow CLI dependency; architecture boundary test | PASS |
| Nexus + event log | Deterministic roundtrip; tamper detection; recovery | PASS |
| Code + Docs first | Both vertical slices execute end to end | PASS |
| Rust foundation | fmt, Clippy, tests and release build | PASS |
| Dual projections | stale evidence blocks delivery; refresh preserves delivered history | PASS |
| Tree freshness | content change invalidates observations and semantic evidence | PASS |
| Atomic optimistic store | journal roll-forward and stale-writer rejection | PASS |
| Default evidence scope | review and dist artifacts do not invalidate code evidence | PASS |
| Semantic survivor review | accepted/equivalent pass; test_gap/unknown/no_tests stay red; stale and unknown reviews reject | PASS |
| Observed semantic execution | exact argv/exit/output receipt; nonzero, timeout, tree change and declaration change record nothing | PASS |
| Execution policy | custom/external default deny; trusted policy changes; conflicting downgrade rejects atomically | PASS |
| Evidence scope | include/exclude/reinclude work; safety paths cannot be restored; effective-set change stales evidence | PASS |
| Diagnostics | report/next/doctor share one assessment; next cannot recommend invalid delivery; doctor separates structure from gates | PASS |
| Capabilities | single-use, exact actor/scope/tree binding, RAII restore, exact approval challenges | PASS |
| Review aggregation | strict dual distinct reviewers, fail veto, current-tree review freshness | PASS |
| Lifecycle | logical sessions, cancel/timeout, escalation, approved plan revision, cycle archive | PASS |
| Idempotency | operation replay, payload mismatch rejection, declaration dedupe, hash-chain binding | PASS |
| Content-addressed artifacts | exact-byte storage, corruption detection, path-deletion fallback | PASS |
| Merkle bundles | deterministic root, independent replay, workspace/event/artifact tamper rejection | PASS |
| Projection replay | deterministic reports, explicit version, unsupported-version rejection | PASS |
| Crash injection | real child-process exit after journal/run/event/remove recovers committed state | PASS |
| Host ports | lifecycle, approval, evidence, attestation, clock and notification contracts | PASS |
| Host protocol | bounded NDJSON JSON-RPC, duplicate-key rejection, version/capability fail-closed | PASS |
| Broker | fake platform lifecycle, exact actor checks, operation replay, plugin-host EOF | PASS |
| OpenCode adapter | policy-free TypeScript tools, real child lifecycle, exact operator approval/attestation, terminal revocation, local mock-provider live conformance | PASS |
| Bounded test execution | per-test deadlines, bounded output, process-tree cleanup, zero-event timeout paths, CLI/broker/adapter propagation | PASS |
| Cycle renewal | explicit actor-bound capability, exact archive binding, symlink rejection, unique archives, conflict-safe close, real 003 renewal | PASS |
| Store checkpoint I/O faults | nine helper-process checkpoints; exact old/new graph and event recovery; journal/temp cleanup; full verification | PASS |
| Bundle signatures | explicit Ed25519 sidecar over canonical manifest; external SPKI trust; wrong/missing key and tamper rejection; CLI smoke | PASS |
| Artifact retention | exact signed-bundle/archive binding; current/shared protection; atomic trash/event GC; checkpoint/restore fault matrix | PASS |
| Compressed bundles | deterministic streaming tar.gz; bounded safe extraction; multi-member corruption rejection; signed archive repack | PASS |
| Release packaging | normalized tar/zip, exact SHA256SUMS/manifest, CycloneDX 1.5 SBOM, source guards, staging, optional evidence, signed manifest, manual upload-only CI | PASS |
| File signatures | generic Ed25519 detached sidecar; exact bytes/tamper/wrong-key/no-clobber CLI tests; signed release manifest | PASS |
| Evidence subject & federated bundles | `EvidenceSubjectKind`, `gts federate` verifies Ed25519 signature + `delivery_ok`, rejects unsigned/tampered/wrong-key/undelivered/`Object` | PASS |
| External snapshots & Research/Operation | `SnapshotAttested`, `Research` staleness/tamper checks, `Operation` mandatory preflight + approval gate (`R17`), `Object` denied | PASS |
| Durable TTL capabilities & broker negotiation | `CapabilityRegistry::open` survives reload, TTL expiry & revocation fail closed, `host.capabilities` & `host.worktree` negotiation | PASS |
| Two-phase Effect Proxy | `EffectPrepared` -> hash-bound approved gate -> single-use `EffectExecuted`; `Object`, replay, unapproved gate, and digest mismatch fail closed | PASS |
| Adaptive fragility escalation & ProofReport | prior `Verdict::Fail` escalates node to dual distinct reviewers; `gts report --proof` exports causal proof graph | PASS |
| Isolated git worktree sharding | parallel `.goodtime/worktrees/` isolation, dirty-tree rejection, clean merge & `tree_sha256` re-anchoring | PASS |
| Worktree conflict detection & resolution | fail-closed `manual` default, `WorktreeConflictDetected`/`Resolved` events, isolated `sync`, explicit `ours`/`theirs` strategy | PASS |
| Audit and streaming verify (stateless HMAC retired) | `PolicyChanged` event, reinclude/trash warnings & cleanup, `.goodtime/revoked_keys.json`, streaming `.tar.gz` verify, OpenCode `worktree_sync` | PASS |

## 2026-12-01 full-code audit

A complete read of all 76 program files found five enforcement gaps that the
suite did not cover. The rows above are historical; the following regression
tests are the current evidence for the affected claims.

| Claim | Evidence | Result |
|---|---|---|
| Effect gates are bound to the effect's node | `approved_gate_cannot_execute_an_effect_for_another_node` | PASS |
| Strict review verifies every current reviewer artifact | `strict_dual_review_requires_every_current_report_artifact` | PASS |
| Non-git tree capture does not traverse symlinked directories | `symlinked_directories_are_not_traversed`; CLI export check | PASS |
| Research/Operation bundles include out-of-scope snapshots | `research_bundle_verifies_with_an_out_of_scope_snapshot` | PASS |
| The adapter negotiates `host.worktree` and allocates through the broker | `runtime pool negotiates the worktree capability`; `adapter runtime negotiates worktree allocation with the real broker` | PASS |
| Nexus quoted values roundtrip without escaping growth | `quoted_values_preserve_backslashes_quotes_and_newlines` | PASS |
| Effect execution is bounded by its declared timeout | `effect_execution_is_bounded_by_its_declared_timeout` | PASS |
| Durable grants cross the CLI/plugin-host process boundary | `capability_issued_by_plugin_host_is_consumed_by_a_separate_cli_process` | PASS |
| Unused stateless HMAC authority is removed | `gts-capability` no longer exports `StatelessCapabilityAuthority` | PASS |
| A new user can run the full product path | `sh tools/first_run.sh` | PASS |
| OpenCode install merges the adapter without duplicating it | `updates_the_existing_plugin_without_duplicating_it`; `preserves_existing_config_and_adds_plugin_and_review_agent` | PASS |
| Adapter and workspace versions match | `test_release_versions` | PASS |
| OpenCode child sessions need no custom agent | host.test.ts; live.test.ts | PASS |
| The remote install branch is tested | tools/install_smoke.py; Remote install smoke; PowerShell install smoke | PASS |
| CLI, worker, and evidence modules have focused submodules | `cli/*.rs`, `worker/*.rs`, `evidence/{lib,runner,assess}.rs`; workspace tests | PASS |
| Arbitrary parser and archive inputs are property-tested | `arbitrary_text_never_panics`; `arbitrary_paths_are_accepted_only_when_all_components_are_normal` | PASS |
| Long event chains validate within budget | `ten_thousand_events_validate_without_quadratic_blowup` | PASS |
| The real OpenCode adapter process is exercised | `npm --prefix adapters/opencode run test:live`; `opencode-live` CI job | PASS |
| The workspace has no remote extension dependencies | `cargo tree` has no PostgreSQL, rustls, or rcgen edge; no `gts-remote` member | PASS |
| Plugin-host frames are bounded before allocation | `oversized_frame_is_rejected_before_unbounded_allocation` | PASS |
| Symlinked trash is ignored | `trash_cleanup_does_not_follow_symlinked_gc_entries` | PASS |
| Exemption reason/owner appear in the proof report | `docs_report_and_next_share_current_assessment` | PASS |
| Legacy semantic events without exemption details keep their hash | `legacy_semantic_events_without_exemption_details_remain_hash_compatible` | PASS |
| Event hashes bind the run id | `run_id_is_part_of_the_hash_chain` | PASS |
| Directory and compressed bundles verify without runtime state | `directory_bundle_verifies_without_runtime_state`; `compressed_bundle_verifies_via_standalone_extraction`; `standalone_binary_verifies_and_reports_exit_code` | PASS |
| Strict review quorum counts signed principals | `strict_review_requires_a_principal_attestation`; `strict_quorum_counts_principals_not_sessions`; `signed_review_rejects_a_claim_for_a_different_tree` | PASS |
| Attested reviews survive offline bundle verification | `signed_review_attestation_survives_standalone_verification`; `signed_review_verifies_and_tampering_fails` | PASS |
| Strict execution requires a signed, tree-bound work lease | `signed_work_lease_allows_strict_start_and_produce`; `strict_start_and_produce_require_a_work_lease`; `work_lease_rejects_a_stale_tree_and_wrong_session`; `work_lease_rejects_a_foreign_authority_or_tampered_proof`; `work_lease_that_is_already_expired_cannot_start_work` | PASS |
| Leased execution survives offline bundle verification under a pinned authority | `leased_start_survives_standalone_verification_with_a_pinned_authority`; `cli_issues_a_lease_and_starts_strict_work_with_it` | PASS |
| Platform workers can issue and present work leases through the broker | `strict_broker_start_requires_a_signed_work_lease`; adapter lease schema test | PASS |
| Authority policy is isolated from runtime composition | `runtime_facade_depends_on_the_kernel_and_policy_does_not_depend_on_the_facade`; `application_core_does_not_depend_on_cli_or_agent_platform` | PASS |
| Runtime composition owns plugin-host transport | `cli_delegates_plugin_host_composition_to_the_runtime`; plugin-host CLI integration tests | PASS |
| Revoked work leases stop execution and are enforced offline | `revoked_work_leases_cannot_start_or_produce`; `only_the_authority_can_revoke_and_duplicate_reasons_are_stable`; `revocation_after_production_does_not_invalidate_the_bundle` | PASS |
| Authority key rotation preserves old leases and verifies from an initial trust anchor | `authority_rotation_chains_previous_and_next_keys`; `authority_rotation_preserves_old_leases_and_rejects_reissue_after_rotation`; `authority_rotation_verifies_from_the_initial_trusted_key` | PASS |
| CLI dispatch is owned by the runtime and the binary is thin | `cli_delegates_plugin_host_composition_to_the_runtime`; `application_core_does_not_depend_on_cli_or_agent_platform`; CLI integration suite | PASS |
| Kernel time, execution, store, tree, artifact, evidence, workspace reads, and bundle export are replaceable ports | `clock_port_controls_run_creation_and_lease_time`; `test_runner_port_replaces_local_process_execution`; `store_port_runs_the_kernel_without_local_state`; `tree_and_artifact_ports_drive_review_hashing`; `evidence_port_controls_assessment_and_artifact_checks`; `bundle_export_reads_workspace_and_artifacts_through_ports` | PASS |
| Bundle state comes from store reads, not store paths | `bundle_export_reads_workspace_and_artifacts_through_ports` now uses MemoryStore | PASS |
| Artifact GC physically deletes through the artifact port | `retention_gc_physically_deletes_through_the_artifact_port` | PASS |
| Bundle entries stream from workspace and artifact ports with hash verification | `streamed_entries_preserve_bytes_and_verified_hashes`; `bundle_export_reads_workspace_and_artifacts_through_ports` | PASS |
| Bundle output is delegated to a destination port | `bundle_destination_port_controls_directory_and_archive_output`; local bundle verification | PASS |
| Observations can execute in a separate worker process | `remote_worker_returns_a_typed_observation`; `remote_worker_errors_are_reported` | PASS |
| Remote command execution returns output and hash for semantic/effect paths | `remote_worker_returns_command_output_and_hash`; `remote_worker_command_errors_are_reported` | PASS |
| Remote workers are persistent and transport-timeout bounded | `remote_worker_handles_multiple_requests_on_one_connection`; `remote_worker_transport_timeout_fails_closed` | PASS |
| Worker pools execute parallel requests with id matching | `remote_worker_pool_handles_parallel_calls` | PASS |
| Worker responses are bounded and active work can be cancelled | `remote_worker_rejects_oversized_responses`; `remote_worker_cancel_active_stops_inflight_requests` | PASS |
| Requests can be cancelled individually and replayed idempotently | `remote_worker_can_cancel_one_request`; `remote_worker_replays_a_request_id_without_reexecution`; `remote_worker_rejects_id_reuse_with_a_different_payload` | PASS |
| Worker replay survives restart and transport retries are safe | `remote_worker_replays_from_a_durable_journal_after_restart`; `remote_worker_retries_transport_failures_with_the_same_id` | PASS |
| Worker journal is bounded and worker requests require a token | `journal_compaction_expires_old_ids_instead_of_reexecuting`; `remote_worker_accepts_a_matching_auth_token`; `remote_worker_rejects_missing_auth_token` | PASS |
| Worker requests and responses carry principal signatures | `signed_worker_verifies_authority_and_response_keys`; `signed_worker_rejects_an_untrusted_authority`; `signed_worker_rejects_an_untrusted_response_key` | PASS |
| Worker trust has an auditable enrollment and revocation lifecycle | `worker_grant_binds_principal_key_and_expiry`; `worker_grants_are_enrolled_and_revoked`; `signed_worker_accepts_an_enrolled_grant` | PASS |
| Worker grants are action-scoped and revocation is live per request | `signed_worker_rejects_an_action_outside_the_grant_scope`; `live_grant_revocation_blocks_later_requests` | PASS |
| Worker grants can be scoped to a run and node | `worker_grant_enforces_run_and_node_scope` | PASS |
| Grant updates can cancel matching in-flight worker requests | `push_grant_revocation_cancels_inflight_requests` | PASS |
| Remote execution evidence carries offline-verifiable worker receipts | `worker_receipt_binds_request_and_output`; `valid_worker_receipt_survives_offline_verification`; `invalid_worker_receipt_fails_offline_verification`; `valid_semantic_worker_receipt_survives_offline_verification`; `valid_effect_worker_receipt_survives_offline_verification`; `invalid_effect_worker_receipt_fails_offline_verification`; `revocation_before_evidence_fails_offline_verification`; `revocation_after_evidence_still_verifies`; `missing_worker_grant_fails_offline_verification` | PASS |
| Remote workers can execute against an uploaded workspace handle | `remote_workspace_upload_executes_and_downloads_artifacts` | PASS |
| Grant updates are versioned, acknowledged, and fail closed on disconnect | `control_channel_pushes_signed_grants_and_receipts_bind_the_grant`; `control_channel_revocation_blocks_later_requests`; `control_channel_disconnect_fails_closed`; `control_channel_rejects_a_tampered_grant`; `control_channel_rejects_a_replayed_version` | PASS |
| Remote pool health is observable, queued work is cancellable, and descendants are cleaned | `pool_health_reports_active_idle_and_queued_work`; `queued_request_can_be_cancelled_before_it_starts`; `cancel_kills_worker_descendants_in_the_process_group` | PASS |
| Kernel test and effect execution work over a remote workspace and verify offline | `kernel_test_and_effect_execute_on_a_remote_workspace_and_verify` | PASS |
| Empty-workspace bundles verify as directories and archives | `empty_workspace_bundles_verify_in_directory_and_archive_form` | PASS |
| Worker journal survives crashes and bounds replay tombstones | `journal_started_marker_survives_a_worker_crash_and_blocks_replay`; `journal_compaction_removes_orphan_temp_files`; `journal_expired_markers_are_bounded` | PASS |
| Remote bundle sinks consume all entry variants and retention reads archives through the store port | `remote_bundle_destination_materializes_verifiable_directory_and_archive`; `artifact_retention_reads_archives_through_the_store_port` | PASS |
| Worker, journal, and audit observability reports are available | `journal_status_reports_durable_entries_and_limits`; `doctor_exposes_runner_health_and_control_warnings`; `audit_report_summarizes_actors_operations_and_artifacts`; `audit_and_journal_commands_export_observability` | PASS |
| Journal fsync boundaries never replay side effects under process crash | `journal_fsync_fault_matrix_never_replays_side_effects` | PASS |
| Worker grants require a trusted authority and the registry exposes rotation/revocation | `worker_grant_issuer_must_be_trusted`; `worker_registry_reports_trust_anchors_and_revocation`; `untrusted_authority_fails_worker_grant_verification` | PASS |
| Multiple runs share one authority anchor while keeping isolated state | `multi_run_authority_isolates_runs_and_shares_an_anchor`; `multi_run_authority_rejects_duplicate_names_and_symlinked_runs` | PASS |
| Remote store tenants are isolated, stale commits conflict, and tampered state fails closed | `remote_store_isolates_tenants_and_rejects_stale_commits`; `remote_store_persists_a_kernel_run_and_verifiable_bundle`; `remote_store_rejects_tampered_state` | PASS |
| Hardware-key and SSO options are evaluated with software keys as the default | `docs/TRUST_ANCHOR_EVALUATION.md`; `doctor_warns_about_group_accessible_authority_key`; rotation, registry, multi-run, and remote-store tests | PASS |
| Typed SDK and broker worker management work in-process and over the host protocol | `sdk_drives_worker_management_and_audit`; `sdk_requires_the_worker_management_capability`; `sdk_speaks_the_host_protocol_over_a_socket` | PASS |
| CLI authority commands create and list isolated runs | `authority_commands_create_and_list_isolated_runs` | PASS |
| Windows target Clippy, reproducible release builds, and dependency policy pass | Windows target Clippy; `tools/reproducible.sh`; `cargo deny check` | PASS |
| Threat model, operations guide, ADR index, and real-binary release acceptance exist | `docs/THREAT_MODEL.md`; `docs/OPERATIONS.md`; `docs/adr/README.md`; `test_built_binary_release_package_is_evidence_backed`; `test_workflow_is_manual_verify_then_package_upload_only` | PASS |
| Signed checkpoints detect rewritten history against an external anchor | `checkpoint_binds_authority_and_history`; `checkpoint_anchors_bundle_history_and_tree`; `checkpoint_create_and_verify_bind_the_event_head` | PASS |
| Checkpoint witness quorum rejects duplicate or insufficient witnesses | `witness_quorum_requires_unique_valid_signers`; CLI witness test | PASS |
| The PostgreSQL remote store extension is removed | no `gts-remote` or `PostgresRemoteBackend` in the tree | PASS |
| Networked control pushes versions, ACKs, reconnects, and fails closed | `network_control_pushes_versions_and_reconnects`; `network_control_rejects_a_wrong_secret_and_fails_closed`; `network_control_stop_fails_closed` | PASS |
| The network control extension is removed | no `ControlServer` or `NetworkControlClient` in the tree | PASS |
| The core has no pure re-export facade or unused platform port | `crates/gts-app` and `crates/gts-port` are absent; `gts-kernel` is the only application authority | PASS |
| Tenant containers isolate data, networks, and writable paths | `test_release_tenant`; `tenant-isolation` CI job | PASS |
| Release artifacts use Sigstore keyless signing and verification | `test_release_sigstore`; release workflow test | PASS |
| Store and journal I/O faults fail closed without replaying side effects | `io_faults_leave_the_previous_state_intact`; `journal_io_faults_fail_closed_without_replaying_side_effects` | PASS |
| Block-image reattach never exposes mixed state | `tools/powerloss_image.sh` | PASS |
| A killed Linux guest VM leaves a recoverable ext4 store | `tools/linux_vm_powerloss.sh` | PASS |
| Linux, macOS, and Windows CI pass on a clean runner | GitHub Actions run 46870231717 | PASS |
| Release artifacts sign and verify with GitHub OIDC | GitHub Actions run 46866934436; local cosign | PASS |
| Dependency advisories are clear after the crypto refresh | `./tools/dependency_audit.sh` | PASS |
| Cross-platform build hashes are recorded | `test_release_hashes` | PASS |
| Authority store crash and I/O faults recover committed state | `real_process_crash_matrix_recovers_committed_state`; `checkpoint_io_faults_never_expose_mixed_state` | PASS |
| Oversized evidence/report reads fail closed | `oversized_evidence_reads_fail_closed`; `oversized_workspace_evidence_reads_fail_closed` | PASS |

See ADR-0046 for alternatives, assumptions, rollback, and revisit triggers.

## Open risks

| Risk | Impact | Required evidence before closure |
|---|---|---|
| Durable grants rely on local `.goodtime/grants.json` | CLI and `plugin-host` share durable grants; remote execution uses signed grants and leases | a hosted multi-tenant service is a separate future product |
| Legacy snapshot evidence without a stored artifact | Old `SnapshotAttested` events may require re-attestation before their bundles can verify | explicit artifact backfill or a documented re-attestation path |
| Old v2/archive bundles are not accepted | `gts-verify` accepts current v3 directory and compressed bundles only; old artifacts must be re-exported | a separate legacy verifier if an external requirement appears |
| Policy changes and reinclude/trash/key hygiene | `PolicyChanged` events, broad-reinclude/trash warnings, `cleanup_artifact_trash`, and local `.goodtime/revoked_keys.json` are implemented; hardware-backed signing and remote key distribution remain external | hardware-backed signing or remote key distribution if required |
| Crash and checkpoint-fault testing cover process exit and synchronous I/O errors, not power loss | Filesystem durability under sudden power loss remains uncertain | power-loss fault injection |
| Archive verification streams workspace hashes without extracting workspace trees | Workspace files are hashed in stream; only `.goodtime/artifacts/` evidence files are staged for `assess_with_tree` | purely in-memory `ArtifactStore` if artifact-only staging is ever eliminated |
| Release, review, and execution key lifecycle is external | A compromised or unauthorized principal or authority key can sign manifest, review, or lease claims until trust anchors and revocation exist | principal allowlist, authority key rotation/revocation, or hardware-backed signing |
| Release artifact binaries are not cryptographically reproducible | Source evidence and manifest signatures do not prove bit-identical rebuilds | reproducible-build measurement |
| Windows runner runtime is not locally executed | Cross-compile and leader-exit/PID-death regression exist, but runtime behavior is unverified here | Windows CI execution |
| Unix detached-before-observation residual | A daemon that detaches between snapshots can escape termination | sandbox or job supervisor if untrusted runners are supported |
| OpenCode upstream npm dependency chain | 21 moderate package findings from two advisories remain without compatible npm fixes | upstream patch plus adapter typecheck/unit/live regression |
| Core lifecycle does not directly control OS processes | The OpenCode adapter delegates interruption to platform session APIs; additional backends may differ | backend-specific cancellation conformance as backends are added |

## Decisions not yet validated

- Mutation algorithm correctness remains outside the runtime; only execution provenance and report shape are validated.
- Additional real platform adapters are optional and not a Gate 4 exit requirement.
- Remote/containerized execution backends and AST-level semantic conflict resolution.

These remain OPEN and must not be presented as existing capabilities.

## Next gate

Gate 4 is complete under the revised acceptance. Gate 5's first milestone is
also complete: Run 001-bounded-test-execution recorded RED/GREEN, independent
review, mutation evidence, approval, successful check, and delivery through the
native runtime. Dependency triage upgraded the plugin to 2.4.3 and reduced
moderate package findings from 24 to 21; explicit overrides retain
gcp-metadata 8.1.4 with patched gaxios 7.3.1, and the two remaining upstream
advisories are accepted with revisit triggers. Explicit cycle renewal is also
complete and created real Run 003 in the same workspace. Run 004 adds a
nine-checkpoint I/O fault matrix with exact graph/event recovery and bounded
durability claims. Run 005 adds explicit Ed25519 bundle signing with external
key trust and release CLI smoke coverage. Run 006 adds bundle-backed artifact
retention and deterministic streaming tar.gz bundles with bounded safe
verification. Run 007 adds deterministic release candidates with checksums,
manifests, SBOM, optional evidence binding, and a manual upload-only workflow.
Run 008 hardens source binding, staging, matrix contracts, CycloneDX 1.5
validation, and generic Ed25519 file signatures with signed release manifests.
Gate 5 continues with Windows runtime CI, power-loss boundaries, reproducible
builds, and optional remote retention. Additional platforms, execution
backends, and assurance providers remain optional future work.
