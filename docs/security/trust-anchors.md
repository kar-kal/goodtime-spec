# Trust anchor evaluation: hardware-backed keys and SSO

- Date: 2026-12-02
- Status: complete
- Decision: ADR-0092

## Scope

This evaluation covers optional trust anchors for the authority and for
operator authentication. It does not change the current Ed25519 event and
bundle formats. The goal is to decide what can be adopted without weakening
offline verification, rotation, revocation, or tenant isolation.

## Requirements

| ID | Requirement |
|---|---|
| R1 | Evidence signatures remain verifiable offline from public keys and bundles. |
| R2 | Authority private keys should be non-exportable where the platform allows it. |
| R3 | Rotation and revocation must remain explicit, evented, and testable. |
| R4 | Operator authentication must map to `ActorIdentity` without becoming an evidence signature. |
| R5 | Multi-run and multi-tenant authorities must not share mutable run state. |
| R6 | Signing should fail closed when the external key is unavailable or unauthorized. |
| R7 | Local single-run mode must remain the default and work without external services. |
| R8 | The design must state its limits rather than imply hardware or SSO provides end-to-end trust. |

## Threat model

- Stolen authority private key file or backup.
- Malicious or compromised operator session.
- Replay of an SSO token or approval.
- Key rotation that leaves old keys able to sign new evidence.
- Cross-tenant access through a shared store or registry.
- Loss of the external key provider or identity provider.
- Supply-chain compromise of a software signing library.

## Options

| Option | Key custody | Ed25519 support | User presence | Offline verification | Rotation / revocation | Fit |
|---|---|---|---|---|---|---|
| Software PKCS#8 PEM (current) | File, mode 0600 | Native | No | Unchanged | Evented rotation and registry revocation | Default; simple and portable |
| OS keychain (macOS Security, Windows NCrypt, Secret Service) | OS-protected, sometimes non-exportable | Platform-dependent | Optional | Unchanged if public key is published | Key handle rotation; revocation is local | Good for desktop operators |
| TPM 2.0 / PKCS#11 / YubiHSM | Hardware or HSM | Often RSA/ECDSA; Ed25519 varies | Optional PIN | Unchanged | Handle rotation; attestation possible | Strong authority custody if Ed25519 is available |
| Cloud KMS | Provider-managed, non-exportable | Ed25519 availability varies by provider | Provider IAM | Unchanged | Versioned keys and IAM revocation | Good for hosted authorities; adds network dependency |
| WebAuthn / passkeys | Platform authenticator | Not an evidence signature format | Yes | N/A for evidence | Credential management | Strong operator approval factor, not an artifact signer |
| OIDC / SAML SSO | Identity provider session | N/A | Yes at login | N/A | Session/token revocation | Operator authentication and enrollment policy |
| SPIFFE / mTLS workload identity | Workload certificate | Depends on algorithm | No | Unchanged if public keys are recorded | Short-lived certificates | Service-to-service transport identity, not evidence |

## Findings

1. **Signature format is the hard constraint.** Current grants, leases,
   rotations, reviews, receipts, and bundles sign canonical bytes with Ed25519.
   A provider that only exposes ECDSA or RSA would require a schema,
   verifier, and bundle migration. Hardware adoption should require Ed25519
   support or an explicit versioned algorithm migration.
2. **SSO authenticates people, not artifacts.** An OIDC/SAML token can gate
   enrollment, rotation, delivery, or effect approval, but the event signature
   must still come from an authority-controlled key. Treating an SSO token as a
   signature would make offline verification depend on the identity provider.
3. **Hardware protects signing, not verification.** Public keys, event hashes,
   rotation records, and registry entries remain in bundles. Offline verifiers
   do not need the HSM or the SSO provider.
4. **Rotation and revocation already have a model.** Authority rotation events,
   rotation-window checks, worker enrollment/revocation events, and the registry
   report are the integration points for an external key handle. A provider
   must publish the new public key in the same rotation record.
5. **Multi-run sharing is a policy choice.** The current composition shares one
   authority key across isolated run roots. Hardware-backed deployments may
   choose one key per tenant or one shared HSM key; both fit the existing
   `with_authority_paths` boundary only after a signing port exists.
6. **Availability becomes a failure mode.** An unavailable HSM, KMS, or identity
   provider must fail closed. Approval and delivery cannot silently fall back to
   a software key.

## Recommendation

1. Keep software Ed25519 keys as the default for local and CI use.
2. Before hardware integration, introduce an `AuthoritySigner` port that
   exposes only `public_key_pem()` and `sign(payload)` plus key-handle metadata.
   Signing functions continue to consume canonical payloads.
3. Prioritize providers with native Ed25519: YubiHSM/PKCS#11 modules, a TPM
   path only if the platform supports Ed25519, or a cloud KMS with Ed25519.
   Otherwise require an explicit algorithm-version migration.
4. Use OIDC/SAML SSO only for operator identity and approval/enrollment policy.
   Map the authenticated principal to `ActorIdentity` and keep event signatures
   authority-owned.
5. Use WebAuthn/passkeys as an additional factor for high-impact actions
   (delivery, effect execution, authority rotation), not as an evidence signer.
6. Add the `AuthoritySigner` port and provider acceptance tests before shipping
   any hardware or SSO integration.

## Security limits

- No hardware attestation of the running host or the binary.
- No threshold signing or split-key custody.
- No protection against a compromised OS session that can call the signer.
- No encrypted remote-store backend in the current in-memory adapter.
- No tenant OS/network isolation; current isolation is filesystem and namespace
  separation.
- No key backup, disaster recovery, or HSM quorum policy.
- SSO adds an availability and token-replay surface; it does not remove the
  need for authority key custody.
- The current software-key hygiene check is a warning, not an enforcement gate.

## Validation evidence

| Area | Evidence | Result |
|---|---|---|
| Authority rotation and old-key windows | `authority_rotation_preserves_old_leases_and_rejects_reissue_after_rotation` | PASS |
| Trusted worker grants | `worker_grant_issuer_must_be_trusted`; `untrusted_authority_fails_worker_grant_verification` | PASS |
| Registry rotation and revocation | `worker_registry_reports_trust_anchors_and_revocation` | PASS |
| Multi-run shared anchor and isolation | `multi_run_authority_isolates_runs_and_shares_an_anchor` | PASS |
| Remote store isolation and tamper rejection | `remote_store_isolates_tenants_and_rejects_stale_commits`; `remote_store_rejects_tampered_state` | PASS |
| Software key permission hygiene | `doctor_warns_about_group_accessible_authority_key` | PASS |
| Full suite | `./tools/verify.sh` | exit 0 |

## Revisit triggers

- An approved Ed25519 HSM, TPM, or cloud KMS provider.
- An OIDC/SAML provider selected for operator authentication.
- A requirement for threshold signing or hardware attestation.
- An algorithm migration away from Ed25519.
