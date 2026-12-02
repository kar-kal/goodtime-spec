# Operations guide

- Status: current
- Date: 2026-12-02
- Related: `docs/architecture.md`, `docs/threat-model.md`, `docs/ROADMAP.md`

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
- `doctor` reports key hygiene, artifact trash, and worker health.
- `audit` exports a compact, reproducible event/actor/artifact view.

## Workers

```bash
gts worker enroll --principal worker@example --worker-key worker.spki.pem --out grant.json --actor meta --actor-session meta-1
gts workers
gts worker revoke --grant grant.json --reason compromised --actor meta --actor-session meta-1
```

Remote execution:

```bash
gts --worker-command gts-worker \
    --worker-journal evidence/journal \
    --worker-pool-size 4 \
    --worker-authority-key authority.pk8.pem \
    --worker-public-key worker.spki.pem \
    observe TEST-001 --actor review --actor-session review-1
```

`gts journal --dir evidence/journal` reports responses, started markers,
expired tombstones, limits, and temporary files.

## Networked control channel

Use the API in an authority service:

```rust
let server = ControlServer::bind("127.0.0.1:7447", secret)?;
server.push(active_grants)?;
```

Runner side:

```rust
let (runner, _client) = NetworkControlClient::attach_tls(
    runner, server.addr(), "runner-a", secret,
    TlsClientOptions { ca_pem, client_cert_pem, client_key_pem, server_name })?;
```

HMAC authenticates the handshake inside TLS, versions are ACKed, and a lost
connection cancels in-flight requests until reconnect. The server uses
`ControlServer::bind_tls` with its certificate, key, and optional client CA;
supplying a client CA enables mutual TLS. Certificates and the HMAC secret are
distributed out of band. Plaintext `attach`/`bind` remain available only for
explicit trusted-network deployments. Keep `_client` alive for the lifetime of
the runner.

## Multi-run authority

```bash
gts authority create --authority-root /srv/authority --name "Tenant A" --kind code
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

## Key rotation and revocation

```bash
gts lease rotate --actor meta --actor-session meta-1
gts worker revoke --grant grant.json --reason rotation --actor meta --actor-session meta-1
```

Rotation records a new authority public key; old leases/grants remain valid only
for their recorded issue window. Re-enroll workers after a rotation if their
runner pins the current authority key. The registry (`gts workers`) shows active
and revoked grants.

## Tenant containers

```bash
cargo build --release -p goodtime-spec
./deploy/tenant/check.sh
# macOS native container alternative
./deploy/tenant/check_apple.sh
```

Each tenant gets its own data directory, internal Docker network, read-only
root filesystem, dropped capabilities, and non-root UID. `check.sh` verifies
that tenant A cannot see tenant B's mount or DNS name. The check runs in CI;
local macOS without Docker can run the native `container` variant; CI still
uses Docker Compose.

## Remote artifacts and GC

```rust
let artifacts = RemoteArtifacts::new(Arc::new(backend), "tenant-a")?;
let app = App::open(root).with_artifacts(Arc::new(artifacts));
```

Artifact GC keeps its dry-run and capability gate. After the `ArtifactsPruned`
event commits, the kernel calls `ArtifactPort::delete` for every pruned hash.
Local artifacts delete idempotently; `RemoteArtifacts` deletes through
`RemoteArtifactBackend`. A failed delete is reported in
`ArtifactGcReport::cleanup_warning` rather than silently succeeding.

## Backup and restore

- Back up the entire run root, including `.goodtime`, workspace, and the
  authority key pair. For multi-run authorities, back up the base directory.
- Keep private keys out of bundles and source control.
- Restore to a new path, run `gts check` and `gts doctor`, then verify an exported
  bundle with `gts-verify` before trusting it.
- Do not copy a stale `.goodtime/journal` over a live run.

## Incident response

1. Stop delivery and remote workers.
2. Preserve the run root, journal, bundles, and logs.
3. Revoke affected worker grants and rotate the authority key.
4. Re-export and verify evidence; do not edit the event log.
5. Record which threat-model assumption failed and add a regression test.

## Release process

1. Run `./tools/verify.sh` on the supported matrix.
2. Run `./tools/reproducible.sh` and record both hashes.
3. Build the candidate with `python3 tools/release.py --output dist/release`.
4. Sign and verify artifacts with Sigstore keyless cosign in CI.
5. Upload the resulting artifact manually after review.

The release workflow is `workflow_dispatch` only, has `contents: read`, and
uploads artifacts only. It does not publish releases, push tags, or deploy.

## Fault injection

```bash
GTS_STORE_IO_FAULT=fsync cargo test -p gts-store --test faults
GTS_JOURNAL_IO_FAULT=disk-full cargo test -p gts-runtime --test worker
```

Modes: `disk-full`, `read-only`, `fsync`, `rename`, `dir-sync`. Injected failures
must never be acknowledged as successful commits.

## Block-image and build evidence

```bash
./tools/powerloss_image.sh
./tools/linux_vm_powerloss.sh
python3 tools/cross_platform_hashes.py --output dist/hashes/macos.json
```

The image check crashes the store after the journal write, force-detaches an
APFS image, reattaches it, and accepts only the original state with zero events
or the committed state with one event; a journal residue or mixed state fails.
The Linux variant loop-mounts a host-formatted ext4 image inside Apple's
native container VM, crashes after the journal write, kills the VM without
unmounting, and reattaches the image in a fresh VM. It accepts only the original
or committed state. Neither check is a physical host power cut. CI collects one
hash artifact per platform, without claiming cross-platform binary equality.

## Known limitations

- True device power loss is not tested; process-crash and fsync-boundary faults
  are covered.
- Hardware-backed keys and SSO are evaluated but not implemented; software
  Ed25519 keys remain the default.
- Remote store adapter ships with an in-memory and PostgreSQL backend;
  `RemoteArtifacts` supports tenant-scoped physical deletion, but a production
  object-store backend and CLI wiring remain future work.
- Non-local SDK transport authentication is not implemented.
- Windows runtime tests run in CI; local macOS testing compiles the Windows
  target but does not execute it.

## Useful diagnostics

| Symptom | Command |
|---|---|
| Gate failure | `gts check` / `gts next` |
| Key or artifact warning | `gts doctor` |
| Worker pool/control state | `gts doctor` with remote worker flags |
| Journal growth or replay refusal | `gts journal --dir <path>` |
| Audit snapshot | `gts audit --output <path>` |
| Registry/revocation | `gts workers` |
| Bundle integrity | `gts-verify <bundle> --root <root>` |
| Dependency policy | `cargo deny check` |
