# ADR-0032: Bundle-backed evidence artifact retention

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Content-addressed evidence artifacts are immutable and hash-verified, but the
store has no reclamation policy. Orphans and archived-run evidence can grow
without bound. Blind age-based deletion would invalidate reviews, semantic
evidence, cycle renewal, or independent delivery replay.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Orphan GC plus signed-bundle-backed archived retention | Reclaims space without sacrificing replayable evidence | Explicit bundle verification and maintenance capability | Chosen |
| Delete all artifacts older than N days | Simple | Can destroy current or only evidence | Rejected |
| Delete only unreferenced orphans | Very safe | Does not bound archived evidence growth | Adopted as one class of candidates |
| External object store | Scalable | Credentials and deployment complexity | Rejected |
| Keep all artifacts forever | No deletion risk | Unbounded local growth | Rejected |

## Decision

Add a read-only retention plan and an explicit apply operation. The current run's
artifact references are always retained. An artifact referenced by archived runs
is eligible only when every referencing archived run has a caller-supplied bundle
that verifies successfully with an external trusted public key, matches the
archive's exact run/event bytes, and covers every artifact referenced by that
archive. Shared artifacts remain retained if any current or non-eligible run
still references them. Regular 64-hex artifact files with no references are
orphan candidates. Archive event logs must validate and project to `Delivered`,
including valid post-delivery evidence refreshes; incomplete or non-delivered
archives fail closed.

Plan is the default and never mutates storage. Apply requires a non-empty reason,
a meta/operator actor, and an exact single-use capability bound to actor, run,
workspace tree, reason, candidate digest, and eligible archive digests. CLI calls
issue and consume the capability in one process; embedded callers can use
explicit challenge/consume methods. Operation ids are globally unique: an exact
GC replay returns the original result, while reuse by any other mutation rejects.

Under the Store lock, apply revalidates the expected state fingerprint, archive
bindings, and all current/non-eligible archive references. Candidates are
atomically renamed into a unique trash directory, an `ArtifactsPruned` event is
committed through the normal journal/fsync/rename path, and trash is removed
after commit. A failure before journal persistence restores renamed files; a
restore failure preserves trash and reports it. A failure after journal
persistence keeps trash and follows the Store's committed/pending-recovery
semantics instead of restoring files underneath the event. The trash path is
recorded in the event and preserved on replay; cleanup failures return warnings.
Symlinks and non-regular entries are rejected at every artifact/archive path
component and never followed or deleted.

## Assumptions

- A1: Event artifact hashes are the authoritative retention references.
- A2: Cycle archives are immutable after close.
- A3: A verified signed bundle with exact archive state and artifact coverage is sufficient to reconstruct archived evidence.
- A4: Candidate files and trash share a local filesystem.
- A5: Callers accept event-recorded maintenance with trash recovery semantics.

## Consequences

- Positive: bounded orphan growth and opt-in archived evidence reclamation.
- Positive: deletion is explicit, reviewable, conflict-safe, and auditable.
- Negative: signed bundles must be retained outside the workspace for archive GC.
- Risk: trash left by a crash requires operator cleanup or a later maintenance pass.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Dry-run never deletes artifacts | App integration test | retention tests | PASS |
| V-2 | Current and shared non-eligible references are retained | App integration tests | retention tests | PASS |
| V-3 | Only verified signed bundles authorize archived candidates | App integration test | retention tests | PASS |
| V-4 | Wrong actor and stale state cannot prune | Capability/store tests | retention tests | PASS |
| V-5 | Stale state cannot prune; pre-journal failure restores files | Store/fault tests | retention and GC fault tests | PASS |
| V-6 | Operation replay is idempotent and cross-mutation reuse rejects | App/store tests | retention tests | PASS |
| V-7 | Symlink/non-regular entries and parent components are never followed | Unix integration tests | retention tests | PASS |
| V-8 | Existing lifecycle and full workspace behavior remain green | Full verification | `./tools/verify.sh` | PASS |
| V-9 | Bundle must match exact archive bytes and cover all artifacts | App integration tests | retention tests | PASS |
| V-10 | Post-journal GC faults keep event/file state consistent | Child-process matrix | GC fault test | PASS |
| V-11 | Truncated/corrupt archives fail closed | App integration test | retention test | PASS |
| V-12 | Restore failure preserves the only trash copy | Child-process test | GC fault test | PASS |

## Revisit triggers

- Remote artifact storage or hardware-backed deletion becomes required.
- Crash-left trash requires automatic recovery.
- Compliance policy requires immutable retention longer than local bundles.

## Rollback

Disable apply and keep plan-only reporting. Retain all artifacts and signed
bundles; remove the maintenance event/capability only with an explicit schema
migration that preserves historical events.
