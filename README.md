# goodtime-spec

A native, event-sourced runtime for verifiable agent work.

`goodtime-spec` combines workflow orchestration and software assurance in one
Rust workspace. The `gts` runtime owns all run-state changes; `gts-verify`,
`gts-identity`, and `gts-worker` are small companion binaries for offline
verification, signing, and remote execution. A run is declared in Nexus;
workflow facts and evidence observations are appended to a hash-chained event
log. Delivery is derived from the current workspace tree, independent review,
and the run's assurance profile.

## Status

The runtime implements `Code`, `Docs`, `Research`, and `Operation` vertical slices:

- requirements, scenarios, nodes, gates, and tests;
- red evidence before implementation (`code`);
- built-in unittest/pytest/go/node/custom command construction with bounded execution;
- tree-bound test observations, external snapshots (`research` / `operation`), and federated signed bundle attestation;
- isolated `git worktree` sharding, conflict sync, and explicit reconciliation strategies for parallel workers;
- two-phase `Effect Proxy` (`effect prepare` -> hash-bound gate -> single-use `effect execute`);
- mutation report attestation, docs/research exemptions, and fragility-adaptive dual review;
- independent review reports with SHA-256 verification and `gts report --proof` causal reports;
- atomic storage, crash recovery, durable TTL grants in the CLI/broker, and optimistic concurrency;
- optional OpenCode V2 adapter with `host.worktree` / `host.sandbox` / `host.collector` negotiation;
- native agent skill (`skills/goodtime-spec/`) verified against the live `gts` CLI.

## Install

### One command (macOS arm64 / Linux x86_64)

```bash
curl -fsSL https://github.com/kar-kal/goodtime-spec/releases/latest/download/install.sh | sh
```

The installer places `gts`, `gts-verify`, `gts-identity`, and `gts-worker`
under `~/.local/bin`, installs the skill under `~/.agents/skills/goodtime-spec`,
and verifies the release with SHA-256 and Sigstore. If `cosign` is not already
installed, the installer provisions a pinned `cosign` build after verifying its
checksum; the first install therefore downloads one extra binary. It fails
closed if neither signature nor checksum verification is possible. Set `GTS_ALLOW_CHECKSUM_ONLY=1` only when a Sigstore check is not
available; this weakens the download guarantee.

Use `PREFIX` and `AGENTS_SKILLS_DIR` to install somewhere else.

### One command (Windows x86_64, PowerShell 5.1+)

```powershell
irm https://github.com/kar-kal/goodtime-spec/releases/latest/download/install.ps1 | iex
```

The PowerShell installer downloads the signed release zip, verifies SHA-256 and
Sigstore, and installs under `%LOCALAPPDATA%\gts`. The bootstrap script itself is
not Authenticode-signed; the downloaded release artifacts are verified before
use. Set `GTS_ALLOW_CHECKSUM_ONLY=1` for the checksum-only fallback.

### From source

```bash
cargo install --path crates/gts-cli
cargo install --path crates/gts-verify
cargo install --path crates/gts-identity
cargo install --path crates/gts-runtime
ln -sfn "$PWD/skills/goodtime-spec" ~/.agents/skills/goodtime-spec
```

The runtime binary is `gts`; `gts-verify` is the standalone, runtime-independent
verifier. It accepts current v3 directory and compressed bundles. `gts-identity`
creates Ed25519 principal keys and signs review claims; `gts review --attestation`
embeds a verified claim in the review event, and Strict profiles require one. See [skills/goodtime-spec/SKILL.md](skills/goodtime-spec/SKILL.md)
and [skills/goodtime-spec/references/commands.md](skills/goodtime-spec/references/commands.md)
for the full agent workflow and command reference.

## Use it

There are three supported entry points.

### 1. Agent skill (recommended)

Install the skill next to the binaries:

```bash
ln -sfn "$PWD/skills/goodtime-spec" ~/.agents/skills/goodtime-spec
```

