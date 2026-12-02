# ADR-0103: Store and journal I/O fault injection

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

The existing fault matrices inject process exits at store and journal durability
points, but do not exercise I/O errors. A failed fsync, a full disk, or a
read-only filesystem must fail closed without acknowledging a commit or
silently leaving mixed state.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Environment-controlled I/O faults at write/fsync/rename/dir-sync | Deterministic regression tests for every failure stage | Fault hook is compiled into binaries | Chosen |
| Only use real read-only mounts/disk-full images | Real kernel errors | Slow, platform-specific, hard to force ENOSPC | Deferred |
| Rely on process-crash tests | No new hooks | Does not cover I/O error returns | Rejected |
| Ignore fsync errors | No test work | Acknowledges uncommitted state | Rejected |

## Decision

1. Add `GTS_STORE_IO_FAULT` with modes `disk-full`, `read-only`, `fsync`,
   `rename`, and `dir-sync`.
2. Add `GTS_JOURNAL_IO_FAULT` with the same modes for worker journal writes.
3. Fail before the durable step associated with the mode:
   - disk-full/read-only before writing;
   - fsync after the write but before sync;
   - rename after sync but before rename;
   - dir-sync after rename but before directory sync.
4. Propagate the error; never return a success response for an unpersisted
   store or journal write.
5. Add tests that assert the previous store state remains readable and that
   journal replay does not re-execute side effects.
6. Keep real filesystem/VM fault injection for the next Gate 17 slice.

## Assumptions

- A1: The injection environment is controlled by the test/operator.
- A2: A failed write must not be retried as success inside the same call.
- A3: Temp files are cleaned or ignored after an injected failure.

## Consequences

- Positive: fsync/rename/directory errors are covered deterministically.
- Positive: Disk-full and read-only failures fail closed.
- Positive: Journal errors leave a started marker and refuse replay.
- Negative: No actual ENOSPC or kernel read-only mount test yet.
- Negative: The fault hook is present in release binaries behind an env var.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Store I/O failures leave the previous state intact | Store integration test | `io_faults_leave_the_previous_state_intact` | PASS |
| V-2 | Journal I/O failures do not replay side effects | Worker integration test | `journal_io_faults_fail_closed_without_replaying_side_effects` | PASS |
| V-3 | Existing crash matrices still pass | Store and worker suites | `cargo test` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Real disk-full/read-only filesystem tests.
- VM block-layer power-loss injection.
- Retry/backoff policy for transient I/O errors.
- Filesystems with different fsync/dir-sync semantics.

## Rollback

Remove the I/O fault hooks and tests. Store and journal formats are unchanged.
