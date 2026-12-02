# ADR-0109: Remote artifacts and physical GC

- Status: superseded by ADR-0111
- Date: 2026-12-02
- Validation: PASS

## Context

ADR-0032 and ADR-0091 define artifact retention and a remote store adapter. The
remote adapter recorded an `ArtifactsPruned` event and a logical
`remote://.../trash/...` path, but remote artifact bytes were owned by
`ArtifactPort` and no port could physically delete them. The GC report could
therefore claim a prune while the bytes remained.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `ArtifactPort::delete` and a remote content-addressed port | Physical deletion through the existing port boundary | New backend trait and tests | Chosen |
| Delete only through the local store | No new API | Remote bytes remain | Rejected |
| Treat the event as the source of truth and never delete | Simple audit story | Storage grows without bound | Rejected |

## Decision

1. Add `ArtifactPort::delete` with a default unsupported error, and implement
   idempotent physical deletion in `LocalArtifacts`.
2. After a successful artifact GC commit, the kernel invokes
   `ArtifactPort::delete` for every pruned hash.
3. Deletion failures are reported in `ArtifactGcReport::cleanup_warning`
   instead of pretending the bytes were removed.
4. Add `RemoteArtifactBackend` and `RemoteArtifacts`:
   - content-addressed keys;
   - tenant scoping;
   - `put`, `get`, `list`, and physical `delete`;
   - `ArtifactPort` implementation with read, inventory, path, size, and open.
5. Add an in-memory backend for tests and a kernel-level test proving GC calls
   the artifact port's delete for every pruned hash.
6. Keep the existing dry-run and capability gate; physical deletion happens
   only after the event commit.

## Assumptions

- A1: Artifact hashes are content addresses; deleting a hash is safe only after
  the GC plan proves it is unreferenced.
- A2: The event is committed before physical deletion; a crash between them
  leaves an explicit cleanup warning on replay.
- A3: A production object-store backend implements the same trait.

## Consequences

- Positive: Remote artifact bytes can be physically deleted.
- Positive: Deletion is tenant-scoped and content-addressed.
- Positive: Failed deletion is visible, not silently ignored.
- Negative: The CLI does not yet construct a remote artifact backend; this is a
  library/API path until an object store is configured.
- Negative: Large artifacts are read fully into memory by the in-memory
  backend; a production backend should stream.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Remote artifacts round-trip and delete physically | Runtime test | `remote_artifacts_roundtrip_and_physically_delete` | PASS |
| V-2 | Remote artifacts are tenant-scoped | Runtime test | `remote_artifacts_are_tenant_scoped_and_reject_unsafe_names` | PASS |
| V-3 | GC calls delete for every pruned hash | Kernel test | `retention_gc_physically_deletes_through_the_artifact_port` | PASS |
| V-4 | Local GC behavior is unchanged | Retention tests | `cargo test -p gts-kernel --test retention` | PASS |

## Revisit triggers

- A production object-store backend or streaming API.
- Trash/restore policy for remote artifacts.
- Per-tenant quotas or lifecycle rules.
- Approval policy for destructive remote deletion.

## Rollback

Remove the port method, remote module, and kernel delete loop. The GC event and
logical trash path remain as before.
