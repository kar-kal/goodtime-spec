# ADR-0055: Authority key rotation with historical verification

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

Work leases embed the issuer's public key and the application compared that key
to a single local authority key. Rotating the authority key therefore
invalidated every outstanding lease and made old bundles unverifiable with a
single `--authority-key` pin. The execution plane needed a signed rotation chain
so old leases remain verifiable at the time they were issued, while new work uses
the current key.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Sign a rotation chain from the previous authority key and record it as an event | Preserves old leases and bundles; portable trust from an initial key; auditable | Adds rotation event, key-file replacement, and history-aware checks | Chosen |
| Replace the authority key without history | Simple | Invalidates in-flight leases and old bundles | Rejected |
| Keep every old authority private key | Old leases remain usable | Extends the compromise window and key custody burden | Rejected |
| Use a remote authority service | Central rotation | Out of scope; network dependency | Deferred |

## Decision

1. Add `AuthorityRotation` to `gts-identity`: run id, previous and next public
   keys, rotation time, and a detached signature by the previous key.
2. Add `EventBody::AuthorityKeyRotated { rotation }`.
3. `App::rotate_authority_key` is restricted to Meta or Operator. It:
   - loads the existing authority key;
   - verifies the current key matches the recorded rotation chain;
   - signs the next key with the previous key;
   - writes the new key files with atomic replacement;
   - appends the rotation event, restoring the old key files if the append fails.
4. Lease issuance uses the current key and fails closed if the key file does not
   match the last recorded rotation.
5. Lease start, produce, and revocation accept current or historical issuers.
   An old issuer is valid only when the lease's `issued_at` is not after the
   rotation that replaced it.
6. `gts lease rotate` and the broker's `lease.rotate` expose the app path.
7. `gts-verify` verifies every rotation proof and chain. With
   `--authority-key <initial>`, it walks the chain from that trusted key,
   accepts leases issued by keys in the chain at the correct time, and sets
   `authority_ok`. An invalid chain or out-of-history lease fails the bundle.
8. Rotation does not delete old public keys from history; old private keys are
   replaced and not retained.

## Assumptions

- A1: The initial authority public key is distributed out of band and is the
  trust anchor for offline verification.
- A2: Clock values in leases and rotations are RFC3339 UTC and monotonic enough
  for second-resolution authority intervals.
- A3: Local key-file replacement is atomic per file; the event log and key files
  are not one transaction, so a failed append triggers best-effort restoration.

## Consequences

- Positive: Authority rotation preserves in-flight leases and old bundles.
- Positive: A verifier can follow a signed chain from one initial key.
- Positive: New issuance can no longer silently use a stale key file.
- Negative: Rotation and key-file replacement are not a single atomic
  transaction; a crash between operations fails closed but may need recovery.
- Negative: A compromised old private key can still forge backdated leases until
  its leases are revoked or trust anchors are changed.
- Negative: Remote authority distribution and rotation broadcast remain open.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Rotation signatures bind previous, next, run, and time | Unit test | `authority_rotation_chains_previous_and_next_keys` | PASS |
| V-2 | Old leases remain valid after rotation | Kernel integration test | `authority_rotation_preserves_old_leases_and_rejects_reissue_after_rotation` | PASS |
| V-3 | Reissuing with the old key after rotation is rejected | Kernel integration test | `authority_rotation_preserves_old_leases_and_rejects_reissue_after_rotation` | PASS |
| V-4 | The CLI rotates and still revokes an old lease | CLI integration test | `cli_issues_a_lease_and_starts_strict_work_with_it` | PASS |
| V-5 | The broker forwards rotation | Broker test | `strict_broker_start_requires_a_signed_work_lease` | PASS |
| V-6 | A bundle verifies from the initial trusted key and rejects the new key alone | Standalone verifier test | `authority_rotation_verifies_from_the_initial_trusted_key` | PASS |
| V-7 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Remote key distribution, KMS, or hardware-backed authority keys.
- Rotation revocation or emergency key compromise handling.
- Crash-consistent rotation journal or versioned key storage.
- Multiple concurrent authority issuers.

## Rollback

Remove `AuthorityRotation`, `AuthorityKeyRotated`, the rotate commands, and the
history-aware checks. Delete the new key files. Old bundles containing rotation
events would need re-export from a run without rotations.