An agent loads the skill and uses `gts` as the single source of truth:
declare, capture red evidence, produce, observe, review, check, and deliver.
The human audits the result with:

```bash
gts check
gts report --proof
gts-verify dist/bundle --root .
```

### 2. CLI

Use `gts init`, then follow the code or docs quickstart below. The first
end-to-end acceptance is:

```bash
sh tools/first_run.sh
```

It creates a temporary docs run, declares and delivers it, exports a bundle,
and verifies it with the standalone verifier.

### 3. OpenCode adapter

The release installer places the adapter at
`$PREFIX/share/goodtime-spec/opencode` (by default
`~/.local/share/goodtime-spec/opencode`) and registers it in the global OpenCode
config. The global registration omits `workspace`, so the adapter follows each
OpenCode session's project directory. It does not create or modify any OpenCode
agent.

Set `GTS_NO_OPENCODE=1` to skip registration. For a project-local config instead:

```bash
gts opencode install
```

This merges only the plugin into `opencode.jsonc`, preserves other settings, and
writes `opencode.jsonc.bak`. Use
[`adapters/opencode/README.md`](adapters/opencode/README.md) for manual setup. The adapter
exposes `tools.gts.*`; it does not own policy or evidence.

### Download a release

Prebuilt, Sigstore-signed archives are attached to GitHub Releases:

```bash
gh release download v0.1.7
sha256sum -c SHA256SUMS
cosign verify-blob --bundle <archive>.sigstore.json \
  --certificate-identity "https://github.com/kar-kal/goodtime-spec/.github/workflows/release.yml@refs/heads/main" \
  --certificate-oidc-issuer "https://token.actions.githubusercontent.com" \
  <archive>
```

The release workflow remains manual-upload-only; a maintainer creates the
GitHub Release after reviewing the signed artifacts.

## Quickstart: Code

Run these commands in a project directory:

```bash
gts init --name "group photos" --kind code
gts req add --text "System SHALL group photos by date" --priority P1 \
  --actor meta --actor-session meta-1
gts req clarify FR-001 --question "By what?" --answer "By date" \
  --actor meta --actor-session meta-1
gts scenario add --requirement FR-001 --given photos --when grouped --then "by date" \
  --actor meta --actor-session meta-1
gts node add --text "Implement grouping" --implements FR-001 --artifact app.py \
  --actor meta --actor-session meta-1

# Create tests/test_grouping.py first.
gts test add --text "grouping unit test" --node N-001 --scenario FR-001-S01 \
  --runner unittest --file tests/test_grouping.py \
  --actor meta --actor-session meta-1

gts red TEST-001 --actor review --actor-session review-1
gts start N-001 --actor object --actor-session object-1
gts produce N-001 --actor object --actor-session object-1

# Implement app.py, then observe the test.
gts observe TEST-001 --actor review --actor-session review-1

# Let the runtime execute the gate and record observed provenance.
gts semantic run \
  --argv '["python3","tools/mutation_gate.py","dist/mutation.json"]' \
  --report dist/mutation.json \
  --actor review --actor-session review-1

# Or attest a report produced elsewhere.
# gts semantic record --report dist/mutation.json \
#   --actor review --actor-session review-1

# If the report contains survivors, review each one.
gts semantic review SEM-001 --mutant "app.py:2:return" --as accepted \
  --reason "equivalent for unique dates" --reviewed-by review-1 \
  --actor review --actor-session review-1

# Write reviews/N-001.md with an independent PASS review.
gts review N-001 --verdict pass --report reviews/N-001.md \
  --actor review --actor-session review-1

gts delivery set --final-artifacts app.py --global-acceptance "FR-001 verified" \
  --actor meta --actor-session meta-1
gts check
gts deliver --actor operator --actor-session operator-1
```

## Quickstart: Docs

