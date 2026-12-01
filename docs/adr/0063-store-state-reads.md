# ADR-0063: Store state reads instead of state paths

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

After bundle export moved to workspace/artifact ports, the kernel still called
`StorePort::paths()` to find `run.nexus` and `events.ndjson` and read them with
`std::fs::read_to_string`. That leaked the FileStore directory layout into bundle
export and kept memory or remote stores from producing bundles.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `read_run` and `read_events` to `StorePort` and remove `paths` | Removes store layout from the kernel; memory store can export bundles | Two more store methods | Chosen |
| Keep `paths` and special-case FileStore | No API change | Kernel still knows file names and layout | Rejected |
| Return a whole serialized snapshot | One method | Re-serializes declarations and events even when not needed | Rejected |
| Move bundle export into FileStore | No store API change | Delivery policy moves into the storage adapter | Rejected |

## Decision

1. Add `StorePort::read_run() -> String` and `read_events() -> String`.
2. Remove `StorePort::paths()` from the kernel-facing trait.
3. `FileStore` resolves its own paths internally; `MemoryStore` serializes its
   in-memory graph and event log.
4. Bundle export reads run/event text through the port.
5. Keep bundle destination writing and archive filesystem operations in delivery;
   they are output concerns, not state reads.

## Assumptions

- A1: Run graph and event log text are the canonical bundle state representation.
- A2: A remote store can return the same text without exposing paths.
- A3: Archive creation remains local for now.

## Consequences

- Positive: The kernel no longer knows `run.nexus` or `events.ndjson` paths.
- Positive: A memory store can export a bundle without local `.goodtime` state.
- Positive: FileStore path layout becomes an implementation detail.
- Negative: `read_run`/`read_events` may serialize a remote snapshot twice.
- Negative: Bundle archive writing still touches a local destination.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A memory store can export a bundle through the ports | Kernel integration test | `bundle_export_reads_workspace_and_artifacts_through_ports` | PASS |
| V-2 | FileStore bundle export behavior is unchanged | Full workspace suite | `cargo test --workspace` | PASS |
| V-3 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Archive writing moves to a remote destination.
- State reads need streaming or versioned snapshots.
- Bundle manifests need incremental state access.

## Rollback

Restore `StorePort::paths`, read run/events directly in bundle export, and remove
the two read methods. No event or bundle migration is required.
