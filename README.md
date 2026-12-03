# goodtime-spec

A native, event-sourced runtime for verifiable agent work.

`goodtime-spec` combines workflow orchestration and software assurance in one
Rust workspace. A run is declared in Nexus; workflow facts and evidence
observations go to a hash-chained event log. Delivery is derived from the
workspace tree, independent review, gates, and the run's assurance profile.

The `gts` runtime owns all run-state changes. `gts-verify`, `gts-identity`, and
`gts-worker` are companion binaries for offline verification, signing, and
remote execution.

## What it guarantees

- **Declarative workflow**: requirements, scenarios, nodes, tests, gates, and delivery in `run.nexus`.
- **Event-sourced facts**: every workflow mutation is an append-only hash-chained event.
- **Tree-bound evidence**: observations and reviews are tied to a workspace tree digest and become stale when code changes.
- **Independent review**: object/review separation, strict quorum, signed attestations, and adaptive rigor.
- **Verifiable delivery**: delivery is derived from workflow, assurance, review, gates, and artifacts.
- **Offline bundles**: directory or compressed bundles verify without the runtime or live workspace.
- **Optional platform integration**: a thin OpenCode adapter exposes `tools.gts.*`; policy stays in Rust.

## Install

### macOS arm64 / Linux x86_64

```bash
curl -fsSL https://github.com/kar-kal/goodtime-spec/releases/latest/download/install.sh | sh
```

The installer:

- installs `gts`, `gts-verify`, `gts-identity`, and `gts-worker` under `~/.local/bin`;
- installs the skill under `~/.agents/skills/goodtime-spec`;
- installs the OpenCode adapter under `~/.local/share/goodtime-spec/opencode`;
- registers the plugin in the global OpenCode config without creating agents;
- verifies SHA-256 and Sigstore, provisioning a pinned `cosign` if needed.

Set `GTS_NO_OPENCODE=1` to skip plugin registration. Use `PREFIX` and
`AGENTS_SKILLS_DIR` to install elsewhere.

### Windows x86_64 (PowerShell 5.1+)

```powershell
irm https://github.com/kar-kal/goodtime-spec/releases/latest/download/install.ps1 | iex
```

Same install layout under `%LOCALAPPDATA%\gts`, with SHA-256 and Sigstore
verification. The bootstrap script itself is not Authenticode-signed;
downloaded artifacts are verified before use. Set `GTS_NO_OPENCODE=1` to skip
plugin registration.

### From source

```bash
cargo install --path crates/gts-cli
cargo install --path crates/gts-verify
cargo install --path crates/gts-identity
cargo install --path crates/gts-runtime
ln -sfn "$PWD/skills/goodtime-spec" ~/.agents/skills/goodtime-spec
```

To register the source adapter globally:

```bash
gts opencode install --global \
  --adapter "$PWD/adapters/opencode" \
  --binary "$(command -v gts)"
```

## Entry points

### Agent skill (recommended)

The skill uses `gts` as the single source of truth: declare, capture red
evidence, produce, observe, review, check, deliver. See
[`skills/goodtime-spec/SKILL.md`](skills/goodtime-spec/SKILL.md).

### CLI

```bash
gts init --name "example" --kind code
gts --help
```

Run the end-to-end acceptance in a temporary workspace:

```bash
sh tools/first_run.sh
```

### OpenCode adapter

The adapter exposes `tools.gts.*` through Code Mode and delegates all policy
to the Rust broker. Global registration omits `workspace`, so it follows each
session directory.

For a project-local config instead:

```bash
gts opencode install
```

This preserves unrelated settings and writes `opencode.jsonc.bak` when the config already exists. See
[`adapters/opencode/README.md`](adapters/opencode/README.md).

## Verify a run

```bash
gts check
gts report --proof
gts export --output dist/proof
gts-verify dist/proof --root .
```

`gts check` is the gate. `gts report --proof` shows the causal evidence chain.
`gts-verify` is standalone and read-only.

## Documentation

| Document | Contents |
|---|---|
| [`docs/architecture.md`](docs/architecture.md) | layers, crates, transaction boundary, truth model |
| [`docs/usage.md`](docs/usage.md) | policy, timeouts, evidence scope, state layout, diagnostics |
| [`docs/evidence.md`](docs/evidence.md) | observations, freshness, semantic evidence, review |
| [`docs/lifecycle.md`](docs/lifecycle.md) | capabilities, sessions, escalation, cycle renewal |
| [`docs/host-protocol.md`](docs/host-protocol.md) | plugin host framing, capabilities, hooks |
| [`docs/proof.md`](docs/proof.md) | artifacts, Merkle trees, bundles, signatures |
| [`docs/OPERATIONS.md`](docs/OPERATIONS.md) | build, workers, backup, release process |
| [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) | assets, threats, residual risks |
| [`docs/adr/`](docs/adr/) | decision records and validation evidence |
| [`docs/ROADMAP.md`](docs/ROADMAP.md) | stage gates |

Full command reference:
[`skills/goodtime-spec/references/commands.md`](skills/goodtime-spec/references/commands.md).

## Development

```bash
./tools/verify.sh
npm --prefix adapters/opencode run test:live
```

`verify.sh` runs formatting, Clippy, Rust tests, release tests, install smoke,
and adapter tests. The live test starts a private OpenCode process with a local
mock provider.

## Release

```bash
make release
```

Builds four binaries, the skill, the OpenCode adapter, both installers, SBOM,
manifest, and checksums. The GitHub release workflow is manual and signed with
Sigstore; see [`docs/OPERATIONS.md`](docs/OPERATIONS.md).

Reproducibility currently covers the `gts` binary via `tools/reproducible.sh`,
not the full archive.

## License

MIT OR Apache-2.0.
