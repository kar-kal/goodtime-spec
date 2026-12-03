# Documentation

This is the single entry point for project documentation. Start with the
top-level [`README.md`](../README.md) for install and the first run, then use
this map.

## Source of truth

| Topic | Owner |
|---|---|
| Architecture, crates, transaction boundary | `architecture.md` |
| Daily usage, policy, evidence scope, diagnostics | `usage.md` |
| Evidence semantics and freshness | `evidence.md` |
| Capabilities, sessions, escalation, cycles | `lifecycle.md` |
| Proof bundles, Merkle roots, signatures | `proof.md` |
| Plugin host framing and capabilities | `host-protocol.md` |
| Build, workers, backup, release | `OPERATIONS.md` |
| Assets, threats, residual risks | `THREAT_MODEL.md` |
| Trust anchors and key posture | `TRUST_ANCHOR_EVALUATION.md` |
| Stage gates and history | `ROADMAP.md` |
| Decision records | `adr/` |
| Current decision status | `DECISION_REGISTER.md` |
| Verification evidence | `DECISION_AUDIT.md` |
| CLI commands | `../skills/goodtime-spec/references/commands.md` |

## Documents

| Document | Audience | Type | Status |
|---|---|---|---|
| [`architecture.md`](architecture.md) | developer | explanation | current |
| [`usage.md`](usage.md) | user | how-to | current |
| [`evidence.md`](evidence.md) | developer, reviewer | explanation | current |
| [`lifecycle.md`](lifecycle.md) | developer, operator | reference | current |
| [`nexus.md`](nexus.md) | declaration author | reference | current |
| [`proof.md`](proof.md) | verifier, auditor | explanation | current |
| [`host-protocol.md`](host-protocol.md) | adapter developer | reference | current |
| [`OPERATIONS.md`](OPERATIONS.md) | operator, maintainer | how-to | current |
| [`THREAT_MODEL.md`](THREAT_MODEL.md) | security reviewer | explanation | current |
| [`TRUST_ANCHOR_EVALUATION.md`](TRUST_ANCHOR_EVALUATION.md) | security reviewer | explanation | current |
| [`ROADMAP.md`](ROADMAP.md) | maintainer | roadmap | current |
| [`DECISION_POLICY.md`](DECISION_POLICY.md) | contributor | policy | current |
| [`DECISION_REGISTER.md`](DECISION_REGISTER.md) | contributor, auditor | index | current |
| [`DECISION_AUDIT.md`](DECISION_AUDIT.md) | auditor | evidence index | current |
| [`adr/`](adr/) | contributor, auditor | decision records | current |

## Rules

- Current behavior is documented in the owner table above, not copied across files.
- Historical decisions stay in `adr/`; they are not rewritten to match current behavior.
- Each document has one audience and one purpose.
- Command examples belong to the CLI reference; other documents link to it.
- Broken links, unbalanced code fences, and README growth fail `tools/check_docs.py`.
