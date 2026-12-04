# ADR-0088: Journal fsync fault matrix

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

The worker journal now syncs temporary files, renames, and the journal
directory, but durability ordering had no fault evidence. A real power cut
cannot be produced inside the CI environment. The authority store already has
process-crash and I/O-fault matrices (`gts-store/tests/crash.rs` and
`gts-store/tests/faults.rs`); the journal needed an equivalent at its own
fsync/rename boundaries.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Inject process exits at journal durability boundaries | Reproducible evidence for every ordering window | Simulates process crash, not device power loss | Chosen |
| Require real power-cut hardware in CI | Strongest evidence | Not reproducible or portable | Deferred |
| Model-check the journal protocol | Exhaustive interleavings | Separate model and proof maintenance | Deferred |
| Rely on code review only | No harness | No regression signal | Rejected |

## Decision

1. Add a test-only `GTS_JOURNAL_FAULT_POINT` environment variable.
2. Fault points cover:
   - `before-file-sync`
   - `after-file-sync`
   - `after-rename`
   - `after-dir-sync`
   - `before-started-sync`
   - `after-started-sync`
   - `after-started-dir-sync`
   - `before-started-remove`
   - `after-started-remove`
3. On a matching point the worker exits with code 2 at that exact ordering
   boundary.
4. A matrix test crashes a worker while storing a response, restarts it,
   replays the same request id and payload, and asserts:
   - the side-effect command ran exactly once;
   - before response durability the replay is refused by the started marker;
   - after response durability the cached response is returned;
   - orphan temporary files are removed at restart.
5. Keep the existing store crash/fault matrices as the authority-side half of
   the evidence.

## Assumptions

- A1: Process exit at a syscall boundary is a conservative proxy for a crash
  before the next boundary.
- A2: Directory `sync_all` semantics are provided by the host filesystem.
- A3: Device-level power loss may lose the last rename even after a process
  crash test observes it; the durable started marker then still refuses replay.

## Consequences

- Positive: Every journal durability window has a reproducible regression test.
- Positive: At-most-once side effects are checked against a real worker process.
- Positive: Store and journal crash evidence use the same fault-injection style.
- Negative: This is not hardware power-loss evidence.
- Negative: Fsync error paths, disk-full behavior, and filesystem bugs remain
  untested.
- Negative: The fault hook is compiled into the worker binary behind an
  environment variable.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Journal fsync boundaries never replay side effects | Runtime fault matrix | `journal_fsync_fault_matrix_never_replays_side_effects` | PASS |
| V-2 | Authority store crash and I/O faults recover committed state | Store suites | `real_process_crash_matrix_recovers_committed_state`; `checkpoint_io_faults_never_expose_mixed_state` | PASS |
| V-3 | Existing journal retention and replay tests still pass | Worker suite | journal tests | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- A real power-loss lab or VM disk fault injection.
- Fsync failure, disk-full, or read-only filesystem injection.
- Journal format or ordering changes.
- A formal model of journal recovery.

## Rollback

Remove the fault hook and matrix test. Journal behavior and file formats are
unchanged.