```bash
gts init --name "write guide" --kind docs
# Add and clarify FR-001, add a scenario and N-001, then write GUIDE.md.
gts start N-001 --actor object --actor-session object-1
gts produce N-001 --actor object --actor-session object-1
gts review N-001 --verdict pass --report reviews/N-001.md \
  --actor review --actor-session review-1
gts semantic exempt --frs FR-001 --reason "documentation-only" --owner docs-owner \
  --actor review --actor-session review-1
gts delivery set --final-artifacts GUIDE.md --global-acceptance "guide reviewed" \
  --actor meta --actor-session meta-1
gts check
gts deliver --actor operator --actor-session operator-1
```

## Execution policy

Custom runners and external tests are default-deny. Trusted meta/operator actors
can enable them per run:

```bash
gts policy set allow-custom-runner true \
  --actor meta --actor-session meta-1
gts policy set allow-external-tests true \
  --actor meta --actor-session meta-1
gts policy set require-test-file false \
  --actor meta --actor-session meta-1
```

Disabling a permission while existing bindings rely on it rejects the change
atomically.

## Test execution bounds

Each test declares a positive timeout in seconds; omitted values default to 600.
Set it when declaring a test:

```bash
gts test add --text "bounded integration test" --node N-001 \
  --verifies FR-001 --runner custom --file tests/integration.py \
  --custom-argv '["python3","-m","pytest","tests/integration.py"]' \
  --timeout 120 --actor meta --actor-session meta-1
```

A timeout terminates the runner process tree and commits no red or observation
evidence. Interactive cancellation is not yet part of the test execution API.

## Evidence scope

Projects can narrow or extend evidence scope without overriding safety paths:

```bash
gts scope set --include '*.py,*.json' --exclude 'vendor/**' \
  --reinclude 'dist/generated.py' \
  --actor meta --actor-session meta-1
```

`.git`, `.goodtime`, lock files, and `reviews/` are always excluded. Changing
the effective file set makes existing evidence stale.

## State and evidence

- `.goodtime/run.nexus` is the declaration graph.
- `.goodtime/events.ndjson` is the hash-chained fact log.
- `.goodtime/.txn.json` is the durable transaction journal.
- `.goodtime.lock` is an advisory workspace lock.
- Node status is derived from workflow events.
- Test status is derived from observations.
- Evidence becomes stale when included project content changes.
- Delivered runs can refresh observations, semantic evidence and review without
  reopening. Declaration changes require `gts reopen --reason ...`.

## Authority and lifecycle

Sensitive local commands auto-issue and consume a single-use capability in the
same process. Embedded adapters use the application API to request exact
challenges and pass `--capability` plus `--details`; explicit tokens are
process-local and are not shell credentials.

```bash
gts approve G-001 --approved-by operator-1 --actor operator --actor-session operator-1

gts session cancel object-1 --reason cancelled --actor meta --actor-session meta-1
gts session timeout object-1 --reason late --actor meta --actor-session meta-1

gts escalate N-001 --reason blocked --impact delay --options retry,descope \
  --actor meta --actor-session meta-1
gts escalation resolve ESC-001 --decision retry --actor operator --actor-session operator-1
gts plan revise --reason retry --summary "retry N-001" --actor meta --actor-session meta-1

gts cycle close --reason complete --actor operator --actor-session operator-1

# Start the next archived cycle in the same workspace.
# The CLI issues and consumes the exact renewal capability in one process.
gts cycle renew --name "next milestone" --kind code --profile standard \
  --actor operator --actor-session operator-1
```

Strict runs require two distinct passing principals. Each Strict review must
carry a signed attestation:

```bash
gts-identity keygen --private reviewer.pk8.pem --public reviewer.spki.pem
gts-identity sign-review --key reviewer.pk8.pem --claim claim.json --out review.json
gts review N-001 --verdict pass --report reviews/N-001.md --attestation review.json \
  --actor review --actor-session review-1
```

Strict execution also requires a signed work lease. Issue it as Meta or Operator,
then let the worker sign a use proof:

