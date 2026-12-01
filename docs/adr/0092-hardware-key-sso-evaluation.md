# ADR-0092: Hardware-backed keys and SSO are deferred trust-anchor options

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

Gate 12 asks for an evaluation of hardware-backed keys and platform SSO as
optional trust anchors. The authority currently uses Ed25519 PKCS#8 keys,
with evented rotation, worker grants, registry reporting, multi-run roots, and
a remote store adapter. Hardware and SSO would change key custody and operator
authentication, not the evidence format.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Keep software Ed25519 keys and add hygiene checks | No format change; portable; offline verification unchanged | Key remains exportable | Chosen default |
| Add an `AuthoritySigner` port for HSM/KMS/TPM providers | Non-exportable signing; explicit provider boundary | Provider must support Ed25519; key lifecycle work | Chosen next step, not implemented here |
| Use SSO as an evidence signer | Single login | Offline verification would depend on the IdP; token replay risk | Rejected |
| Adopt WebAuthn/passkeys as the authority key | Strong user presence | Credentials are not stable artifact signers; format mismatch | Rejected as a signer; accepted as an approval factor |
| Force hardware keys for all local runs | Stronger default | Breaks offline CI and single-user workflows | Rejected |

## Decision

1. Accept the trust-anchor evaluation in `docs/TRUST_ANCHOR_EVALUATION.md`.
2. Keep software Ed25519 keys as the default and preserve all event and bundle
   formats.
3. Treat hardware-backed keys and platform SSO as optional, deferred trust
   anchors. Hardware adoption requires an `AuthoritySigner` port and native
   Ed25519 support (or an explicit algorithm-version migration).
4. Use SSO only for operator authentication, enrollment, approval, and rotation
   policy. Event signatures remain authority-owned.
5. Use WebAuthn/passkeys only as an additional high-impact approval factor.
6. Add a doctor warning when the authority private key is group/world
   accessible; keep enforcement policy for a later release.
7. No hardware or SSO integration is shipped in this slice.

## Assumptions

- A1: Ed25519 remains the evidence signature algorithm.
- A2: Public keys and rotation records remain in bundles and events.
- A3: A future provider can sign canonical bytes without exposing private key
  material.

## Consequences

- Positive: Evaluation is documented with explicit security limits.
- Positive: The current trust model stays portable and offline-verifiable.
- Positive: Key permission hygiene is visible in `gts doctor`.
- Negative: Authority keys remain exportable in the default mode.
- Negative: No HSM, KMS, TPM, or SSO integration exists yet.
- Negative: External provider availability and attestation are untested.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Rotation, revocation, and trust-anchor behavior are covered | Existing API tests | rotation, registry, verifier, multi-run tests | PASS |
| V-2 | Remote tenant isolation and tamper rejection are covered | Remote store tests | `remote_store_*` | PASS |
| V-3 | Insecure software key permissions are reported | Kernel test | `doctor_warns_about_group_accessible_authority_key` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- An approved Ed25519 HSM, TPM, or cloud KMS provider.
- An OIDC/SAML provider selected for operator authentication.
- A decision to migrate away from Ed25519.
- A requirement for threshold signing, attestation, or hardware-backed CI.

## Rollback

Remove the evaluation document and doctor permission warning. No protocol or
bundle migration is required.
