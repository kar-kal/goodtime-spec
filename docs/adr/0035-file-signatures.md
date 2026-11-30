# ADR-0035: Generic detached file signatures

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

Bundle signing proves source evidence, but release manifests and arbitrary
artifacts have no reusable detached-signature contract. Embedding a release-only
signer in Python would duplicate cryptographic policy outside the Rust core.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Generic Ed25519 file signature via core CLI | Reuses proof code and key model | One more local command | Chosen |
| Release-specific Python signer | Localized | Duplicates key parsing and crypto | Rejected |
| OpenSSL subprocess | Ubiquitous | Platform/version and format variance | Rejected |
| Unsigned release manifest | Minimal | Source fields remain caller-asserted | Rejected |

## Decision

Add `FileSignature` in `gts-proof` and explicit CLI commands:

```bash
gts sign-file FILE --signing-key PKCS8.pem [--signature OUT]
gts verify-file FILE --public-key SPKI.pem [--signature SIG]
```

The default sidecar appends `.sig.json` to the full file name, which is injective
(`artifact.bin` → `artifact.bin.sig.json`). Release packaging passes an explicit
`--signature release-manifest.sig.json`. It binds schema, Ed25519 algorithm,
exact file SHA-256, public-key SHA-256, and detached signature bytes. Signing is
single-use/no-clobber and atomic. Verification uses strict Ed25519 verification.
Private keys remain external and zeroized in memory.

Release packaging includes `release-manifest.sig.json` when a signing key is
provided; the sidecar is included in SHA256SUMS. Trust in the release signing key
remains external, exactly like Bundle signing.

## Assumptions

- A1: Callers distribute trusted SPKI public keys out of band.
- A2: Release manifests are small enough for bounded in-memory verification.
- A3: The sidecar and file share a local filesystem for atomic publication.

## Consequences

- Positive: one cryptographic contract for bundles and release manifests.
- Positive: source fields become cryptographically attributable.
- Negative: release signing key lifecycle remains external.
- Risk: compromised keys can sign malicious manifests until revoked out of band.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Exact bytes verify with matching key | CLI integration test | file signature tests | PASS |
| V-2 | Wrong key and tampering fail | CLI integration test | file signature tests | PASS |
| V-3 | Existing signatures are not overwritten | CLI integration test | file signature tests | PASS |
| V-4 | Release manifest signature is included and hashed | Release smoke | final RC | PASS |
| V-5 | Existing Bundle and full workspace behavior remain green | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Key rotation/revocation or hardware-backed signing is required.
- Large-file streaming signatures become necessary.
- Registry publication requires platform-native signing.

## Rollback

Remove the generic file commands and release manifest signing. Keep Bundle
signatures and checksums; do not claim cryptographic release attribution.
