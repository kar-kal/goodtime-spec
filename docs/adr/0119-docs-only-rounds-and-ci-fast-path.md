# ADR-0119: Docs-only rounds and the CI fast path

- Status: accepted
- Date: 2026-12-04
- Validation: PASS

## Context

Every change to the workspace tree made Run 009 evidence stale. Documentation
edits do not change executable behaviour, but they still forced a full
reopen/review/export/checkpoint/witness cycle, and GitHub CI ran the complete
Rust and adapter matrix for a Markdown-only commit. Both costs discouraged
small documentation fixes.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Signed docs-only refresh plus a CI docs job | Keeps review and delivery integrity; fast docs feedback | Still signs a review and exports a bundle | Chosen |
| Skip Run 009 entirely for docs changes | Cheapest | Leaves the run tree stale and delivery unverifiable; breaks fail-closed policy | Rejected |
| Keep the full round and full CI matrix | No new tooling | Repeated expensive work for no executable change | Rejected |

## Decision

1. Add `tools/refresh_run.py`, which performs reopen, optional docs-only
   semantic exemptions, signed review, check, delivery, directory and archive
   export, checkpoint creation, witness signatures, and both in-tree and
   out-of-tree verification.
2. `--docs-only` records semantic exemptions for the declared FRs before the
   review. It skips executable evidence only; it does not skip the signed
   review, delivery, checkpoint, or witnesses.
3. Review and witness private keys remain outside the repository. The script
   accepts existing keys or `--ephemeral-keys` for a local dry run.
4. CI classifies the diff against the pull-request base or the pushed-from
   commit. A diff containing only `docs/`, `reviews/`, Markdown, or
   `LICENSE` runs the docs gate. Any other path runs the full matrix.
5. The classifier defaults to the full matrix when it cannot determine a
   range, so a manual dispatch or a new branch never silently loses coverage.

## Assumptions

- A1: Documentation edits cannot invalidate executable evidence because no
  executable source or test changes.
- A2: The reviewer still reads the report and signs the current tree; the
  exemption is limited to semantic test execution.
- A3: GitHub provides a usable base SHA for pull requests and pushes.
- A4: Witness keys are independent of the reviewer key.

## Consequences

- Positive: docs-only rounds have one reproducible command instead of manual
  step sequencing.
- Positive: the docs-only CI path finishes without the Rust matrix.
- Positive: code changes still get the complete gate.
- Negative: the refresh script must stay aligned with CLI flags.
- Negative: a misclassified docs-only diff would skip executable checks; the
  fallback and path allowlist limit that risk.
- Negative: ephemeral keys are suitable only for local verification, not for
  an independent production review.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The refresh script performs a complete signed round | Script run | `tools/refresh_run.py --docs-only --ephemeral-keys` produced directory, archive, checkpoint, and two witnesses | PASS |
| V-2 | Both bundles and the out-of-tree copy verify | `gts-verify` | `ok/checkpoint_ok/witness_ok` true for directory, archive, and outside-root runs | PASS |
| V-3 | Docs-only diffs select the docs gate | Workflow classification | `changes` job in `.github/workflows/ci.yml` | PASS |
| V-4 | Code diffs keep the full matrix | Workflow classification | Same job defaults to `code=true` outside the docs allowlist | PASS |

## Revisit triggers

- The CLI review, export, checkpoint, or witness flags change.
- A docs-only change accidentally alters generated code or schemas.
- GitHub changes event payloads or base-SHA behaviour.
- CI requires the skipped matrix jobs for branch protection.

## Rollback

Delete `tools/refresh_run.py`, the `changes` and `docs` jobs, and the job
conditions. Return to the manual Run 009 sequence and the full CI matrix. Run
state and bundle formats are unchanged.
