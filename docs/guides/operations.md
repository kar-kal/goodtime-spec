# Operations guide

- Status: current
- Date: 2026-12-02
- Related: `concepts/architecture.md`, `security/threat-model.md`, `roadmap.md`

## Prerequisites

- Rust 1.85 or newer, `cargo`, `rustfmt`, `clippy`.
- Python 3.11+ and Node 22+ for repository verification and adapters.
- A writable run root with a `.goodtime` state directory.

## Build and verify

```bash
./tools/verify.sh
cargo build --release -p goodtime-spec
```

`verify.sh` runs decision checks, release packaging tests, skill/adapter tests,
formatting, Clippy, and the full Rust suite.

## Hardening checks

```bash
./tools/fuzz.sh nexus 1000
./tools/fuzz.sh event_log 1000
./tools/fuzz.sh archive 1000
./tools/fuzz.sh bundle_manifest 1000
./tools/miri.sh
./tools/sanitize.sh
```

These checks are opt-in locally and run in the CI `hardening` job.
AddressSanitizer covers the complete workspace, including integration tests.
Miri covers 10 crates; `tools/hardening_scope.py` fails if any crate is
unclassified. The five Miri exclusions are documented in ADR-0118.

## Start a run

```bash
gts init --name "my run" --kind code --profile standard
gts req add --text "The system SHALL ..." --priority P1
gts req clarify FR-001 --question "How?" --answer "..."
gts scenario add --requirement FR-001 --given ... --when ... --then ...
gts node add --text "Implement ..." --implements FR-001 --artifact src/lib.rs
```

Use `gts next` for the next action and `gts status` for the workflow state.

## Daily workflow

```bash
gts check
gts report --proof
gts next
gts doctor
gts audit --output evidence/audit.json
```

- `check` is the gate; do not deliver with failures.
- `report --proof` summarizes requirements, tests, semantics, and effects.
- `doctor` reports key hygiene and artifact trash.
- `audit` exports a compact, reproducible event/actor/artifact view.

## Multi-run authority

```bash
gts authority create --authority-root /srv/authority --name "Run A" --kind code
gts authority list --authority-root /srv/authority
```

Each run root is isolated; the authority key is shared. Keep the base directory
owner-only and back it up as a unit.

## Checkpoints and external anchors

```bash
gts checkpoint create --output /srv/anchors/run-001/248.json
gts checkpoint verify /srv/anchors/run-001/248.json \
  --authority-key .goodtime/authority.spki.pem
gts-verify dist/proof.tar.gz --root . \
  --checkpoint /srv/anchors/run-001/248.json
```

Witness a checkpoint with independently held keys:

```bash
gts checkpoint witness --checkpoint /srv/anchors/run-001/248.json \
  --key witness-a.pk8.pem --principal witness-a --output witness-a.json
gts-verify dist/proof.tar.gz --root . \
  --checkpoint /srv/anchors/run-001/248.json \
  --witness witness-a.json --witness witness-b.json --witness-threshold 2
```

Write checkpoints outside the run workspace so they do not change the tree they
bind. Publish them to storage the authority cannot rewrite; an anchor only
helps if it is independent. Count only unique, valid witnesses.

## Evidence and delivery

```bash
gts observe TEST-001 --actor review --actor-session review-1
gts review N-001 --verdict pass --report reviews/N-001.md --actor review --actor-session review-1
gts deliver --actor operator --actor-session operator-1
gts export --output dist/proof
gts export --output dist/proof.tar.gz --compress
gts-verify dist/proof.tar.gz --root .
```

The verifier should be run from outside the run root and, for trusted checks,
with `--authority-key`. A signed bundle needs its public key outside the bundle.

## Docs-only rounds

Documentation-only changes still produce a signed delivery, but skip executable
semantic evidence:

```bash
python3 tools/refresh_run.py --docs-only \
  --review-key /secure/reviewer.pk8.pem \
  --witness-key /secure/witness-a.pk8.pem \
  --witness-key /secure/witness-b.pk8.pem \
  --reason "docs: tighten the operations guide" \
  --exempt-reason "docs-only round: executable evidence is unchanged"
```

