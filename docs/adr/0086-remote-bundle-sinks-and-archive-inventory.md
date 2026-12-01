# ADR-0086: Remote-capable bundle sinks and archive inventory

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

`BundleDestinationPort` existed, but `BundleEntrySource::Reader` and
`VerifiedReader` exposed no public read path: only the local archive writer
could consume them. A destination outside `gts-verify` therefore could not
implement a directory or archive sink. Artifact retention also discovered
archived runs by scanning `.goodtime/archive` directly, so GC planning still
assumed a local store layout.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `BundleEntrySource::copy_to` and a `StorePort::archive_bindings` method | Remote sinks can consume entries; GC uses the store boundary | Entry readers are copied through a writer; archive discovery is now a port call | Chosen |
| Expose only `EntryReader` internals | Small API | Remote sinks still need local archive code | Rejected |
| Keep `archive_bindings` in the kernel | No trait change | GC remains tied to `.goodtime/archive` | Rejected |
| Build a full remote object-store client now | End-to-end remote delivery | Credentials, retries, and deployment policy belong to later gates | Deferred |

## Decision

1. Add `BundleEntrySource::copy_to(writer)` that streams bytes and verifies
   `VerifiedFile`/`VerifiedReader` hashes.
2. Add `expected_sha256` and `size_hint` helpers for destination adapters.
3. Add `StorePort::archive_bindings()` returning validated `ArchiveBinding`s.
   `FileStore` scans the local archive directory; a remote store can return the
   same bindings from its own metadata.
4. Change `ReferenceFn` to receive archive bindings plus the current event log.
   The local store still acquires its lock and re-reads current bindings before
   committing GC.
5. `artifact_retention_plan` reads archives through the store port.
6. `Artifact GC` remains a `StorePort` transaction (`commit_artifact_gc`); the
   local implementation owns trash staging, event commit, and restore.
7. Add a test destination that stores directory and archive objects in memory,
   materializes them locally, and verifies both bundles.
8. Add a test store that supplies archive bindings and proves retention uses
   the port instead of the local archive directory.

## Assumptions

- A1: A destination may buffer entries or stream them into an upload writer.
- A2: Archive bindings are validated by the store that owns the archive.
- A3: The destination `Path` remains a logical target identifier.

## Consequences

- Positive: Non-local bundle sinks can consume every entry variant safely.
- Positive: GC planning no longer reaches into `.goodtime/archive`.
- Positive: The GC transaction remains atomic for the local store.
- Negative: A destination that needs random access must buffer entries.
- Negative: Remote GC still needs a store implementation that owns remote
  trash and event coordination.
- Negative: No object-store client or retry policy is included.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A remote destination can receive and verify directory and archive bundles | Kernel integration test | `remote_bundle_destination_materializes_verifiable_directory_and_archive` | PASS |
| V-2 | Retention reads archives through the store port | Kernel integration test | `artifact_retention_reads_archives_through_the_store_port` | PASS |
| V-3 | Existing local bundle and retention behavior still passes | Kernel suites and full verification | ports and retention tests; `./tools/verify.sh` | PASS |

## Revisit triggers

- Object-store or HTTP bundle upload with retries.
- Remote artifact GC with its own staging and recovery.
- Streaming archive writers for non-local sinks.
- Destination identifiers that are not paths.

## Rollback

Remove `copy_to`, `archive_bindings`, and the new reference callback; restore
local archive scanning and the previous entry writer. Bundle formats and events
are unchanged.
