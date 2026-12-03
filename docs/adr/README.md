# Architecture decision records

This directory is the historical decision log. `docs/DECISION_REGISTER.md` is
the canonical status index; `docs/architecture.md` is the current synthesis.

## How to use

1. Read the register row and validation state.
2. Read the owning ADR for alternatives, assumptions, and rollback.
3. Read the current architecture view for the combined design.
4. Treat accepted ADRs as history: add a new ADR to supersede, do not rewrite.

## Topic map

| Area | ADRs | Current synthesis |
|---|---|---|
| Foundation and truth model | 0001–0015 | `architecture.md` truth model |
| Evidence, bundles, and verification | 0016–0035, 0047, 0062–0065, 0084, 0086 | `architecture.md` evidence plane; `evidence.md`; `proof.md` |
| Lifecycle, capability, and approvals | 0036–0056 | `architecture.md` workflow plane; `lifecycle.md` |
| Runtime I/O ports | 0057–0066 | `architecture.md` runtime plane |
| Remote execution, workers, journal | 0067–0088 | `architecture.md` execution plane; `host-protocol.md` |
| Trust, registry, multi-run, remote store | 0089–0091 | `architecture.md` trust and scale sections |
| Hardware-key/SSO evaluation | 0092 | `TRUST_ANCHOR_EVALUATION.md` |
| Productization: SDK, CLI, CI, docs | 0093–0096 | `architecture.md`; `OPERATIONS.md`; `THREAT_MODEL.md` |
| Software trust hardening | 0097–0098 | signed checkpoints, external anchors, and witness quorum |
| Remote operations (removed) | 0099–0100 | PostgreSQL remote store and networked control channel; superseded by 0111 |
| Tenant and release identity | 0101–0102 | container isolation and Sigstore keyless release |
| Fault hardening | 0103–0107 | store/journal I/O faults, block-image reattach, Linux guest VM power loss, cross-platform hashes, CI hardening, and executed keyless release acceptance |
| Transport and storage (removed) | 0108–0109 | TLS/mTLS control channel and remote artifact physical GC; superseded by 0111 |
| Architecture | 0110–0111 | core/extension boundary and removal of the remote extension |
| Distribution | 0112–0113 | manual releases, first-run acceptance, live adapter CI, and zero-config OpenCode install |
| Robustness | 0114 | Proptest, load checks, and repository security scanning |
| Maintainability | 0115 | CLI, worker, and evidence module boundaries |
| Distribution | 0116 | one-command install bootstrap and clean-room acceptance |
| Integration | 0117 | native child sessions and automatic plugin registration |

## Superseded decisions

| ADR | Superseded by | Reason |
|---|---|---|
| 0016 explicit schema migration | 0047 | Legacy schemas and standalone verification were retired. |

## Consolidation policy

- ADRs remain immutable historical records; corrections use a new ADR or an
  explicit status update.
- `architecture.md`, `evidence.md`, `proof.md`, `lifecycle.md`, and
  `host-protocol.md` are the current explanatory documents.
- The register holds status and evidence pointers; it does not duplicate the
  reasoning.
- Threat and operations documents are reviewed whenever a transport, trust
  anchor, release, or storage boundary changes.

## Adding a decision

1. Copy the contract in `DECISION_POLICY.md`.
2. Add a register row with a validation state and evidence.
3. Add the ADR to the topic map above.
4. If it replaces a decision, update the superseded table and the old status.
