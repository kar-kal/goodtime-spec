# ADR-0102: Sigstore keyless release verification

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

Release packages already have deterministic archives, manifests, SHA256SUMS,
and SBOMs, but no identity-bound signature. A long-lived software signing key
would add custody risk. Sigstore keyless signing uses GitHub OIDC and a
transparency log, avoiding a persistent release key.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Sigstore keyless sign/verify in CI | Identity-bound signature without a long-lived key | Requires OIDC, Fulcio/Rekor network access, cosign | Chosen |
| Long-lived PEM release key | Offline simple | Key custody and rotation burden | Deferred |
| No release signature | No new dependency | Artifact provenance is only SHA-256 | Rejected |
| Hardware release key | Strong custody | Hardware and signing ceremony | Deferred |

## Decision

1. Add `tools/sigstore_release.py` with:
   - `sign --dir <release-dir>`: `cosign sign-blob --yes --bundle`;
   - `verify --dir <release-dir> --identity <id> --issuer <issuer>`:
     `cosign verify-blob --bundle`.
2. Sign every `.tar.gz` and `.zip` artifact, writing
   `<artifact>.sigstore.json`.
3. The release workflow adds `id-token: write`, installs cosign, signs, and
   verifies with the workflow identity before upload.
4. Keep manual upload only: no release publication, push, or deployment.
5. Use a fake cosign executable in local tests to verify command construction,
   missing-bundle failure, and verification failure propagation. Real keyless
   signing runs only in GitHub Actions.

## Assumptions

- A1: GitHub Actions provides an OIDC identity and network access to Sigstore.
- A2: The release workflow path and ref are the expected certificate identity.
- A3: Uploaded bundles travel with their artifacts.

## Consequences

- Positive: Release artifacts have an OIDC-bound signature and transparency log.
- Positive: No long-lived release signing key.
- Positive: Verification fails if a signature bundle is missing or invalid.
- Negative: Local tests cannot exercise real Fulcio/Rekor.
- Negative: CI availability and network are required for signing.
- Negative: The workflow gains `id-token: write`, scoped to the release job.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Signing and verification commands are constructed correctly | Python test with fake cosign | `test_sign_and_verify_construct_keyless_commands` | PASS |
| V-2 | Missing bundles and verification failures fail closed | Python tests | `test_missing_bundle_fails_closed`; `test_verify_failure_propagates` | PASS |
| V-3 | Release workflow signs and verifies before upload | Workflow test | `test_workflow_is_manual_verify_then_package_upload_only` | PASS |
| V-4 | Release packaging remains manual-upload-only | Workflow policy test | forbidden publish/push/deploy checks | PASS |

## Revisit triggers

- Real keyless signing evidence from a release run.
- Cosign bundle format changes.
- A private Sigstore deployment.
- Hardware or threshold release signing.

## Rollback

Remove the script, workflow steps, and tests. Release artifacts remain
deterministic and SHA-256 checked.
