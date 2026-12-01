# ADR-0091: Remote store adapter over a versioned backend

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

`StorePort` allowed kernel state to be replaced, but the only production
implementation was `FileStore`. Gate 12 needs a remote-capable adapter with
tenant isolation, optimistic concurrency, and verification on read. No network
service or credentials are defined in this repository yet.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Backend trait plus a tenant-scoped `RemoteStore` using one versioned state blob | Clean boundary; atomic CAS; easy in-memory tests; a future backend can wrap HTTP/S3/SQL | One blob per run; whole state rewritten per commit | Chosen |
| Two keys (run and events) with a transaction | Smaller writes | Needs multi-key transactions or a journal | Deferred |
| Bind directly to HTTP/S3 now | Production-looking | TLS, auth, retries, and deployment policy are undefined | Deferred |
| Keep only FileStore | No new code | No remote adapter evidence | Rejected |

## Decision

1. Add `RemoteStoreBackend`:
   - `get(tenant, key) -> Option<{bytes, version}>`
   - `put(tenant, key, bytes, expected_version) -> new_version`
   - `list(tenant, prefix)`
2. Add `InMemoryRemoteBackend` with generation checks for tests and embedded use.
3. Add `RemoteStore` implementing `StorePort` with a validated tenant name and
   one versioned `state.json` blob containing run and event text.
4. `load` parses the graph and event log, validates the event hash chain, and
   fails closed on tampering or invalid schemas.
5. `commit_expected` and `commit_expected_checked` compare the snapshot
   fingerprint and write with the observed version; stale writers get
   `StoreError::Conflict`.
6. Archive blobs are stored under the tenant's `archives/` prefix and parsed
   with `archive_binding_from_texts`, a new public kernel helper shared with the
   local store.
7. Artifact GC records an `ArtifactsPruned` event and a logical remote trash
   path. Remote artifact bytes are owned by `ArtifactPort`; physical deletion
   is a later adapter responsibility.
8. Keep `FileStore` as the default; no single-run behavior changes.

## Assumptions

- A1: A backend provides compare-and-swap on a version number.
- A2: Whole-state writes are acceptable until a chunked store is designed.
- A3: A tenant name is a stable isolation key.

## Consequences

- Positive: Authority state can live outside the local filesystem.
- Positive: Remote reads verify the event chain and reject tampering.
- Positive: Tenant keys cannot read each other through `RemoteStore`.
- Negative: No HTTP/S3/SQL backend, TLS, retries, or credentials yet.
- Negative: One blob rewrite per commit is not suitable for very large logs.
- Negative: Remote GC does not delete artifact bytes.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Tenants are isolated and stale commits conflict | Runtime integration test | `remote_store_isolates_tenants_and_rejects_stale_commits` | PASS |
| V-2 | A kernel run persists remotely and exports a verifiable bundle | Runtime integration test | `remote_store_persists_a_kernel_run_and_verifiable_bundle` | PASS |
| V-3 | Tampered remote state fails closed | Runtime integration test | `remote_store_rejects_tampered_state` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- HTTP/S3/SQL backend with TLS, retries, and credentials.
- Chunked or append-only event storage.
- Remote artifact GC and physical deletion.
- Multi-run tenant quotas and isolation policy.

## Rollback

Remove `RemoteStore`/`RemoteStoreBackend` and the adapter tests; `FileStore`
remains the default and no events or bundles change.
