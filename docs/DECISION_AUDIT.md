# Decision audit — 2026-11-30

## Scope

This audit covers the decisions that shaped the initial native runtime. It
separates what is proven now from what is merely intended.

## Verified now

| Decision | Evidence | Result |
|---|---|---|
| Native runtime | No external workflow CLI dependency; architecture boundary test | PASS |
| Nexus + event log | Deterministic roundtrip; tamper detection; recovery | PASS |
| Code + Docs first | Both vertical slices execute end to end | PASS |
| Rust foundation | fmt, Clippy, tests and release build | PASS |
| Dual projections | stale evidence blocks delivery; refresh preserves delivered history | PASS |
| Tree freshness | content change invalidates observations and semantic evidence | PASS |
| Atomic optimistic store | journal roll-forward and stale-writer rejection | PASS |
| Default evidence scope | review and dist artifacts do not invalidate code evidence | PASS |
| Semantic survivor review | accepted/equivalent pass; test_gap/unknown/no_tests stay red; stale and unknown reviews reject | PASS |
| Observed semantic execution | exact argv/exit/output receipt; nonzero, timeout, tree change and declaration change record nothing | PASS |
| Execution policy | custom/external default deny; trusted policy changes; conflicting downgrade rejects atomically | PASS |
| Evidence scope | include/exclude/reinclude work; safety paths cannot be restored; effective-set change stales evidence | PASS |
| Diagnostics | report/next/doctor share one assessment; next cannot recommend invalid delivery; doctor separates structure from gates | PASS |
| Schema migration | current-only reads; dry-run/backup; event rows preserved; unknown schemas rejected | PASS |
| Capabilities | single-use, exact actor/scope/tree binding, RAII restore, exact approval challenges | PASS |
| Review aggregation | strict dual distinct reviewers, fail veto, current-tree review freshness | PASS |
| Lifecycle | logical sessions, cancel/timeout, escalation, approved plan revision, cycle archive | PASS |
| Idempotency | operation replay, payload mismatch rejection, declaration dedupe, hash-chain binding | PASS |
| Content-addressed artifacts | exact-byte storage, corruption detection, path-deletion fallback | PASS |
| Merkle bundles | deterministic root, independent replay, workspace/event/artifact tamper rejection | PASS |
| Projection replay | deterministic reports, explicit version, unsupported-version rejection | PASS |
| Crash injection | real child-process exit after journal/run/event/remove recovers committed state | PASS |
| Host ports | lifecycle, approval, evidence, attestation, clock and notification contracts | PASS |
| Host protocol | bounded NDJSON JSON-RPC, duplicate-key rejection, version/capability fail-closed | PASS |
| Broker | fake platform lifecycle, exact actor checks, operation replay, plugin-host EOF | PASS |
| OpenCode adapter | policy-free TypeScript tools, real child lifecycle, exact operator approval/attestation, terminal revocation, local mock-provider live conformance | PASS |
| Bounded test execution | per-test deadlines, bounded output, process-tree cleanup, zero-event timeout paths, CLI/broker/adapter propagation | PASS |
| Cycle renewal | explicit actor-bound capability, exact archive binding, symlink rejection, unique archives, conflict-safe close, real 003 renewal | PASS |
| Store checkpoint I/O faults | nine helper-process checkpoints; exact old/new graph and event recovery; journal/temp cleanup; full verification | PASS |
| Bundle signatures | explicit Ed25519 sidecar over canonical manifest; external SPKI trust; wrong/missing key and tamper rejection; CLI smoke | PASS |
| Artifact retention | exact signed-bundle/archive binding; current/shared protection; atomic trash/event GC; checkpoint/restore fault matrix | PASS |
| Compressed bundles | deterministic streaming tar.gz; bounded safe extraction; multi-member corruption rejection; signed archive repack | PASS |
| Release packaging | normalized tar/zip, exact SHA256SUMS/manifest, 413-component SBOM, optional evidence, manual upload-only CI | PASS |

