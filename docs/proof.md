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
- `artifacts/sha256/` (review reports, semantic reports, observed gate output,
  and attested external snapshots)
- `manifest.json` with graph/event hashes, event head, tree digest, Merkle root,
  artifact hashes, and projection version

The manifest is written last and acts as the bundle commit marker.

## Compressed archives

`gts export --output dist/proof.tar.gz --compress` streams the same entries
through gzip into a same-directory temporary file and publishes the archive
atomically. Tar metadata is normalized and repeated exports are byte-identical
for unchanged inputs. Directory export remains available and unchanged.

`verify-bundle` and `sign-bundle` auto-detect archive files. Extraction accepts
only unique relative normal paths and directory/regular-file entries. Symlinks,
hardlinks, devices, FIFOs, traversal, duplicate paths, non-final manifests, and
corrupt/truncated gzip fail closed. Limits are 200,000 entries, 1 GiB per file,
and 8 GiB total uncompressed bytes. All gzip members are consumed and trailing
data is rejected. Artifact files are streamed through the writer while their
SHA-256 is checked. The archive is only a transport container; all manifest,
Merkle, event, artifact, delivery, and signature checks still run.

## Federated bundle digests

`FederatedAttested` records a bundle digest and a manifest digest. For `.tar.gz`
inputs the bundle digest is the archive byte hash; a directory bundle has no
single byte stream, so its bundle digest is the verified canonical manifest
hash. `manifest_sha256` is always the canonical manifest hash.

## Standalone verifier

`gts-verify` is a separate binary and library that does not link the workflow
runtime or read `.goodtime`. It accepts current v3 directory bundles, performs
the same manifest/event/tree/Merkle/artifact checks, and replays the assessment.
Signatures require an externally pinned SPKI key; revocation stores are a later
identity-plane concern.

## Independent verification

`gts verify-bundle dist/proof` validates the manifest, state hashes, event chain,
workspace file set, tree digest, Merkle root, and artifacts. It then replays the
assessment entirely from the bundle. It does not read the live workspace.

## Bundle signatures

`gts sign-bundle dist/proof --signing-key key.pem` accepts an external PKCS#8
PEM private key and writes `bundle.sig.json` atomically. The signed payload is
the compact Serde JSON serialization of `manifest.json`; formatting whitespace
is irrelevant, while any manifest field change invalidates the signature. The
sidecar records the signature schema, Ed25519 algorithm, canonical manifest
hash, public-key hash, and detached signature. Unknown fields are rejected. The
manifest is read once as a bounded regular-file snapshot; the same bytes are
used for verification and signing. Manifests, sidecars, and keys are opened
without following final-component symlinks and must be regular files, so FIFO
and device inputs fail closed. Private-key PEM text is held in a zeroizing
buffer.

`gts verify-bundle dist/proof --public-key public.pem` uses an external SPKI PEM
public key and strict Ed25519 verification. Keys must remain outside the bundle.
A signed bundle without a supplied key, an unsigned bundle with a supplied key,
a wrong key, malformed sidecar, or modified signed payload fails closed. Plain
`gts verify-bundle dist/proof` continues to verify unsigned bundle integrity.
Signatures establish origin only when the caller independently trusts the
public key; key rotation and revocation remain out of band.

Verification status is deliberately layered:

| Field | Meaning |
|---|---|
| `signature_ok: null` | Unsigned bundle verified without a key requirement |
| `signature_ok: false` | A signature was required or expected, but the key was missing, wrong, or invalid |
| `signature_ok: true` | The detached signature strictly verifies over the canonical manifest |
| `manifest_ok` | Manifest, signature policy, workspace, event, and artifact integrity checks passed |
| `delivery_ok` | Offline workflow and assurance replay passed |
| `ok` | Both `manifest_ok` and `delivery_ok` are true |

A valid signature does not prove that workspace or delivery content is intact.
For example, a workspace file changed after signing leaves `signature_ok=true`
but forces `manifest_ok=false`, `delivery_ok=false`, and `ok=false`.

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
