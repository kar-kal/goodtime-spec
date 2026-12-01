# ADR-0096: Consolidated operations docs and release acceptance

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

Gate 13 requires a threat model, an operations guide, ADR consolidation, and
manual-upload-only release acceptance. The decision log had grown to 95 ADRs
with no topic index; release tests used fake binaries for most packaging checks;
and the threat model existed only implicitly across ADRs.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add topic index, threat model, operations guide, and a real-binary release acceptance test | Operators and reviewers get one entry point; release evidence uses the actual binary | Documentation maintenance; one packaging test per run | Chosen |
| Rewrite and merge ADRs into fewer documents | Fewer files | Loses decision history and auditability | Rejected |
| Keep release tests fake-only | Fast | No acceptance evidence for the built artifact | Rejected |
| Automate release publication | Convenience | Requires credentials and a publish policy; explicitly out of scope | Rejected |

## Decision

1. Add `docs/adr/README.md` as a topic map and superseded-decision index.
   `architecture.md` remains the current synthesis; ADRs remain historical.
2. Add `docs/THREAT_MODEL.md` with assets, boundaries, threats, mitigations,
   residual risks, out-of-scope items, and review triggers.
3. Add `docs/OPERATIONS.md` covering build/verify, run lifecycle, workers,
   multi-run authority, evidence, rotation, backup/restore, incident response,
   release process, and known limitations.
4. Add `test_built_binary_release_package_is_evidence_backed`: package the actual
   `GTS_BINARY`, verify the manifest file hashes, archive hash, `SHA256SUMS`,
   binary entry, and SBOM.
5. Keep the release workflow `workflow_dispatch`-only with `contents: read` and
   artifact upload only; the workflow test forbids publish/push/deploy actions.
6. Mark Gate 13 passed with the SDK, CLI authority surface, Windows CI,
   reproducibility, dependency policy, and these acceptance documents.

## Assumptions

- A1: A release operator manually reviews and uploads the artifact.
- A2: Markdown documents are reviewed in the same change as the behavior they
  describe.
- A3: Packaging the current `gts` binary is representative of release
  acceptance; signing and notarization remain manual.

## Consequences

- Positive: Reviewers and operators have clear entry points.
- Positive: Release acceptance checks the real artifact, not only a fake binary.
- Positive: ADR history stays auditable without a rewrite.
- Negative: More documents to keep in sync.
- Negative: No automated publish, signing, or notarization.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Threat model and operations guide exist and match boundaries | Document review | `docs/THREAT_MODEL.md`; `docs/OPERATIONS.md` | PASS |
| V-2 | ADR topic map and superseded decisions are indexed | Document review | `docs/adr/README.md` | PASS |
| V-3 | The built binary produces a verifiable release package | Python acceptance test | `test_built_binary_release_package_is_evidence_backed` | PASS |
| V-4 | Release upload stays manual and read-only | Workflow test | `test_workflow_is_manual_verify_then_package_upload_only` | PASS |
| V-5 | The full workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Automated release publication or signing.
- New transport, trust anchor, or storage boundary.
- Incident findings that change the threat model.
- Documentation drift or an ADR consolidation request.

## Rollback

Remove the new documents and real-binary acceptance test; the release tool,
workflow, and runtime behavior are unchanged.
