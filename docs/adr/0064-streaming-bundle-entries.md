# ADR-0064: Streaming bundle entry sources

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

ADR-0062 moved bundle export onto workspace and artifact ports, but it buffered
every workspace file and artifact in a `Vec<u8>` before writing the bundle. Large
repositories or artifacts would consume memory proportional to the whole bundle,
and a remote workspace/artifact service would be forced to transfer everything
through memory.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add streaming `Reader` and `VerifiedReader` entry sources | Constant-memory export; hash verification remains streaming | Archive API gains interior-mutability readers and sizes | Chosen |
| Keep byte entries | Small API | Memory grows with bundle size | Rejected |
| Extract to a temporary local directory first | Reuses file entries | Reintroduces local staging and copies | Rejected |
| Stream only artifacts, not workspace files | Smaller change | Large source trees still buffer | Rejected |

## Decision

1. Add `EntryReader` with a reader and declared size, using interior mutability so
   archive writing can consume it through a borrowed entry.
2. Add `BundleEntrySource::Reader` and `VerifiedReader`.
3. `write_archive` streams both variants into tar, using `HashingReader` for the
   verified variant.
4. Add `WorkspacePort::open` and `ArtifactPort::open`, returning a reader and size.
5. Kernel bundle export uses:
   - `VerifiedReader` for tree files and content-addressed artifacts
   - `Reader` for final artifacts without a manifest hash
6. Directory export uses `copy_reader` / `copy_verified_reader`; verified output
   is checked after the stream is written.
7. State text and manifest bytes remain in memory; they are small relative to
   workspace/artifact content.

## Assumptions

- A1: Ports can provide a size alongside a reader; tar requires a size header.
- A2: A reader can be consumed once; bundle entries are not reused.
- A3: Streaming hash verification is sufficient; no random access is needed.

## Consequences

- Positive: Bundle export memory is bounded by per-file buffers, not bundle size.
- Positive: Remote workspace/artifact implementations can stream content.
- Positive: Hash verification stays attached to the stream.
- Negative: `EntryReader` needs interior mutability and a declared size.
- Negative: A wrong size can produce a malformed tar entry; local ports use file
  metadata and remote ports must be correct.
- Negative: State and manifest bytes remain buffered.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Streamed reader entries preserve exact bytes | Archive unit test | `streamed_entries_preserve_bytes_and_verified_hashes` | PASS |
| V-2 | Verified reader entries reject a wrong hash | Archive unit test | `streamed_entries_preserve_bytes_and_verified_hashes` | PASS |
| V-3 | Kernel bundle export uses streaming ports | Kernel integration test | `bundle_export_reads_workspace_and_artifacts_through_ports` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Tar size cannot be known before streaming.
- Entries need retries or multiple consumers.
- State/manifest buffering becomes significant.
- Remote transport needs range requests or chunked framing.

## Rollback

Remove `Reader`/`VerifiedReader`, restore byte entries in kernel bundle export,
and drop `WorkspacePort::open` / `ArtifactPort::open`. No event or bundle
migration is required.
