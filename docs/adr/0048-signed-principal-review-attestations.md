# ADR-0048: Signed principal review attestations

- Status: accepted
- Date: 2026-12-01
- Validation: PASS
- Follow-up: ADR-0049 integrates attestations into Review events and Strict quorum.

## Context

Review independence is currently expressed as an actor role and a session string.
That is enough for local workflow enforcement but not for cross-agent or
cross-trust-domain verification: a producer can claim another session name, and
a bundle reader cannot distinguish a real reviewer from a label. The identity
plane needs a cryptographic principal and a portable attestation before review
quorum can be made meaningful outside one machine.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add Ed25519 principal keys and signed review claims as a standalone crate and CLI | Small trusted base; self-contained attestations; reusable by the future worker/broker path | Does not yet enforce signed reviews in workflow events | Chosen |
| Change Review events immediately to require signatures | Strongest enforcement | Forces a schema change and breaks all existing local review flows in one step | Deferred to the integration slice |
| Use platform session IDs or JWTs as identity | Less local key handling | Platform-specific and not portable across bundles | Rejected |

## Decision

1. Add `gts-identity` with Ed25519 PKCS#8/SPKI key generation, review claim
   signing, and strict signature verification.
2. A review attestation contains the principal, node, round, verdict, report
   hash, tree hash, issue time, embedded SPKI public key, and detached signature
   over canonical JSON.
3. Add a `gts-identity` CLI:
   - `keygen --private ... --public ...`
   - `sign-review --key ... --claim ... [--out ...]`
   - `verify-review <attestation> [--json]`
4. Private keys are written owner-only on Unix; key material debug output is
   redacted.
5. Do not yet add attestations to `EventBody::Review` or require them for
   Strict; that is the next integration slice, where the event field will be
   optional and hash-compatible for existing v3 events.

## Assumptions

- A1: Ed25519 is sufficient for principal and review attestations in the local
  and federated trust models.
- A2: A principal may be a human, an agent, or a service; the key is the
  accountability anchor.
- A3: Trust in a principal requires an out-of-band allowlist, delegation, or
  transparency log; a self-embedded public key proves integrity, not authority.

## Consequences

- Positive: review claims become portable and tamper-evident.
- Positive: future Strict quorum can count principals rather than session
  strings.
- Negative: key distribution, rotation, and revocation remain external to this
  slice.
- Negative: the workflow does not yet consume attestations, so review
  independence is still session-based until integration.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Key generation produces PKCS#8 and SPKI PEM files | CLI integration test | `keygen_sign_and_verify_roundtrip` | PASS |
| V-2 | Signed review claims verify and tampering fails | Unit test | `signed_review_verifies_and_tampering_fails` | PASS |
| V-3 | Private key files are owner-only on Unix | CLI integration test | `private_key_file_is_owner_only_on_unix` | PASS |
| V-4 | Key material debug output is redacted | Unit test | `debug_does_not_expose_private_key` | PASS |
| V-5 | The workspace still builds with the new identity crate | Full verification | `cargo clippy --workspace`; `cargo test -p gts-identity` | PASS |

## Revisit triggers

- Review events are integrated with attestations.
- Reviewer identity requires platform/SSO or hardware-backed keys.
- Key rotation, revocation, or a transparency log is introduced.

## Rollback

Remove `gts-identity`, its CLI, and the workspace member; no workflow state or
schema depends on it yet.