## Open risks

| Risk | Impact | Required evidence before closure |
|---|---|---|
| Capability tokens are process-local | Explicit adapter tokens do not survive process replacement | durable grant broker in a later platform phase |
| Policy changes are declaration rewrites | Compliance history is not yet first-class | policy-change events if audit requirements demand them |
| Broad reinclude patterns can reintroduce noise | Users may weaken freshness accidentally | presets or warnings for broad reincludes |
| Crash and checkpoint-fault testing cover process exit and synchronous I/O errors, not power loss | Filesystem durability under sudden power loss remains uncertain | power-loss fault injection |
| Archived evidence reclamation requires external signed bundles and operator cleanup of crash-left trash | Automatic archival retention is intentionally not implicit | remote retention or automatic trash recovery |
| Bundle signing key lifecycle is external | Compromised private keys remain trusted until out-of-band revocation | key rotation/revocation or hardware-backed signing |
| Archive verification needs temporary extraction space | Untrusted archives are bounded but can require up to 8 GiB temporarily | direct streaming verification if required |
| Release trust fields are caller-overridable | `--commit`, `--tree`, and `--target` can be supplied explicitly; dirty-tree rejection is the default but the values are not cryptographically bound | sign release manifest or bind it to a signed source Bundle |
| Release SBOM is CycloneDX-shaped, not schema-validated | Consumers cannot assume formal schema conformance yet | add a schema validator/test in release hardening |
| Release failure may leave a partial dist directory | Re-running requires manual cleanup | staged temp directory plus atomic rename |
| Release workflow matrix test does not assert `runs-on: matrix.os` | A single-OS runs-on regression is not caught by the contract test | parse and assert runs-on and matrix linkage |
| Windows runner runtime is not locally executed | Cross-compile and leader-exit/PID-death regression exist, but runtime behavior is unverified here | Windows CI execution |
| Unix detached-before-observation residual | A daemon that detaches between snapshots can escape termination | sandbox or job supervisor if untrusted runners are supported |
| OpenCode upstream npm dependency chain | 21 moderate package findings from two advisories remain without compatible npm fixes | upstream patch plus adapter typecheck/unit/live regression |
| Core lifecycle does not directly control OS processes | The OpenCode adapter delegates interruption to platform session APIs; additional backends may differ | backend-specific cancellation conformance as backends are added |

## Decisions not yet validated

- Mutation algorithm correctness remains outside the runtime; only execution provenance and report shape are validated.
- Additional real platform adapters are optional and not a Gate 4 exit requirement.
- Generic research/operation profiles.

These remain OPEN and must not be presented as existing capabilities.

## Next gate

Gate 4 is complete under the revised acceptance. Gate 5's first milestone is
also complete: Run 001-bounded-test-execution recorded RED/GREEN, independent
review, mutation evidence, approval, successful check, and delivery through the
native runtime. Dependency triage upgraded the plugin to 2.4.3 and reduced
moderate package findings from 24 to 21; explicit overrides retain
gcp-metadata 8.1.4 with patched gaxios 7.3.1, and the two remaining upstream
advisories are accepted with revisit triggers. Explicit cycle renewal is also
complete and created real Run 003 in the same workspace. Run 004 adds a
nine-checkpoint I/O fault matrix with exact graph/event recovery and bounded
durability claims. Run 005 adds explicit Ed25519 bundle signing with external
key trust and release CLI smoke coverage. Run 006 adds bundle-backed artifact
retention and deterministic streaming tar.gz bundles with bounded safe
verification. Run 007 adds deterministic release candidates with checksums,
manifests, SBOM, optional evidence binding, and a manual upload-only workflow.
Gate 5 continues with Windows runtime CI, power-loss boundaries, release
signing, and optional remote retention. Additional platforms, execution
backends, and assurance providers remain optional future work.
