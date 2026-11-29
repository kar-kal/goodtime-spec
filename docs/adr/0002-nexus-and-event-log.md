# ADR-0002: Nexus declarations plus hash-chained facts

- Status: accepted

`run.nexus` stores human-readable declarations. An append-only NDJSON event log
stores workflow events, observations, semantic measurements, reviews, and
approvals. Both are committed atomically through a durable journal. Current
status is always projected from facts rather than stored as an editable field.
