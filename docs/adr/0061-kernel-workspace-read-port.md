# ADR-0061: Kernel workspace read port

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

After `EvidencePort`, the kernel still read report, snapshot, and mutant files
through `read_inside` and checked final artifacts with `Path::exists`. Those are
the last common workspace reads in review, semantic, snapshot, and doctor paths.
A remote or in-memory workspace could provide tree digests and evidence
assessment but still needed local files for reports.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `WorkspacePort` with bounded read and existence checks | Removes the common local report reads; fake workspace becomes possible | Bundle workspace copy and absolute run/event reads remain local | Chosen |
| Put reads into `EvidencePort` | One fewer trait | Mixes evidence rules with generic workspace I/O | Rejected |
| Keep `read_inside` and mount a local workspace | No API change | Remote workspace still needs local files | Rejected |
| Build a full streaming workspace/bundle port now | Complete abstraction | Larger API than needed for the remaining reads | Deferred |

## Decision

1. Add `WorkspacePort` with:
   - `read(root, relative) -> Result<Vec<u8>, AppError>`
   - `exists(root, relative) -> bool`
2. Add `LocalWorkspace`, delegating to the existing bounded, path-confined
   `read_inside` and `Path::exists`.
3. `App` stores `Arc<dyn WorkspacePort>` and provides `with_workspace`.
4. Route review report reads, semantic report reads, external snapshot reads,
   semantic mutant source reads, and final artifact existence checks through the
   port.
5. Keep bundle workspace copying and run/event text reads on local store paths;
   they need a streaming bundle/workspace contract.

## Assumptions

- A1: Workspace-relative report reads are the common remote boundary; absolute
  store paths are a bundle concern.
- A2: Path confinement and size limits stay in `LocalWorkspace`; remote
  implementations must enforce equivalent constraints.
- A3: `exists` is enough for final artifact warnings; content verification stays
  in assessment.

## Consequences

- Positive: Review and semantic report reads can use an in-memory or remote
  workspace.
- Positive: `doctor` final-artifact checks can use the same workspace boundary.
- Positive: Local behavior, limits, and error messages are preserved.
- Negative: Bundle export still copies from the live workspace.
- Negative: Absolute run/event reads remain tied to store paths.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Review report reads use the injected workspace | Kernel integration test | `tree_and_artifact_ports_drive_review_hashing` | PASS |
| V-2 | Local bounded read behavior is unchanged | Full workspace suite | `cargo test --workspace` | PASS |
| V-3 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Bundle export gains a streaming workspace source.
- Remote workspaces need ranged or partial reads.
- Store paths are replaced by a content-addressed state API.
- Snapshot artifacts move out of the workspace.

## Rollback

Remove `WorkspacePort`/`LocalWorkspace`, restore direct `read_inside` calls and
`Path::exists`, and delete the workspace read assertions. No event or bundle
migration is required.
