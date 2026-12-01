# ADR-0062: Bundle export through workspace and artifact ports

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`WorkspacePort` and `ArtifactPort` covered kernel reads and writes, but bundle
export still built `BundleEntrySource::File` and `VerifiedFile` entries from the
live workspace root and `.goodtime/artifacts` paths. A remote or in-memory
kernel could not export a bundle because delivery reached around its ports.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Build bundle workspace and artifact entries as bytes from the existing ports | Small, safe boundary; remote sources work immediately | Buffers bundle inputs in memory | Chosen |
| Add a streaming reader variant to `BundleEntrySource` | Constant memory for large bundles | Larger archive API change and lifetime/ownership complexity | Deferred |
| Keep direct file entries | No change | Bundle export still depends on local paths | Rejected |
| Export only after copying into a temporary local workspace | Reuses current code | Reintroduces local staging and hides remote I/O | Rejected |

## Decision

1. Extend `ArtifactPort` with `read(hash)`.
2. Bundle workspace files are read through `WorkspacePort::read` and emitted as
   `BundleEntrySource::Bytes`.
3. Bundle artifact entries and report artifacts are read through
   `ArtifactPort::read`, rehashed, and emitted as bytes. A hash mismatch fails the
   export before the manifest is written.
4. Final artifacts not already in the tree are read through `WorkspacePort`.
5. Keep run/event text reads on store paths and keep bundle writing on the local
   destination; those are delivery/state concerns for a later port.
6. Accept memory buffering in this slice; streaming entry readers are a follow-up.

## Assumptions

- A1: Bundles are small enough for byte entries; large-artifact streaming is a
  separate requirement.
- A2: Rehashing artifact bytes before export is an acceptable cost for the port
  boundary.
- A3: Store paths remain available for run/event state in FileStore.

## Consequences

- Positive: Bundle export works with fake or remote workspace and artifact ports.
- Positive: Artifact bytes are verified again at export time.
- Positive: No bundle code constructs live workspace paths for tree files.
- Negative: Export buffers all workspace and artifact content in memory.
- Negative: Run/event state and archive writing still depend on local store and
  destination paths.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Bundle workspace and artifact entries come from ports | Kernel integration test | `bundle_export_reads_workspace_and_artifacts_through_ports` | PASS |
| V-2 | Exported bundles still satisfy the manifest | Standalone verifier assertion | `report.manifest_ok` in the same test | PASS |
| V-3 | Default local export behavior is unchanged | Full workspace suite | `cargo test --workspace` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Bundles exceed memory budgets or contain large binary artifacts.
- Run/event state moves behind a state-read port.
- Bundle writing moves to a remote destination.
- Streaming archive entries are required.

## Rollback

Restore `File`/`VerifiedFile` entries for workspace and artifacts, remove
`ArtifactPort::read`, and delete the port export test. No event migration is
required.
