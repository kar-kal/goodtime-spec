# ADR-0016: Explicit, evidence-preserving schema migration

- Status: superseded by ADR-0047
- Date: 2026-11-29
- Validation: PASS

## Context

The runtime now has versioned run declarations and an event log, but the event
file lacks a persisted schema header and there is no upgrade path for early
artifacts. Implicit read-time upgrades would make old evidence appear current
without an audited decision.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Explicit migration registry with dry-run and backup | Auditable, recoverable, evidence-preserving | More infrastructure | Chosen |
| Read-time implicit upgrade | Convenient | Hidden mutation and false provenance | Rejected |
| Reject old data forever | Simple | Strands existing runs | Rejected |
| Rewrite events during migration | Clean format | Risks changing historical facts | Rejected |

## Decision

Current readers accept only current run and event schemas. Add a migration
registry for the pre-policy run schema and headerless event log. Migration adds
the event header and materializes safe policy/scope defaults without changing
event rows. It supports dry-run and timestamped backups. Unknown future or
foreign schemas are rejected.

## Assumptions

- A1: Event rows are self-describing and can be preserved byte-for-byte.
- A2: A header is sufficient to version the event container.
- A3: Policy/scope defaults are declarations, not evidence.
- A4: Backups plus atomic commit provide a practical rollback path.

## Consequences

- Positive: explicit upgrades, no invented observations, recoverable old runs.
- Negative: users must run migrate before old artifacts load.
- Risk: future migrations may need event-row transformation and stronger anchors.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Current event log persists schema/run header | Store roundtrip test | migration tests | PASS |
| V-2 | Legacy headerless log is rejected by normal load | Negative test | migration test | PASS |
| V-3 | Dry-run writes nothing | Byte comparison test | migration test | PASS |
| V-4 | Migration preserves event rows and chain | Tail/hash comparison | migration test | PASS |
| V-5 | Migration adds only safe policy/scope defaults | Graph assertion | migration test | PASS |
| V-6 | Backup contains original bytes | Backup test | migration test | PASS |
| V-7 | Unknown schema is rejected | Negative test | migration test | PASS |
| V-8 | Current schema is a no-op | Idempotence test | migration test | PASS |

## Revisit triggers

- Event rows need transformation rather than container-only changes.
- Backups are insufficient for compliance or multi-file atomic rollback.
- Schema registries grow large enough to need a dedicated migration language.

## Rollback

Restore the timestamped backup files. The current reader will reject the restored
old schema until migrate is run again; evidence rows remain unchanged.
