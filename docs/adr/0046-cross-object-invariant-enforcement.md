# ADR-0046: Enforce cross-object invariants after a full-code audit

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

A complete read of the 76 program files in `crates/`, `adapters/opencode/`, and
`tools/` found five enforcement gaps that the existing suite did not cover:

1. an approved gate could execute an effect prepared for a different node;
2. Strict dual review counted reviewer sessions but verified only the latest
   review artifact;
3. the non-git tree walk followed symlinked directories outside the workspace;
4. Research/Operation snapshots outside the evidence scope were omitted from
   exported bundles, so the bundle failed its own verification;
5. the OpenCode adapter exposed worktree tools without negotiating
   `host.worktree`.

The full suite was green while all five behaviors were reproducible. The gaps
were cross-object invariants, not missing happy-path coverage.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Fix each gap in place with a regression test and keep the public workflow unchanged | Closes the security and assurance gaps without weakening existing tests | Requires additive event fields and small behavioral changes | Chosen |
| Revert the affected claims and mark the features experimental | No code risk | Leaves unsafe behavior in the shipped binary and keeps known defects reachable | Rejected |
| Defer all fixes to a later gate | Less work in this change | The evidence model continues to report green while its stated invariants are false | Rejected |

## Decision

1. Bind Effect Proxy execution to the gate's declared node. A gate approved for
   one node cannot execute an effect prepared for another.
2. Verify every current-tree passing review artifact, not only the latest
   review, before accepting a review quorum.
3. In non-git workspaces, record a symlinked directory as a link entry and
   never traverse it. Directory bundles open state files with nofollow.
4. Store attested snapshots in the content-addressed artifact store, include
   their hashes in event artifact discovery, and allow assessment to fall back
   to the attested artifact only when the workspace file is absent.
5. Negotiate `host.worktree` in the OpenCode runtime pool and host capability
   list, and verify worktree allocation through the real broker.
6. Supporting fixes: parse Nexus quoted values reversibly, allow retry from a
   blocked node, fall back to an ASCII run slug, wire durable capability grants
   into the CLI and plugin host, bound Effect Proxy execution by a declared
   timeout, hash tree files with a size limit, and commit policy changes and
   their audit event in one transaction.
7. Hardening follow-ups: redact stateless HMAC key material from `Debug`,
   lock and prune the durable grant registry, bound plugin-host frame reads,
   drain adapter stderr, ignore symlinked trash entries, make backup paths
   unique, recheck the workspace tree inside the delivery/review commit while
   the store lock is held, carry exemption reason/owner into the proof
   report, and bind `run_id` into every v3 event hash with an explicit
   v2→v3 migration.

## Assumptions

- A1: Existing `EffectPrepared` events without `timeout_secs` are read with a
  600-second default; this is additive event compatibility.
- A2: Snapshot content stored as a content-addressed artifact is acceptable
  evidence for offline verification; live workspace files remain authoritative
  when they exist and match their recorded hash.
- A3: Failing closed on an oversized tree file (1 GiB) is preferable to an
  unbounded read.
- A4: A worktree tool is only useful when the adapter negotiates the broker
  capability it requires.

## Consequences

- Positive: the five reproduced P0 behaviors now have executable regressions.
- Positive: strict review, snapshot bundles, Effect Proxy, and worktree tools
  now fail closed on the tested cross-object cases.
- Negative: workspaces containing symlinked directories may fail bundle export
  rather than silently importing external files.
- Negative: old snapshot events without a stored artifact may need re-attestation
  before their bundles can be verified.
- Negative: the additive `timeout_secs` field changes the canonical digest of
  newly prepared effects; old effects remain readable with the default.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A gate approved for one node cannot execute another node's effect | Integration test | `approved_gate_cannot_execute_an_effect_for_another_node` | PASS |
| V-2 | Strict dual review rejects a missing reviewer artifact | Integration test | `strict_dual_review_requires_every_current_report_artifact` | PASS |
| V-3 | Non-git tree capture does not traverse symlinked directories | Unit test and CLI export check | `symlinked_directories_are_not_traversed` | PASS |
| V-4 | A Research bundle with an out-of-scope snapshot verifies offline | Integration test | `research_bundle_verifies_with_an_out_of_scope_snapshot` | PASS |
| V-5 | The adapter negotiates `host.worktree` and allocates a real worktree | Unit and broker integration tests | `runtime pool negotiates the worktree capability`; `adapter runtime negotiates worktree allocation with the real broker` | PASS |
| V-6 | Nexus preserves backslashes, quotes, and newlines across a roundtrip | Unit test | `quoted_values_preserve_backslashes_quotes_and_newlines` | PASS |
| V-7 | Effect execution is bounded by its declared timeout | Integration test | `effect_execution_is_bounded_by_its_declared_timeout` | PASS |
| V-8 | A capability issued by `plugin-host` is consumed by a separate CLI process | CLI integration test | `capability_issued_by_plugin_host_is_consumed_by_a_separate_cli_process` | PASS |
| V-9 | The complete workspace verification still passes | `./tools/verify.sh` | Full fmt, Clippy, Rust, Python, and adapter suites | PASS |
| V-10 | Stateless HMAC secrets are not exposed by `Debug` | Unit test | `stateless_authority_debug_output_redacts_secrets` | PASS |
| V-11 | Oversized plugin-host frames fail before unbounded allocation | CLI integration test | `oversized_frame_is_rejected_before_unbounded_allocation` | PASS |
| V-12 | Repeated backups and symlinked trash entries are safe | Store and app tests | `backup_paths_are_unique_for_repeated_migrations`; `trash_cleanup_does_not_follow_symlinked_gc_entries` | PASS |
| V-13 | Exemption reason/owner are available in the proof report | Integration test | `docs_report_and_next_share_current_assessment` | PASS |
| V-14 | Legacy semantic events without exemption details keep their hash | Unit test | `legacy_semantic_events_without_exemption_details_remain_hash_compatible` | PASS |
| V-15 | Event hashes bind the run id and legacy chains migrate explicitly | Unit and migration tests | `run_id_is_part_of_the_hash_chain`; `dry_run_is_byte_identical_and_apply_rewrites_hashes_for_v3` | PASS |
| V-16 | Legacy event schemas cannot be written back after migration | Store test | `legacy_event_schema_cannot_be_written_back` | PASS |
| V-17 | Legacy v2 bundles remain verifiable through legacy chain validation | Bundle test | `legacy_v2_bundle_still_verifies` | PASS |
| V-18 | Oversized evidence/report reads fail closed before allocation | Unit tests | `oversized_evidence_reads_fail_closed`; `oversized_workspace_evidence_reads_fail_closed` | PASS |

## Revisit triggers

- Remote/containerized execution introduces a different gate-to-effect binding
  boundary.
- Strict review gains reviewer identity attestation or signed review events.
- Bundle transport requires representing symlinks as first-class entries.
- Snapshot evidence is produced by a remote collector rather than a local file.

## Rollback

Revert the commits containing the gate-node check, the per-review artifact
verification, the symlink-safe walk, the snapshot artifact discovery, and the
adapter capability list. The additive event field and the snapshot artifact
fallback require no irreversible migration; old events remain readable.
