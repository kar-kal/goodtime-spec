# ADR-0059: Kernel tree and artifact ports

- Status: accepted
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0061 adds workspace reads for reports and final artifacts.

## Context

`StorePort` let the kernel replace authority state, but every tree capture still
called `gts_evidence::capture_tree_scoped` and every report/artifact write called
`gts_artifact::ArtifactStore`. Bundle export and retention also reached directly
for artifact file paths and metadata. A memory or remote execution plane still
needed a local workspace and artifact directory.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `TreePort` and `ArtifactPort` with local defaults | Kernel writes and tree captures become replaceable; small incremental boundary | Evidence reads and full assessment still use local helpers | Chosen |
| Put tree, artifacts, and assessment in one workspace port | Complete workspace abstraction | Larger rewrite; assessment has its own report and rule surface | Deferred |
| Only abstract tree capture | Smallest change | Artifact writes still bind to `.goodtime/artifacts` | Rejected |
| Leave direct calls and use a memory root | No API change | Kernel still depends on local filesystem layout | Rejected |

## Decision

1. Add `TreePort::capture(root, scope) -> TreeSnapshot` with `LocalTree`.
2. Add `ArtifactPort` with:
   - `put_bytes`
   - `inventory`
   - `path`
   - `size`
   and `LocalArtifacts` as the default implementation over `gts-artifact`.
3. Store both as `Arc<dyn ...>` in `App` and add `with_tree` / `with_artifacts`.
4. Replace kernel tree captures, report hashing writes, semantic artifact writes,
   bundle export artifact entries, retention inventory, and artifact size reads
   with the ports.
5. Keep evidence artifact reads (`read_evidence_artifact`), file hashing, and
   `assess` on local helpers in this slice. They need a separate evidence-read
   and assessment contract.

## Assumptions

- A1: `TreeSnapshot` is the right boundary type; remote capture can produce the
  same digest and file map.
- A2: `ArtifactPort::path` remains necessary for bundle archive entries until
  bundle delivery has its own streaming contract.
- A3: A memory artifact store can return stable hashes and ignore paths for
  non-bundle operations.

## Consequences

- Positive: Review hashing and lease tree binding can run entirely through
  injected ports.
- Positive: Artifact writes no longer construct a local `ArtifactStore` at each
  call site.
- Positive: Local defaults preserve all existing behavior.
- Negative: `ArtifactPort::path` exposes a filesystem-shaped concept.
- Negative: Assessment and evidence reads still require a local workspace.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Tree and artifact ports drive review report and tree binding | Kernel integration test | `tree_and_artifact_ports_drive_review_hashing` | PASS |
| V-2 | Store, clock, and runner ports still work together | Kernel port tests | `ports` suite | PASS |
| V-3 | Default local behavior is unchanged | Full workspace suite | `cargo test --workspace` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Assessment and evidence reads are ported.
- Bundle delivery stops using artifact file paths.
- Remote artifact service or content-addressed transport is introduced.
- Tree capture needs commit metadata from a non-git source.

## Rollback

Remove the port fields/builders, restore direct `capture_tree_scoped` and
`ArtifactStore` calls, and delete the port test. No event or bundle migration is
required.
