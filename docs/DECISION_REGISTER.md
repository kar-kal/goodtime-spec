# Decision register

| ID | Decision | Status | Validation | Evidence | Revisit trigger |
|---|---|---|---|---|---|
| ADR-0001 | Native runtime, no external workflow CLI | accepted | PASS | architecture boundary test; workspace dependencies | External CLI becomes unavoidable or policy duplication appears |
| ADR-0002 | Nexus declarations plus hash-chained event log | accepted | PASS | Nexus roundtrip; chain tamper; journal recovery | Replay or conflict semantics cannot scale |
| ADR-0003 | Code + Docs vertical slice first | accepted | PASS | Code and Docs integration tests | Generic profile exposes a missing core abstraction |
| ADR-0004 | Rust, from-scratch implementation | accepted | PASS | release build; Clippy; full suite | Runtime or ecosystem cost blocks delivery |
| ADR-0005 | Separate workflow and assurance projections | accepted | PASS | stale refresh without reopen; state-machine tests | Projection divergence cannot be detected |
| ADR-0006 | Tree-bound evidence freshness | accepted | PASS | tree digest test; stale delivery test; symlink-safe non-git walk; streaming size limit | Hashing cost or scope errors dominate runtime |
| ADR-0007 | Journaled atomic store with optimistic concurrency | accepted | PASS | recovery test; stale-writer conflict test | Real crash testing exposes unrecoverable states |
| ADR-0008 | External test and mutation evidence producers | accepted | OPEN | unittest observation; mutation report attestation | Provider contract cannot express required evidence |
| ADR-0009 | Role and capability authorization boundary | accepted | OPEN | object self-review rejection; role tests | Role-only checks cannot prevent replay or scope forgery |
| ADR-0010 | Default evidence scope excludes runtime and review artifacts | accepted | PASS | Code vertical slice; tree scope tests; symlink directory escape regression | Projects need safe configurable scope overrides |
| ADR-0011 | Semantic survivor dispositions are events | accepted | PASS | semantic review integration and negative tests | Stable mutant ids or replay model fails |
| ADR-0012 | Two-phase observed semantic gate execution | accepted | PASS | semantic run success and failure tests; status provenance | Process control or conflict model proves unreliable |
| ADR-0013 | Execution policy is a versioned run declaration | accepted | PASS | policy integration tests; Nexus default-deny roundtrip | Policy audit or typed capabilities require a new owner |
| ADR-0014 | Configurable evidence scope with safety paths | accepted | PASS | scope unit/integration tests; Nexus roundtrip | Pattern semantics or traversal cost proves unworkable |
| ADR-0015 | One read-only assessment powers diagnostics | accepted | PASS | app and CLI diagnostics tests | Assessment cost or surface semantics diverge |
| ADR-0016 | Explicit evidence-preserving schema migration | superseded | PASS | superseded by ADR-0047; migration code removed | A future schema change requires a new decision |
| ADR-0017 | Typed single-use capabilities and exact approval | accepted | PASS | capability and approval tests | Durable cross-process grants become required |
| ADR-0018 | Derived review aggregation and strict dual review | accepted | PASS | strict workflow and current-tree review tests; every reviewer artifact verified | Reviewer identity or quorum requirements change |
| ADR-0019 | Event-sourced lifecycle and cycle close | accepted | PASS | session, escalation, plan and cycle tests | Real process control or multi-run renewal is required |
| ADR-0020 | Operation ids for idempotent event mutations | accepted | PASS | idempotency and hash-chain tests | Result replay or external queues require more |
| ADR-0021 | Content-addressed evidence artifacts | accepted | PASS | artifact and path-deletion tests | Retention or remote artifact storage is required |
| ADR-0022 | Merkle snapshots and independent bundles | accepted | PASS | bundle export, tamper and independence tests | Signing, streaming, or compression is required |
| ADR-0023 | Versioned deterministic projections and replay | accepted | PASS | determinism and version rejection tests | Configurable projections or historical binaries are required |
| ADR-0024 | Real process-crash fault injection | accepted | PASS | child-process crash matrix | Power-loss or platform-specific fault injection is required |
| ADR-0025 | Hexagonal core with optional host broker | accepted | PASS | architecture boundary; fake-platform broker contract; OpenCode live conformance | Ports leak or broker overhead dominates |
| ADR-0026 | Versioned NDJSON JSON-RPC host protocol | accepted | PASS | protocol framing and plugin-host process tests | Remote transport or adversarial plugins are required |
| ADR-0027 | OpenCode thin reference plugin | accepted | PASS | adapter unit/broker tests; live OpenCode 2.4.2 mock-provider conformance | Platform metadata, Code Mode, or adapter overhead proves inadequate |
| ADR-0028 | Bounded test execution and process-tree cancellation | accepted | PASS | timeout/output/process-tree tests; Windows cross-check; self-hosted delivered Run 001 | Interactive cancellation or unsupported process control becomes required |
| ADR-0029 | Explicit atomic renewal after an archived cycle close | accepted | PASS | lifecycle/archive/concurrency tests; real 003 renewal; full verification | Concurrent multi-run workspaces or archive rollback become required |
| ADR-0030 | Store checkpoint I/O fault injection | accepted | PASS | nine-point helper matrix; exact graph/event recovery; full verification | Power-loss evidence or unsupported filesystem semantics appear |
| ADR-0031 | Explicit Ed25519 signing for export bundles | accepted | PASS | app/CLI tamper and key-binding tests; release CLI smoke; full verification | Key rotation, revocation, or non-local bundle verification becomes required |
| ADR-0032 | Bundle-backed evidence artifact retention | accepted | PASS | exact archive/bundle binding; GC fault matrix; retention safety tests; full verification | Remote retention or automatic trash recovery becomes required |
| ADR-0033 | Streaming compressed verification bundles | accepted | PASS | deterministic tar.gz roundtrip; safe extraction/tamper tests; CLI smoke; full verification | Extraction limits or streaming verification become insufficient |
| ADR-0034 | Deterministic release candidates with checksums and SBOM | accepted | PASS | deterministic tar/zip and SHA256SUMS tests; 413-component SBOM; real RC smoke; full verification | Reproducible builds, registry publication, or code signing become required |
| ADR-0035 | Generic detached file signatures | accepted | PASS | CLI exact-byte/tamper/no-clobber tests; signed final RC; full verification | Key rotation/revocation or streaming large-file signatures become required |
| ADR-0036 | Evidence subject abstraction and federated signed bundles | accepted | PASS | federated bundle integration and negative tests; full verification | Key revocation, ExternalSnapshot producers, or worktree sharding become required |
| ADR-0037 | ExternalSnapshot evidence and Research / Operation run kinds | accepted | PASS | snapshot profile integration, staleness, gate, and offline bundle tests; clippy | Effect Proxy two-phase execution or built-in snapshot collectors become required |
| ADR-0038 | Cross-process bounded capability grants and host capability negotiation | accepted | PASS | durable grant reload, TTL/revocation, and broker negotiation tests; clippy | Remote stateless tokens or full worktree merge orchestration become required |
| ADR-0039 | Two-phase Effect Proxy for bounded high-risk side effects | accepted | PASS | effect proxy digest, gate-node binding, role, single-use, and timeout tests; clippy | Remote Effect Proxy backends or signed effect plans become required |
| ADR-0040 | Risk-adaptive assurance escalation and proof-first causal reporting | accepted | PASS | fragility dual-review escalation and ProofReport tests; clippy | Impact-graph churn heuristics or reviewer identity attestation become required |
| ADR-0041 | Isolated worktree sharding for parallel object workers | accepted | PASS | parallel worktree isolation, dirty-tree rejection, and reconcile tests; clippy | Remote container sharding or automated conflict resolution become required |
| ADR-0042 | Native goodtime-spec skill and CLI contract verification | accepted | PASS | 47 live CLI commands checked, 3/3 skill contract tests, clippy | OpenCode adapter tool parity or external skill registry distribution |
| ADR-0043 | Platform-delegated capabilities and OpenCode parity | accepted | PASS | 10/10 broker tests, sandbox/collector fail-closed, worktree capability negotiation, OpenCode typecheck + 16 passing adapter tests (live skipped) | Streaming delegated sandbox callbacks or additional platform adapters |
| ADR-0044 | Worktree conflict detection, isolated sync, and explicit reconciliation strategies | accepted | PASS | fail-closed conflict detection, isolated `sync`, explicit `ours`/`theirs` strategy, role guard, and adapter worktree allocation tests | AST-level merge drivers or distributed remote workers |
| ADR-0045 | Stateless HMAC capability tokens, audit hardening, and streaming bundle verification | accepted | PASS | stateless HMAC, PolicyChanged/reinclude/trash/revocation, streaming tar.gz, and OpenCode tool tests | Remote runner transport wiring or hardware-backed key distribution |
| ADR-0046 | Enforce cross-object invariants after a full-code audit | accepted | PASS | gate-node binding, per-review artifact quorum, symlink-safe walk, snapshot bundle, worktree negotiation, Nexus roundtrip, durable CLI grants, bounded effects, redacted HMAC secrets, bounded frames, safe trash, explicit exemption proof entries, run-id-bound event hashes, and bounded evidence/report reads | Remote execution binding, signed reviewer identity, or first-class symlink bundle entries |
| ADR-0047 | Retire legacy schemas and introduce a standalone verifier | accepted | PASS | v3-only events, legacy migration removed, independent directory-bundle `gts-verify` tests | Compressed transport, remote execution, or a legacy-verification requirement |