```bash
gts lease issue --node N-001 --worker worker@example --worker-session worker-1 \
  --worker-key worker.spki.pem --out lease.json \
  --actor meta --actor-session meta-1
gts-identity use-lease --key worker.pk8.pem --lease lease.json --out lease-use.json
gts start N-001 --lease lease.json --lease-use lease-use.json \
  --actor object --actor-session worker-1
```

Rotate the local authority key after a compromise or scheduled change:

```bash
gts lease rotate --actor meta --actor-session meta-1
```

The rotation event is signed by the previous key, old leases remain valid for
their issued time, and `gts-verify --authority-key <initial-key>` walks the
rotation chain when replaying a bundle.

Withdraw an unused or in-flight lease:

```bash
gts lease revoke --lease lease.json --reason "operator withdrew authorization" \
  --actor meta --actor-session meta-1
```

Keep lease and key files outside the evidence scope; writing them inside the
workspace changes the tree and invalidates the lease. The local authority key is
`.goodtime/authority.pk8.pem` and is never exported. `gts-verify --authority-key
authority.spki.pem` pins the lease issuer when replaying a bundle.

Use `--operation-id` for retryable mutations; identical replays return the
original events.

## Host plugins

The core remains usable without plugins. External platforms can attach through
the optional stdio broker:

```bash
gts plugin-host
```

Protocol: `goodtime-spec.host/v1`, newline-delimited JSON-RPC 2.0. Plugins
negotiate `host.sessions`, `host.notifications`, `host.approvals`,
`app.commands`, and opt-in `app.evidence`. The broker delegates all policy to the
Rust application core. The optional OpenCode reference adapter is documented in
[`adapters/opencode/README.md`](adapters/opencode/README.md); the full contract is
in [`docs/host-protocol.md`](docs/host-protocol.md).

## Independent proof bundles

```bash
gts export --output dist/proof
gts verify-bundle dist/proof --json

# Stream a deterministic gzip tar archive without a full temporary tree.
gts export --output dist/proof.tar.gz --compress
gts verify-bundle dist/proof.tar.gz --json

# Optional origin binding with externally managed PKCS#8 / SPKI PEM keys.
gts sign-bundle dist/proof --signing-key /secure/bundle-signing.pem
gts verify-bundle dist/proof --public-key /trusted/bundle-verifying.pem --json
```

Bundles contain declarations, event history, the in-scope workspace, content-
addressed evidence artifacts, and a manifest binding the tree digest, Merkle
root, event head, and projection version. Verification is offline and never
reads the live workspace. Archive inputs are auto-detected, streamed through
gzip, and verified in a single streaming pass after path, type, duplicate,
entry-count, and size validation—workspace files are hashed directly in stream
without extracting the workspace tree to disk. `manifest.json` must be the final
tar entry. Signing an archive extracts, signs, and atomically repacks it.

Signing writes a detached `bundle.sig.json` over the canonical manifest. The
private key must stay outside the bundle. A signed bundle fails verification
without an explicitly supplied trusted public key or if that key is recorded in
`.goodtime/revoked_keys.json`; unsigned bundles retain the existing
integrity-only verification behavior.

## Artifact retention

Retention planning is read-only:

```bash
gts artifact plan \
  --bundle dist/archived-proof \
  --public-key /trusted/archived-verifying.pem --json

# Same plan through the prune command; --apply is intentionally required.
gts artifact prune \
  --bundle dist/archived-proof \
  --public-key /trusted/archived-verifying.pem --json
```

Current-run references are always retained. Archived evidence becomes eligible
only when every referencing archived run has a supplied bundle that verifies
with the trusted public key, matches the archive's exact run/event bytes, and
covers all archived artifacts. Archive logs must validate and project to
`Delivered`, including valid post-delivery evidence refreshes. Shared references
remain retained while any current or non-eligible run still uses them. Unreferenced regular SHA-256 files are orphan candidates; symlinks
and non-regular entries are never followed.

Deletion is explicit and audited:

```bash
gts artifact prune \
  --bundle dist/archived-proof \
  --public-key /trusted/archived-verifying.pem \
  --apply --reason "archive verified and retention window ended" \
  --actor operator --actor-session operator-1 --json
```

