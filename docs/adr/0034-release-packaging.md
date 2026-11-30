# ADR-0034: Deterministic release candidates with checksums and SBOM

- Status: accepted
- Date: 2026-11-30
- Validation: PASS

## Context

The workspace can build and verify a release binary, but it has no reproducible
packaging step, checksum manifest, dependency inventory, or release-candidate
workflow. Publishing binaries without those artifacts would make provenance and
integrity difficult to audit.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Python deterministic packager plus CI artifact upload | Cross-platform, testable, no publish side effects | Python packaging logic | Chosen |
| Shell-only packaging | Simple on Unix | Weak Windows parity and testing | Rejected |
| Publish directly from CI | Fast distribution | High-impact release without separate approval | Rejected |
| Container-only distribution | Portable runtime | Large artifacts and platform coupling | Rejected |
| Manual release directory | Minimal code | Error-prone and unauditable | Rejected |

## Decision

Add `tools/release.py` to build or accept a `gts` binary and produce a release
candidate under `dist/release/<version>/<target>/`:

- normalized `gts` binary, README, and license files;
- deterministic `tar.gz` or `zip` archive;
- `SHA256SUMS` for every packaged file and the archive;
- `release-manifest.json` binding version, commit, tree, target, Rust version,
  source date epoch, file hashes, archive hash, and SBOM hash;
- a CycloneDX-shaped SBOM derived from locked Cargo and npm metadata;
- optional inclusion of an existing signed verification Bundle and its public
  key, binding source evidence to the release candidate.

Archive metadata is normalized and `SOURCE_DATE_EPOCH` controls timestamps.
The script never publishes, uploads, signs with a discovered key, or modifies
source files.

Add a manual-only `.github/workflows/release.yml` that runs verification and the
packager on Linux, macOS, and Windows, then uploads artifacts. It has no release,
package-registry, or deployment step.

## Assumptions

- A1: Python 3 is available on all release runners.
- A2: Cargo and npm lockfiles are authoritative dependency inputs.
- A3: Checksums prove artifact integrity, not trustworthy origin without a signed Bundle.
- A4: Binary reproducibility is not claimed until independently measured.

## Consequences

- Positive: inspectable release candidates with integrity and dependency evidence.
- Positive: Windows packaging is exercised without a local Windows machine.
- Negative: release signing and publication remain explicit later steps.
- Risk: SBOM completeness depends on lockfile metadata and package-manager behavior.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Packaging is deterministic for fixed inputs | Python test | release tests | PASS |
| V-2 | Manifest and SHA256SUMS match exact bytes | Python test | release tests | PASS |
| V-3 | SBOM includes locked Rust and npm components | Python test | release tests | PASS |
| V-4 | Tar and zip metadata are normalized | Python tests | release tests | PASS |
| V-5 | Optional signed Bundle is copied and hash-bound | Python test | release tests | PASS |
| V-6 | CI workflow is manual and upload-only | Workflow review | release workflow | PASS |
| V-7 | Full workspace and release smoke remain green | Full verification | `./tools/verify.sh` | PASS |
| V-8 | SBOM validates against CycloneDX 1.5 | Python test | official vendored schema | PASS |
| V-9 | Source fields default to Git/rustc and commit epoch | Python tests | release tests | PASS |
| V-10 | Packaging publishes via staging and cleans failures | Code review/verify | release.py | PASS |
| V-11 | Workflow matrix binds runs-on | Workflow test | release workflow test | PASS |
| V-12 | Release manifest can be detached-signed | Signed RC smoke | final RC | PASS |

## Revisit triggers

- Reproducible binary builds become required.
- Registry publication or code signing is introduced.
- SBOM policy requires a formal CycloneDX library or signed attestation.

## Rollback

Remove the release script/workflow and ignore `dist/release`. Keep ordinary
`cargo build --release`; do not claim packaged release provenance.
