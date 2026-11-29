# ADR-0002: Nexus declarations plus hash-chained facts

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Human-readable declarations and append-only execution facts have different
lifecycles. Mixing them into one mutable document makes audit, concurrency and
replay difficult; making everything events makes simple declarations hard to
read.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Nexus declarations + hash-chained NDJSON facts | Readable graph, immutable history, simple replay | Two physical artifacts require one transaction | Chosen |
| Single Nexus graph | One file | Rewrites history, merge conflicts, weak append-only semantics | Rejected |
| Pure event sourcing | Maximal historical purity | High projection and schema-evolution cost | Deferred |

## Decision

Store declarations in `run.nexus`. Store workflow events, observations,
semantic measurements, reviews and approvals in an append-only hash-chained
NDJSON log. Commit both through one durable journal. Derive current status.

## Assumptions

- A1: Declarations change less often than facts.
- A2: Hash chaining plus atomic commits is sufficient for accidental corruption.
- A3: Whole-log cryptographic attestation can be added later without changing facts.

## Consequences

- Positive: readable state, tamper-evident edits, deterministic replay.
- Negative: recovery must understand both artifacts; event schema needs versioning.
- Risk: a whole-log rewrite is not detectable without an external anchor.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Nexus roundtrip is deterministic | Parse/serialize equality test | gts-nexus tests | PASS |
| V-2 | Editing an event breaks the chain | Tamper test | gts-model event_chain | PASS |
| V-3 | Interrupted commits roll forward | Journal recovery test | gts-store tests | PASS |
| V-4 | Stale writers cannot lose updates | Optimistic conflict test | gts-store conflict test | PASS |

## Revisit triggers

- Event replay becomes a measurable bottleneck.
- Schema migrations cannot preserve old event meaning.
- Independent verification requires stronger anchoring.

## Rollback

Keep the event model. Add snapshots, Merkle anchors or declaration events rather
than returning to a single mutable graph.
