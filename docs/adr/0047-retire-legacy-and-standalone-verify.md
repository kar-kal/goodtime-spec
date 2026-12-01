# ADR-0047: Retire legacy schemas and introduce a standalone verifier

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

ADR-0046 established the current v3 event hash, but the codebase still carried
legacy migration paths, v1/v2 event validation, legacy bundle fallback, and a
`gts migrate` command. The project is deliberately moving toward a three-plane
architecture: authority, execution, and verification. Maintaining legacy
schemas inside the authority kernel increases the trusted computing base and
keeps the verifier coupled to runtime compatibility rules.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Keep legacy migration and bundle compatibility | Old artifacts keep working | Larger trusted base; every verifier carries legacy semantics | Rejected |
| Retire legacy schemas; add an independent directory-bundle verifier | Smaller, auditable kernel; verifier does not link the runtime | Old artifacts must be re-exported; compressed bundle verification returns in a later slice | Chosen |
| Rewrite the whole workspace into new crates immediately | Clean target shape | High risk and no incremental evidence | Rejected |

## Decision

1. Only `goodtime-spec/events/v3` is readable or writable. The v1/v2 constants,
   legacy hash validation, `parse_legacy_events`, migration backup/commit
   surface, and `gts migrate` are removed.
2. Legacy event bundles and compressed archive bundles are not accepted by the
   new verification plane.
3. Add `gts-verify`, a standalone library and binary that depends on the model,
   store parsing, evidence assessment, artifacts, and proof crates, but not on
   `gts-app`, the workflow runtime, or the CLI composition.
4. `gts-verify` verifies directory bundles with:
   - manifest, graph, event, tree, Merkle, and artifact checks;
   - strict v3 event validation;
   - optional detached Ed25519 signature with an external public key;
   - a full offline assessment replay.
5. Make `gts-verify` the single verification implementation. `gts-app` delegates
   bundle verification to it, and the bundle archive reader/writer moves into
   the verifier crate.
6. Verify compressed bundles by safe extraction into a temporary directory and
   replaying the same directory verification; no workspace tree is trusted from
   the live repository.

## Assumptions

- A1: Existing users can re-export bundles under v3 rather than require legacy
  readers.
- A2: Directory bundles are the canonical verification artifact for this phase;
  compressed transport can be added without changing evidence semantics.
- A3: A verifier may link evidence/proof/store parsing but must not link the
  application/workflow authority.

## Consequences

- Positive: the verifier's trusted base excludes `gts-app`, broker, CLI, and
  workflow state.
- Positive: removal of migration code makes the event schema and hash rules
  single-version and easier to audit.
- Negative: old v1/v2 bundles and v2 compressed bundles are unverifiable until a
  separate legacy tool or re-export path exists.
- Positive: `gts verify-bundle` and `gts-verify` now share one implementation.
- Negative: compressed verification stages extracted workspace files on disk.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A directory bundle verifies without live runtime state | Integration test | `directory_bundle_verifies_without_runtime_state` | PASS |
| V-2 | Tampered bundle content fails | Integration test | `tampered_workspace_fails` | PASS |
| V-3 | The standalone binary exits successfully on a valid bundle | Integration test | `standalone_binary_verifies_and_reports_exit_code` | PASS |
| V-4 | Legacy event readers and migration commands are gone | Build and test removal | `cargo test --workspace`; no `gts-migration` member | PASS |
| V-5 | v3 event parsing is the only accepted schema | Store/model tests | `cargo test -p gts-model -p gts-store` | PASS |
| V-6 | A bundle workspace inside a git repository uses its own non-git tree for both manifest checks and assessment replay | Integration test | `bundle_inside_a_git_repo_verifies_with_the_non_git_walk` | PASS |
| V-7 | Compressed bundles verify through the standalone verifier | Integration test | `compressed_bundle_verifies_via_standalone_extraction` | PASS |
| V-8 | The runtime delegates verification instead of duplicating it | `cargo test --workspace`; app bundle tests | `bundle` and `bundle_archive` suites | PASS |

## Revisit triggers

- Compressed or remote bundle transport becomes a required verification input.
- A real external user needs to verify pre-v3 artifacts.
- The runtime is moved onto `gts-verify` and the duplicate verifier can be
  removed.

## Rollback

Restore the removed `gts-migration` crate, legacy model/store helpers, and
`gts migrate` command from git history. Re-add the legacy bundle fallback only
if an external compatibility requirement is approved; do not silently weaken
the strict v3 verifier.
