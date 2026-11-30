# ADR-0031: Explicit Ed25519 signing for export bundles

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Export bundles already bind graph, events, workspace tree, Merkle root, and
artifacts, but anyone can rewrite the whole bundle consistently. Independent
verification therefore proves internal consistency, not origin. A portable
external trust anchor is required without moving workflow policy into a
platform adapter or storing private keys in the workspace.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Detached Ed25519 signature over the canonical manifest | Standard, portable, small sidecar; private key stays external | Caller must manage PKCS#8/SPKI keys | Chosen |
| Embed a public key in every bundle | Self-describing | No independent trust anchor; key can be replaced with the bundle | Rejected |
| Sign the full archive bytes | Simple whole-file binding | Format-coupled; large signatures require streaming | Rejected |
| Platform-specific notarization service | Strong hosted trust | Broker/platform coupling and availability dependency | Rejected |
| Keep Merkle-only verification | No new dependency | Cannot establish origin | Rejected |

## Decision

Add an explicit `gts sign-bundle BUNDLE --signing-key KEY` command. The key is
PKCS#8 PEM. Signing is allowed only for a currently valid, unsigned bundle and
writes `bundle.sig.json` atomically as a detached signature sidecar.

The signed payload is the compact Serde JSON serialization of
`BundleManifest`, whose fields have fixed declaration order and whose file map
is a BTreeMap. The sidecar binds schema, algorithm, canonical manifest SHA-256,
public-key SHA-256, and the 64-byte Ed25519 signature. Unknown manifest or
sidecar fields are rejected. The manifest is read once as a bounded regular-file
snapshot and those same bytes are verified and signed. Manifests, sidecars, and
keys are opened without following final-component symlinks and must be regular
files; FIFO/device inputs fail closed. Private-key PEM text uses a zeroizing
buffer.

`gts verify-bundle BUNDLE --public-key KEY` accepts an external SPKI PEM public
key and uses strict Ed25519 verification. A signed bundle without a supplied
key fails closed. An unsigned bundle remains compatible with ordinary
`verify-bundle`; supplying a public key to an unsigned bundle fails closed.
Wrong keys, malformed sidecars, and any signed-payload change fail.

No key-generation, key-discovery, environment-key, or embedded-key behavior is
introduced. Private keys never enter manifests, sidecars, events, artifacts, or
Git. This establishes bundle origin only for callers that independently trust
the supplied public key; it is not certificate issuance or key rotation.

## Assumptions

- A1: Callers can provision and protect PKCS#8 private keys and distribute SPKI public keys out of band.
- A2: Serde JSON field order and BTreeMap ordering are stable for schema v1.
- A3: Ed25519-dalek strict verification is the acceptance rule.
- A4: Bundle directories are local filesystems with atomic same-directory rename.

## Consequences

- Positive: independently verifiable origin without broker or plugin coupling.
- Positive: unsigned bundles and existing verification remain compatible.
- Negative: one audited cryptography dependency and explicit key-management responsibility.
- Risk: compromised private keys can sign malicious bundles until revoked out of band.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Valid signed bundle verifies only with the matching external key | App integration tests | bundle signing tests | PASS |
| V-2 | Missing or wrong trusted key fails closed | App integration tests | bundle signing tests | PASS |
| V-3 | Tampering, sidecar/manifest symlinks, and FIFO sidecars fail | App integration tests | bundle signing tests | PASS |
| V-4 | Canonical payload is independent of manifest whitespace | App integration tests | bundle signing tests | PASS |
| V-5 | Invalid or already-signed bundles are not re-signed | App integration tests | bundle signing tests | PASS |
| V-6 | Private-key bytes stay absent and PEM buffers are zeroized | App integration/unit tests | bundle signing and snapshot tests | PASS |
| V-7 | CLI signing and keyed verification work end to end | CLI smoke test | release binary commands | PASS |
| V-8 | Existing unsigned bundle/full workspace behavior remains green | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Key rotation, revocation, or hardware-backed signing becomes required.
- Bundle serialization moves to a non-Serde canonical format.
- Remote or streaming bundle verification becomes required.
- Strict Ed25519 verification proves incompatible with required producers.

## Rollback

Remove the sign command, keyed verification path, signature sidecar, and
cryptography dependency. Keep Merkle manifests and unsigned verification; drop
origin claims and retain the unsigned-bundle risk in the decision audit.
