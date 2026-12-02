# ADR-0099: PostgreSQL remote store backend

- Status: superseded by ADR-0111
- Date: 2026-12-02
- Validation: PASS

## Context

`RemoteStore` had a backend trait but only an in-memory implementation.
Gate 15 needs durable remote state with atomic compare-and-swap and tenant
isolation. PostgreSQL was chosen because row locking makes the CAS semantics
explicit and testable.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| PostgreSQL backend with `SELECT ... FOR UPDATE` CAS | Durable, transactional, clear conflict semantics | Requires a database and connection management | Chosen |
| S3 object store with conditional writes | No database | ETag/conditional semantics vary by provider; archive layout work | Deferred |
| Keep in-memory only | No infrastructure | No durability or multi-process authority | Rejected |
| Append-only event file on a shared filesystem | Simple | Locking and CAS across hosts remain fragile | Rejected |

## Decision

1. Add `PostgresRemoteBackend` implementing `RemoteStoreBackend`.
2. Store one row per `(tenant, key)` with `version` and `BYTEA payload`.
3. `put` opens a transaction, locks the row `FOR UPDATE`, checks the expected
   version, inserts version 1, or updates to version+1. Stale versions return
   `StoreError::Conflict`.
4. `list` uses a literal prefix comparison, not `LIKE`, so `%` and `_` in keys
   are not wildcards.
5. Create the table on connect and expose `delete_tenant` for test/admin
   cleanup.
6. Keep the in-memory backend as the default for local tests.
7. Add an integration test gated by `GTS_POSTGRES_URL`; CI runs it against a
   PostgreSQL 16 service container.

## Assumptions

- A1: The configured role may create the `gts_remote_objects` table.
- A2: A single `RemoteStore` process owns a tenant/key at a time; the database
  enforces cross-process CAS.
- A3: One state blob per tenant is acceptable for the current event volumes.

## Consequences

- Positive: Authority state survives process/host restarts.
- Positive: Concurrent writers conflict instead of silently overwriting.
- Positive: Tenant keys are isolated by table primary key.
- Negative: A single synchronous connection behind a mutex is not a pool.
- Negative: No TLS, retry policy, or migration framework yet.
- Negative: One blob rewrite per commit; chunked storage remains future work.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Postgres persists, isolates tenants, and rejects stale commits | Integration test against local PostgreSQL 16 | `postgres_backend_persists_isolates_and_rejects_stale_commits` | PASS |
| V-2 | The backend compiles in the workspace | `cargo check` / Clippy | workspace build | PASS |
| V-3 | CI runs the backend against PostgreSQL 16 | CI job | `postgres-store` job with service container | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Connection pooling, TLS, or retry policy.
- Schema migrations and multi-key transactions.
- Chunked or append-only event storage.
- Remote artifact GC and quota policy.

## Rollback

Remove the Postgres backend dependency and CI job; `RemoteStore` falls back to
the in-memory backend. No event or bundle format changes.
