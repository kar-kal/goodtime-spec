# ADR-0085: Crash-consistent worker journal

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

The worker journal already wrote responses through a temporary file and
rename, but it never synced the file or directory. Started markers were
file-synced but not directory-synced, started markers were excluded from
retention, expired tombstones were unbounded, and crashed temporary files
accumulated. A process crash could therefore lose a started marker and allow
a request with side effects to execute twice.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Sync files and directories around create/rename/remove | Durable markers and responses; replay refuses after a crash | Extra fsyncs per request | Chosen |
| Keep rename-only writes | Faster | Rename is not durable across power loss | Rejected |
| Delete started markers during compaction without a tombstone | Bounded files | Replay could re-execute an abandoned request | Rejected |
| Keep expired tombstones forever | No replay window | Unbounded growth | Rejected |

## Decision

1. Add `write_atomic`: create a unique temporary file, write, `sync_all`,
   rename over the destination, then sync the journal directory.
2. `mark_started` creates the marker with `create_new`, writes the payload
   hash, syncs the file, and syncs the directory before execution begins.
3. `store` writes the response atomically, removes the started marker, syncs
   the directory, then compacts.
4. Compaction counts response and started entries toward `max_entries` and
   `max_bytes`. Overflow entries are first converted into durable `.expired`
   tombstones, then removed.
5. Expired tombstones are bounded by `--journal-max-expired` (default 4096);
   the oldest tombstones are evicted first. Eviction defines a replay window
   after which an ancient request id may execute again.
6. `open` removes orphaned `.tmp` files before compacting.
7. A test-only `GTS_WORKER_TEST_CRASH_AFTER_START` environment variable exits
   after the started marker is durable, so tests can exercise the crash path.

## Assumptions

- A1: One worker process writes a journal directory at a time.
- A2: Directory `sync_all` is meaningful on the supported Unix platforms.
- A3: Process-crash evidence is not power-loss evidence.

## Consequences

- Positive: A started request cannot silently replay after a process crash.
- Positive: Responses and tombstones survive rename-only crash windows.
- Positive: Response retention includes in-flight markers.
- Positive: Orphan temporary files do not accumulate.
- Negative: Each request pays additional fsyncs.
- Negative: Expired tombstone eviction permits replay after the retention window.
- Negative: No power-loss fault-injection evidence yet.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A crash after the started marker blocks replay without executing | Runtime integration test | `journal_started_marker_survives_a_worker_crash_and_blocks_replay` | PASS |
| V-2 | Compaction removes orphan temporary files | Runtime integration test | `journal_compaction_removes_orphan_temp_files` | PASS |
| V-3 | Expired tombstones obey the retention bound | Runtime integration test | `journal_expired_markers_are_bounded` | PASS |
| V-4 | Existing replay and retention behavior still passes | Worker suite | journal tests and full verification | PASS |

## Revisit triggers

- Power-loss fault injection or a journal verification tool.
- Multiple writers or a shared journal directory.
- Tombstone compaction into a single index file.
- Longer or configurable replay windows.

## Rollback

Remove directory syncs, retention of started markers, tombstone bounds, and
temporary cleanup. Journal files remain readable; no event or bundle migration
is required.
