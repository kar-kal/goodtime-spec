# ADR-0060: Kernel evidence assessment port

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

After store, tree, and artifact ports, the kernel still called `gts_evidence`
directly for assessment, artifact reads, file hashing, and scope exclusion. Those
calls were the last workspace-bound pieces of `check`, `report`, `doctor`, review
validation, and red-evidence freshness. A memory or remote authority kernel could
not provide its own assessment or artifact reads.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add an `EvidencePort` covering assess, artifact read, file hash, and exclusion | Completes the kernel's evidence I/O boundary; fake assessment is possible | Evidence rules still live in `gts-evidence`; the port delegates by default | Chosen |
| Port only assessment | Smaller change | Artifact reads and file hashes remain direct | Rejected |
| Move evidence rules into the kernel | One fewer crate dependency | Large policy migration; duplicates the independent verifier | Rejected |
| Keep direct calls and use a local root | No API change | Check/report paths cannot run without a workspace | Rejected |

## Decision

1. Add `EvidencePort` with:
   - `assess(graph, events, root, tree)`
   - `read_artifact(root, relative, expected)`
   - `file_hash(root, file)`
   - `evidence_excluded(relative, scope)`
2. Add `LocalEvidence`, delegating to `gts-evidence`.
3. `App` stores `Arc<dyn EvidencePort>` and provides `with_evidence`.
4. Kernel `status`, `check`, `report`, `doctor`, review gating, semantic gating,
   and red-evidence freshness call the port.
5. Assessment receives a `TreeSnapshot` from `TreePort`; the port no longer
   captures the tree itself.
6. `gts-verify` continues to call `gts-evidence` directly as the independent
   verifier; it does not depend on the kernel port.

## Assumptions

- A1: `gts-evidence` remains the rule engine; the port is an I/O boundary.
- A2: A remote assessment can return the same `CheckReport` shape.
- A3: Artifact reads return the exact bytes or a string error, matching the
  current diagnostic path.

## Consequences

- Positive: Kernel check/report/doctor paths can use an injected evidence
  implementation.
- Positive: Assessment no longer captures the tree twice; the caller supplies it.
- Positive: Local defaults preserve rule behavior and error messages.
- Negative: `EvidencePort` is broad; a remote implementation must reproduce
  artifact and exclusion behavior.
- Negative: Bundle layout and final-artifact existence checks still use the local
  root.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Assessment uses the injected tree and evidence port | Kernel integration test | `evidence_port_controls_assessment_and_artifact_checks` | PASS |
| V-2 | Review gating uses the evidence port for exclusion | Kernel integration test | `tree_and_artifact_ports_drive_review_hashing` | PASS |
| V-3 | Local defaults preserve existing evidence behavior | Full workspace suite | `cargo test --workspace` | PASS |
| V-4 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Evidence rules move to a separate service or WASM sandbox.
- Assessment becomes streaming or incremental.
- Artifact reads require ranges or remote content-addressed transport.
- Bundle final-artifact checks are ported.

## Rollback

Remove `EvidencePort`/`LocalEvidence`, restore direct `gts-evidence` calls, and
delete the port test. No event or bundle migration is required.