The script reopens the run, records semantic exemptions, signs the review,
checks, delivers, exports directory and archive bundles, creates a checkpoint,
collects witnesses, and verifies both bundles from outside the run root. Use
`--ephemeral-keys` only for local dry runs; an independent review needs keys
held outside this repository. CI selects this docs-only path when every changed
path is documentation.

## Key rotation and revocation

```bash
gts lease rotate --actor meta --actor-session meta-1
```

Rotation records a new authority public key; leases issued before the rotation
remain valid for their recorded issue window.

## Backup and restore

- Back up the entire run root, including `.goodtime`, workspace, and the
  authority key pair. For multi-run authorities, back up the base directory.
- Keep private keys out of bundles and source control.
- Restore to a new path, run `gts check` and `gts doctor`, then verify an exported
  bundle with `gts-verify` before trusting it.
- Do not copy a stale `.goodtime/journal` over a live run.

## Incident response

1. Stop delivery.
2. Preserve the run root, journal, bundles, and logs.
3. Rotate the authority key if it may be compromised.
4. Re-export and verify evidence; do not edit the event log.
5. Record which threat-model assumption failed and add a regression test.

## Release process

1. Run `./tools/verify.sh` on the supported matrix.
   Dispatch the release workflow from `main` only; the workflow rejects tag
   refs because `install.sh` pins the `release.yml@refs/heads/main` identity.
2. Run `./tools/reproducible.sh` and record both hashes.
3. Build the candidate with `python3 tools/release.py --output dist/release`.
4. Sign and verify artifacts with Sigstore keyless cosign in CI.
5. Upload the resulting artifact manually after review.
6. Create a GitHub Release manually and attach the verified archives,
   `.sigstore.json` bundles, `SHA256SUMS`, `install.sh`, and `install.ps1`.
7. Run the release smoke test: extract the archive, run `install.sh` into a
   temporary prefix, and check `gts`, `gts-verify`, `gts-identity`, and the
   installed skill.

The release workflow is `workflow_dispatch` only, has `contents: read`, and
uploads workflow artifacts. It does not create tags, releases, or deployments;
the final GitHub Release is a deliberate manual step.

## One-line install

```bash
curl -fsSL https://github.com/kar-kal/goodtime-spec/releases/latest/download/install.sh | sh
```

The installer verifies the archive checksum, optionally verifies the Sigstore
bundle when `cosign` is available, installs the four binaries, and copies the
skill to `~/.agents/skills/goodtime-spec`.

## First-run acceptance

```bash
sh tools/first_run.sh
```

This creates a temporary docs run, delivers it, exports a bundle, and verifies
it with `gts-verify`. It runs inside `tools/verify.sh` and exercises the same
path a new user follows.

## Fault injection

```bash
GTS_STORE_IO_FAULT=fsync cargo test -p gts-store --test faults
```

Modes: `disk-full`, `read-only`, `fsync`, `rename`, `dir-sync`. Injected failures
must never be acknowledged as successful commits.

## Block-image and build evidence

```bash
./tools/powerloss_image.sh
python3 tools/cross_platform_hashes.py --output dist/hashes/macos.json
```

The image check crashes the store after the journal write, force-detaches an
APFS image, reattaches it, and accepts only the original state with zero events
or the committed state with one event; a journal residue or mixed state fails.
Neither check is a physical host power cut. CI collects one
hash artifact per platform, without claiming cross-platform binary equality.

## Known limitations

- True device power loss is not tested; process-crash and fsync-boundary faults
  are covered.
- Hardware-backed keys and SSO are evaluated but not implemented; software
  Ed25519 keys remain the default.
- Remote worker execution, the typed SDK, and tenant containers are not part of
  the current tree.
- Windows runtime tests run in CI; local macOS testing compiles the Windows
  target but does not execute it.

## Useful diagnostics

| Symptom | Command |
|---|---|
| Gate failure | `gts check` / `gts next` |
| Key or artifact warning | `gts doctor` |
| Audit snapshot | `gts audit --output <path>` |
| Bundle integrity | `gts-verify <bundle> --root <root>` |
| Dependency policy | `cargo deny check` |
