# ADR-0112: Distribution, first-run acceptance, and live adapter CI

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

The repository is public, but users had three friction points:

- release archives existed only as expiring GitHub Actions artifacts;
- there was no single command proving the product path from declaration to
  independent verification;
- the OpenCode adapter's real-process test was opt-in and skipped in CI.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Manual GitHub Release plus a first-run script and a live adapter CI job | Stable download, executable onboarding, no automatic publication | A maintainer still creates the release | Chosen |
| Automatic release publication | Fully automated distribution | Violates the manual-upload-only policy | Rejected |
| Source-only install and keep the live test skipped | No release work | Poor first-run experience and an unexecuted integration path | Rejected |
| Publish to crates.io | Standard Rust distribution | A larger public release decision | Deferred |

## Decision

1. Add `tools/first_run.sh`: a temporary docs run that declares, produces,
   reviews, delivers, exports, and verifies a bundle.
2. Run the first-run script from `tools/verify.sh`.
3. Add an `opencode-live` CI job that installs OpenCode CLI 2.4.2 and runs
   `npm --prefix adapters/opencode run test:live` against a local mock provider.
4. Package `gts`, `gts-verify`, `gts-identity`, `gts-worker`, the skill, the
   OpenCode adapter, and `install.sh` / `install.ps1` into every release
   archive.
5. Add a local installer and a bootstrap `install.sh` for the one-line
   `releases/latest/download/install.sh` flow.
6. Document the three user entry points: agent skill, CLI, and OpenCode
   adapter.
7. Create a GitHub Release manually after CI and attach the signed archives,
   `.sigstore.json` bundles, installers, and `SHA256SUMS`. The release workflow
   does not create tags or publish releases.

## Assumptions

- A1: A maintainer can create a GitHub Release after reviewing the run.
- A2: OpenCode CLI 2.4.2 is installable from npm in CI.
- A3: The live adapter test uses only loopback and a local mock provider.

## Consequences

- Positive: A new user can download a signed archive or run one acceptance
  command.
- Positive: The adapter's real-process path is exercised in CI.
- Positive: The product path is tested on every verify run.
- Negative: GitHub Release creation remains manual.
- Negative: The live CI job adds an npm/OpenCode dependency.
- Negative: The release artifacts are platform-specific and not bit-identical.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The product path runs end to end | `sh tools/first_run.sh` | `first run: ok`; bundle verifies | PASS |
| V-2 | The live adapter test executes without a skip | `GTS_LIVE_OPENCODE=1 npm --prefix adapters/opencode run test:live` | 1 passed, 0 skipped | PASS |
| V-3 | CI runs the live adapter | `opencode-live` job | workflow inspection | PASS |
| V-4 | A release archive installs all tools and the skill | release smoke test | install into a temp prefix; four binaries and skill files present | PASS |
| V-5 | The workspace still passes | `./tools/verify.sh` | exit 0 | PASS |

## Revisit triggers

- OpenCode CLI version drift or a different package channel.
- Automatic release publication is approved.
- crates.io distribution is approved.
- The first-run path needs a code or research variant.

## Rollback

Remove the first-run script and CI job, and stop attaching releases manually.
The core runtime and bundle formats are unchanged.
