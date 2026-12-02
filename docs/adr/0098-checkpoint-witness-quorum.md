# ADR-0098: Checkpoint witness quorum

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

A signed checkpoint stored outside the authority detects a rewritten history
only if the anchor itself cannot be replaced. A single external file or a
single witness key is still a single point of failure. Without hardware, the
next strongest option is multiple independently held software keys signing the
same checkpoint.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Multiple Ed25519 checkpoint witnesses with a threshold | No hardware; independent organizations can co-sign; one stolen key is insufficient | Witness key custody and distribution are operational | Chosen |
| Single external checkpoint file | Simple | The anchor can be replaced with the authority key | Rejected as sufficient |
| Transparency log only | Public evidence | Service/network and privacy policy | Deferred |
| Threshold signing (FROST) | No single signer ever holds a full key | Larger protocol and verifier change | Deferred |

## Decision

1. Add `CheckpointWitnessClaim` and `CheckpointWitness` to `gts-identity`.
   A witness signs a canonical checkpoint SHA-256 plus principal, public key,
   and issue time.
2. Add `gts checkpoint witness --checkpoint ... --key ... --principal ...
   --output ...`.
3. Add `gts checkpoint verify --witness ... --witness-threshold N`.
4. Add verifier support:
   - `verify_with_witnesses`
   - `verify_trusted_with_witnesses`
   - `gts-verify --witness ... --witness-threshold N`
5. Count only witnesses with valid signatures, the expected checkpoint hash,
   and unique principals and public keys. Duplicate principals or keys do not
   increase the count.
6. Add `witness_ok` and `witness_count` to `BundleVerification`.
7. Store and distribute witness keys independently of the authority key and of
   each other.

## Assumptions

- A1: Witness keys are held by independent principals or hosts.
- A2: The verifier knows which witnesses and threshold are required for a run.
- A3: Witness files are delivered with the checkpoint or bundle.

## Consequences

- Positive: A single stolen authority key cannot satisfy a 2-of-3 witness
  quorum.
- Positive: Threshold policy is explicit in verification.
- Positive: No hardware or network service is required.
- Negative: Witness key custody is an operational responsibility.
- Negative: Duplicate witnesses are rejected rather than silently counted.
- Negative: This is software threshold signing, not FROST.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Witness signatures bind a canonical checkpoint hash | Identity unit test | `checkpoint_binds_authority_and_history` | PASS |
| V-2 | A threshold accepts enough unique witnesses | Verifier integration test | `witness_quorum_requires_unique_valid_signers` | PASS |
| V-3 | Too few, duplicate, or wrong-checkpoint witnesses fail | Verifier integration test | same test | PASS |
| V-4 | CLI witness creation and threshold verification work | CLI integration test | `checkpoint_create_and_verify_bind_the_event_head` | PASS |
| V-5 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- FROST or another threshold signature scheme.
- Transparency-log witness discovery.
- Witness rotation/removal policy.
- Hardware-backed witness keys.

## Rollback

Remove witness types, commands, verifier methods, and the witness fields.
Checkpoint files and bundles remain compatible.
