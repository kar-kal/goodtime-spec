# ADR-0058: Kernel store port

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

After the clock and test-runner ports, `gts-kernel` still owned a concrete
`gts_store::Store`. Every mutation loaded and committed through the local
filesystem, so the kernel could not run against an in-memory authority state or
a remote store. Store access is also the widest kernel dependency: snapshot
loading, optimistic commits, checked commits, artifact GC, cycle archives, and
state paths.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add an object-safe `StorePort` with a `FileStore` default and inject it into `App` | Kernel no longer binds to local files; memory and remote stores become possible; local default unchanged | Trait methods need boxed closures for checked commits and artifact GC | Chosen |
| Make `App` generic over `S: Store` | Static dispatch and no boxed closures | Infects every `App` type and test with a store type parameter | Rejected |
| Define a smaller read/write interface and remove GC/archive from the port | Cleaner core | Bundle retention and cycle archive would need separate kernel paths | Deferred |
| Keep concrete `Store` and use cfg(test) memory mode | No API change | Production still binds to filesystem; hidden test path | Rejected |

## Decision

1. Add `StorePort` with:
   - `load`
   - `init`
   - `commit_expected`
   - `commit_expected_checked` with a boxed check closure
   - `commit_artifact_gc` with a boxed reference closure
   - `archive`
   - `paths`
2. Add `FileStore`, delegating to `gts_store::Store`; it is the default in
   `App::open` and `App::open_with_durable_grants`.
3. `App.store` becomes `Arc<dyn StorePort>` and `App::with_store` injects a
   replacement.
4. Keep `Snapshot`, `EventLog`, `ArtifactGcRequest`, and `ArtifactGcReceipt` as
   shared store types; the port abstracts I/O, not the data model.
5. Leave artifact storage and workspace tree capture direct in this slice. They
   still use the workspace root and need separate ports.

## Assumptions

- A1: Object-safe methods with boxed closures are an acceptable trade for a
  non-generic `App`.
- A2: A store implementation owns fingerprint conflict checks; `MemoryStore`
  demonstrates the same optimistic contract.
- A3: Archive and artifact GC remain part of the store contract until their
  separation is designed.

## Consequences

- Positive: The kernel can run with no local `.goodtime` state under a custom
  store.
- Positive: Remote or replicated stores can implement the same contract.
- Positive: FileStore preserves all existing conflict, journal, and archive
  behavior.
- Negative: Checked commits and artifact GC allocate boxed closures.
- Negative: `paths` and `archive` expose filesystem-shaped concepts to the port.
- Negative: Artifact storage and tree capture are still local.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The kernel runs on an in-memory store without creating local state | Kernel integration test | `store_port_runs_the_kernel_without_local_state` | PASS |
| V-2 | The default FileStore behavior is unchanged | Full workspace suite | `cargo test --workspace` | PASS |
| V-3 | Checked commits and artifact GC still compile through the port | Full workspace build | `cargo clippy --workspace --all-targets` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Artifact and tree capture ports are introduced.
- Remote store latency or batching requires an async or batched contract.
- A store cannot provide filesystem `paths` or archives.
- Multi-writer coordination replaces optimistic fingerprints.

## Rollback

Restore `App.store: Store`, remove `StorePort`/`FileStore` and `with_store`, and
call `gts_store` methods directly. The memory-store test is removed. No event or
bundle migration is required.
