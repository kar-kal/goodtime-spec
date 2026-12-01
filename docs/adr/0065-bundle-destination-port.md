# ADR-0065: Bundle destination port

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

Bundle inputs were port-driven, but export still created directories, checked
destination emptiness, wrote entries, and called the archive writer directly in
the kernel. Delivery therefore still assumed a local filesystem destination. A
remote artifact store or a different bundle sink could not receive a bundle
without a local staging directory.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `BundleDestinationPort` with a local default | Completes the delivery I/O boundary; remote sinks become possible | Moves directory/archive writing into a port implementation | Chosen |
| Keep destination writes in the kernel | No change | Delivery still binds to local paths | Rejected |
| Write to a temporary local directory, then upload | Reuses current code | Adds staging, copies, and cleanup | Rejected |
| Add a full streaming remote transport now | Most flexible | Larger protocol and failure model than this slice needs | Deferred |

## Decision

1. Add `BundleDestinationPort`:
   - `write_directory(dest, entries)`
   - `write_archive(dest, entries) -> bytes`
2. Add `LocalBundleDestination`, moving destination emptiness checks, safe path
   joining, directory creation, entry copying, and archive writing out of the
   kernel bundle module.
3. `App` stores `Arc<dyn BundleDestinationPort>` and provides
   `with_bundle_destination`.
4. `export_bundle` and `export_bundle_compressed` build entries and manifests,
   then delegate writing to the port.
5. Keep `BundleExportReport` in the kernel; the port reports write success and
   archive size.
6. Local behavior, safe path rejection, and archive limits are unchanged.

## Assumptions

- A1: A destination port can consume entries once; bundle entries are not reused.
- A2: The destination path remains a `Path`; remote implementations may interpret
  it as a logical target name.
- A3: Archive writing remains gzip-tar in the local implementation.

## Consequences

- Positive: Bundle output can target memory, a remote store, or another sink.
- Positive: Kernel bundle export no longer creates directories or copies files.
- Positive: Local safe-join and destination checks are centralized.
- Negative: `Path` is still the destination identifier.
- Negative: Remote transport, retries, and partial-write recovery are not covered.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Directory and archive output go through the destination port | Kernel integration test | `bundle_destination_port_controls_directory_and_archive_output` | PASS |
| V-2 | Local bundle export still verifies independently | Kernel and verifier tests | `bundle_export_reads_workspace_and_artifacts_through_ports`; `directory_bundle_verifies_without_runtime_state` | PASS |
| V-3 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Remote bundle upload, retries, or resumable writes.
- Destination names need a non-path identifier.
- Bundle output becomes a stream instead of a directory/archive.
- Partial-write cleanup becomes a policy concern.

## Rollback

Remove `BundleDestinationPort`/`LocalBundleDestination`, restore direct
directory/archive writing in `bundle.rs`, and delete the destination test. No
event or bundle migration is required.
