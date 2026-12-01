# ADR-0084: Empty-workspace bundle layout

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

A run whose authority workspace has no scoped files produced a bundle without a
`workspace/` directory because bundle entries only describe files. Verifying
that bundle failed while canonicalizing the missing workspace rather than
comparing an empty file set. Archives had the same gap.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Always create/publish `workspace/`, and read a missing one as empty during verification | Valid empty bundles; fail-closed file-set check | Verifier has an explicit empty-workspace branch | Chosen |
| Add a synthetic `.keep` file | Directory exists without special handling | Changes the tree and bundle file set | Rejected |
| Reject empty-workspace bundles | No special case | Legitimate runs cannot be delivered | Rejected |
| Require a remote workspace snapshot in every bundle | Complete remote evidence | Larger protocol change; belongs to storage work | Deferred |

## Decision

1. Directory export creates `<bundle>/workspace/` even when no files are present.
2. Archive export writes a leading `workspace/` directory entry.
3. Verification uses an empty temporary directory when `workspace/` is absent.
   The captured file set and Merkle root still compare against the manifest, so
   a non-empty manifest with a missing directory fails closed.
4. Artifact checks continue to use the effective workspace path.

## Assumptions

- A1: An empty workspace is a legitimate state for docs or remote-only runs.
- A2: Directory entries in archives are supported by the current extractor.
- A3: A missing workspace with a non-empty manifest is a verification failure.

## Consequences

- Positive: Empty-workspace bundles verify in directory and archive form.
- Positive: The bundle layout always has a stable workspace root.
- Negative: Verifiers carry an explicit missing-directory branch.
- Negative: Directory entries slightly change archive bytes.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Empty directory and archive bundles verify | Verifier integration test | `empty_workspace_bundles_verify_in_directory_and_archive_form` | PASS |
| V-2 | Existing remote evidence bundles still verify | Remote kernel test and full suite | `kernel_test_and_effect_execute_on_a_remote_workspace_and_verify` | PASS |

## Revisit triggers

- Remote workspace snapshots included in bundles.
- Archive format changes or external bundle producers.
- Artifact retention and pruning policy.

## Rollback

Remove the workspace directory creation, the archive directory entry, and the
verifier empty-directory branch. Bundles with files are unaffected.
