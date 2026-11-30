# Proof infrastructure

## Content-addressed artifacts

Review reports, semantic reports, and captured semantic-gate output are stored
under `.goodtime/artifacts/sha256/<hash>`. Events retain the workspace path for
readability and the SHA-256 for verification. If the path is missing or changed,
verification falls back to the artifact bytes.

## Merkle snapshots

A snapshot computes a deterministic binary Merkle root over sorted
`(path, content-id)` leaves. The tree digest remains the freshness anchor; the
Merkle root is the portable snapshot identity.

## Export bundles

`gts export --output dist/proof` writes:

- `state/run.nexus`
- `state/events.ndjson`
- `workspace/` with the in-scope tree and referenced evidence paths
- `artifacts/sha256/`
- `manifest.json` with graph/event hashes, event head, tree digest, Merkle root,
  artifact hashes, and projection version

The manifest is written last and acts as the bundle commit marker.

## Independent verification

`gts verify-bundle dist/proof` validates the manifest, state hashes, event chain,
workspace file set, tree digest, Merkle root, and artifacts. It then replays the
assessment entirely from the bundle. It does not read the live workspace.

## Projection version

Every assessment and bundle carries `PROJECTION_VERSION`. Unknown versions are
rejected rather than silently reinterpreted.

## Crash testing

The store has environment-controlled crash points after journal, run, and event
writes and after journal removal. A child-process test matrix verifies recovery
at each point. A separate I/O-checkpoint matrix returns errors before and after
writes/removal and before final directory sync, then verifies exact old or
complete new graph/event state with no journal or temporary-file debris. These
checks prove process-exit and synchronous checkpoint-error behavior, not
sudden power-loss safety.
