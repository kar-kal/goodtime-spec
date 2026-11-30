# ADR-0033: Streaming compressed verification bundles

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Directory bundles are portable but copy the full in-scope tree and artifacts to
disk before verification. Large workspaces therefore require substantial extra
space and make export/verification awkward. Compression must not weaken path
safety, signature binding, deterministic manifests, or offline replay.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Stream a deterministic gzip-compressed tar bundle | Standard tooling, bounded memory, smaller output | Safe extraction and archive limits required | Chosen |
| Export a temporary directory then compress | Reuses directory writer | Still requires a full second tree on disk | Rejected |
| Zip archive | Familiar | Streaming/read limits and canonical metadata vary by implementation | Rejected |
| Remote/object-store bundle | Scalable transfer | Network, credentials, and availability coupling | Rejected |
| Keep directory-only bundles | No new parser | Unbounded export disk usage | Rejected |

## Decision

Add `gts export --output dist/proof.tar.gz --compress`. Export streams tar entries
directly through gzip into a same-directory temporary file and atomically
publishes the archive. Tar metadata is normalized (mode, uid/gid, mtime), entry
paths are deduplicated with last-writer-wins directory semantics, and
`manifest.json` is last. Directory export remains unchanged and compatible.
Artifact files are opened once and streamed through tar/gzip while their
SHA-256 is computed; no whole-artifact buffer or verify/reopen window is used.

`verify-bundle` and `sign-bundle` accept either a directory or a gzip tar file.
Archives are extracted into a private temporary directory only after validating
every entry: relative normal paths only, no duplicates, directories/regular
files only, no symlinks/hardlinks/devices/FIFOs, bounded entry count, per-file
size, and total uncompressed size. A multi-member gzip decoder consumes every
member and rejects corrupt, truncated, or trailing data. The manifest must be
the final tar entry. Signing an archive extracts, signs the directory bundle,
and atomically repacks it; its report path identifies the archive itself.

Limits are 200,000 entries, 1 GiB per file, and 8 GiB total uncompressed bytes.
The archive is a transport container only; the existing manifest, Merkle root,
event chain, artifact hashes, delivery replay, and Ed25519 sidecar remain the
verification authority.

## Assumptions

- A1: Tar and gzip crates provide streaming read/write on supported platforms.
- A2: Callers accept conservative extraction limits for untrusted archives.
- A3: Directory bundles remain available for workflows that avoid archives.
- A4: Atomic same-directory rename is available for archive publication.

## Consequences

- Positive: lower bundle size and no full temporary tree during export.
- Positive: archive verification is offline and path/type/size bounded.
- Negative: archive parsing adds two dependencies and a bounded extraction step.
- Risk: decompression bombs are rejected by policy limits rather than streamed forever.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Compressed export verifies identically to directory export | App integration test | bundle archive tests | PASS |
| V-2 | Repeated compressed exports are byte-deterministic | App integration test | bundle archive test | PASS |
| V-3 | Traversal, duplicate, symlink, hardlink, and device entries reject | Archive unit/integration tests | bundle archive tests | PASS |
| V-4 | Entry, file, and total size limits fail closed | Archive tests | bundle archive tests | PASS |
| V-5 | Truncated/corrupt gzip or non-final manifest rejects | Archive tests | bundle archive tests | PASS |
| V-6 | Signed compressed bundles verify and repack atomically | App/CLI tests | bundle archive tests | PASS |
| V-7 | Existing directory bundle behavior remains green | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Bundle sizes exceed configured extraction limits.
- Streaming archive verification without temporary extraction becomes necessary.
- A standardized canonical archive format is required.

## Rollback

Remove `--compress` and archive auto-detection. Keep directory export, signing,
and verification; reject archive inputs rather than weakening extraction rules.