Apply uses an exact single-use capability and an `ArtifactsPruned` event. Under
the workspace lock it revalidates references and archive digests, moves
candidates to unique trash, commits the event, and removes trash only after
commit. Pre-journal failures restore files; post-journal failures retain trash
for recovery. Restore or cleanup problems are reported rather than hidden.

## Diagnostics

```bash
gts report --json         # detailed evidence assessment; always exit 0
gts report --proof --json # causal proof chain (requirements, adaptive rigor, snapshots, bundles, effects)
gts next --json           # next actions from the same assessment; always exit 0
gts doctor --json         # structural diagnosis; gate failures are warnings
gts check --json          # gate authority; exit 1 when blocked
```

## Research, Operation, Worktree & Effect Proxy

```bash
# Research / Operation external snapshot attestation
gts init --name "staging migration" --kind operation --profile standard
gts snapshot N-001 --file preflight.json --summary "preflight + rollback" \
  --actor review --actor-session review-1

# Federated signed upstream bundle attestation
gts federate N-001 --bundle upstream.tar.gz --public-key upstream.spki.pem \
  --actor review --actor-session review-1

# Parallel worker worktree isolation, conflict sync & reconciliation
gts worktree allocate N-001 --session object-1 --actor meta --actor-session meta-1
gts worktree sync N-001 --session object-1 --actor meta --actor-session meta-1
gts worktree reconcile N-001 --session object-1 --strategy manual --actor meta --actor-session meta-1

# Two-phase Effect Proxy (prepare digest -> approve gate -> execute once)
gts effect prepare N-001 --argv '["sh","-c","true"]' --rollback "noop" \
  --actor object --actor-session object-1
gts effect execute EFF-001 --digest <SHA256> --gate G-001 \
  --actor operator --actor-session operator-1
```

## Exit codes

| Code | Meaning |
|---:|---|
| 0 | success |
| 1 | data, policy, or gate rejection |
| 2 | CLI usage error |
| 3 | environment or runner startup failure |

## Development

```bash
./tools/verify.sh
```

This validates decision contracts, formatting, Clippy with warnings denied, the
full Rust workspace suite, and the OpenCode adapter typecheck/unit suite.

For the opt-in real OpenCode process check (local mock provider, no external
model calls):

```bash
npm --prefix adapters/opencode run test:live
```

## Release candidates

Build a deterministic release candidate (Python 3.11+):

```bash
make release
# or
python3 tools/release.py --output dist/release
```

Each candidate contains the binary, README, licenses, a normalized tar.gz or
zip archive, `SHA256SUMS`, `release-manifest.json`, and a `sbom.json` validated
against the vendored CycloneDX 1.5 schema. The packager auto-creates an ignored
`.release-venv` with pinned `jsonschema` when needed. Use
`--bundle dist/proof.tar.gz --public-key verifying.pem` to include an existing
signed verification Bundle, and `--signing-key release-signing.pem` to attach
`release-manifest.sig.json`.

```bash
python3 tools/release.py --output dist/release \
  --bundle dist/proof.tar.gz --public-key verifying.pem \
  --signing-key /secure/release-signing.pem

gts verify-file dist/release/.../release-manifest.json \
  --signature release-manifest.sig.json \
  --public-key /trusted/release-verifying.pem
```

The release workflow is manual-only and uploads artifacts without creating a
release or publishing packages. Reproducible binary builds remain separate
hardening work. Source fields default to Git/rustc values; overrides require
`--allow-source-override` and are recorded in the manifest.

## Decision governance

Architecture choices are recorded as falsifiable ADRs under `docs/adr/`. Each
ADR includes alternatives, assumptions, validation evidence, revisit triggers,
and a rollback path. The current index is `docs/DECISION_REGISTER.md`; stage
gates are defined in `docs/ROADMAP.md`.

## License

MIT OR Apache-2.0.
