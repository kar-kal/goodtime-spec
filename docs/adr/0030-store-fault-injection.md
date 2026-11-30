# ADR-0030: Store checkpoint I/O fault injection

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

The store is tested against real process exit, but ordinary I/O errors at
journal, declaration, event, cleanup, and directory-sync checkpoints are not
part of the regression matrix. These failures can leave mixed live files even
when the journal remains recoverable.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Environment-controlled checkpoint faults in a helper process | Deterministic cross-platform failure matrix | Test hooks in production store path | Chosen |
| Unit-test journal construction only | Simple | Does not exercise commit ordering or cleanup | Rejected |
| External filesystem fault injection | Strong | Platform-specific tooling and unsafe setup | Rejected |
| Claim power-loss safety from process-crash tests | Minimal | Overstates evidence | Rejected |

## Decision

Add inert `GTS_STORE_FAULT_POINT` hooks before journal, run, and event writes
and journal removal, after those writes and removal, and before final directory
sync. A helper process performs a real commit and exits with a distinct error
code when a checkpoint fails.

The parent verifies that every failure recovers to either the exact old state
or the complete new state, never a mixed pair, and that journal/temp debris is
cleaned. This is I/O-checkpoint fault evidence, not power-loss evidence.

## Assumptions

- A1: Filesystem errors are reported synchronously by the tested operations.
- A2: Journal roll-forward remains the recovery authority after a partial commit.
- A3: Fault hooks are inert unless the environment variable is set.
- A4: Supported filesystems provide atomic rename and usable directory sync.

## Consequences

- Positive: deterministic evidence for commit checkpoint failure handling.
- Positive: clearer durability claims and recovery guarantees.
- Negative: additional environment-controlled hooks in the store.
- Risk: sudden power loss can still bypass syscall-level error reporting.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Pre-journal failure preserves the old state | Helper-process matrix | faults test | PASS |
| V-2 | Partial journal/run/event failures roll forward completely | Helper-process matrix | faults test | PASS |
| V-3 | Cleanup and directory-sync failures never expose mixed state | Helper-process matrix | faults test | PASS |
| V-4 | Recovery removes journal and temp debris | Matrix assertions | faults test | PASS |
| V-5 | Normal commits and process-crash matrix remain green | Full verification | `./tools/verify.sh` | PASS |
| V-6 | Durability documentation does not claim power-loss safety | ADR/audit review | ADR-0024/0030 and decision audit | PASS |

## Revisit triggers

- Actual power-loss testing becomes available.
- Fault hooks affect production behavior outside tests.
- Filesystem semantics differ across CI platforms.

## Rollback

Remove the fault hooks and helper matrix. Keep journal recovery and the existing
process-crash tests; continue to limit durability claims to tested behavior.
