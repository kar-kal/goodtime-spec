# ADR-0040: Risk-adaptive assurance escalation and proof-first causal reporting

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

Static `Light` / `Standard` / `Strict` profiles treat every node identically
even when a node has already failed review in an earlier round. At the same
time, human operators reviewing large AI-generated changes need a structured
proof-chain report linking requirements, adaptive rigor, reviews, snapshots,
federated bundles, and executed effects without reading every raw file.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Event-driven upward-only fragility escalation + structured `ProofReport` (`gts report --proof`) | Automatically hardens fragile nodes with dual review; never downgrades baseline gates; exports causal proof chain | Fragile nodes require a second distinct reviewer after a prior FAIL | Chosen |
| Keep profiles strictly static | Predictable single-reviewer retry | Misses repeated-failure risk on fragile nodes | Rejected |
| Allow adaptive policy to downgrade `Strict` runs | Lower cost on small diffs | Violates fail-closed assurance and explicit gate policy | Rejected |

## Decision

1. **Upward-only fragility escalation (`gts-evidence`)**:
   In `assess()`, if any node has recorded at least one `Verdict::Fail` in
   its review history, that node is adaptively escalated to require **two
   distinct passing reviewers** on the current workspace tree (`R8`), even when
   the run's baseline profile is `Light` or `Standard`. Adaptive escalation can
   never downgrade `Strict` or relax any existing check.
2. **Proof-first causal reporting (`gts-app` & `gts-cli`)**:
   Add `App::proof_report()` and `gts report --proof` returning `ProofReport`,
   binding `run_id`, `kind`, `baseline_profile`, `tree_sha256`, `event_head`,
   `delivery_ok`, per-node `effective_profile`, `escalation_reason`, distinct
   `reviewers`, `federated_bundles`, `external_snapshots`, and `effects`.

## Assumptions

- A1: Prior `Verdict::Fail` events in the hash-chained log are a reliable local fragility signal.
- A2: Distinct reviewer session identities represent independent review actors.

## Consequences

- Positive: fragile nodes automatically receive strict dual-reviewer scrutiny.
- Positive: operators can audit the entire causal proof chain via one read-only command.
- Negative: retrying a failed node in `Light`/`Standard` requires a second distinct reviewer session.
- Risk: if all review sessions are controlled by a single operator, distinct session names do not guarantee independence.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Node with prior `Verdict::Fail` in `Standard` escalates to dual-review requirement | Integration test | adaptive proof tests | PASS |
| V-2 | Two distinct passing reviewers satisfy escalated node and unblock delivery | Integration test | adaptive proof tests | PASS |
| V-3 | `ProofReport` accurately projects escalation, snapshots, bundles, and effects | Integration test | adaptive proof tests | PASS |
| V-4 | Existing workspace checks remain green | Full verification | clippy and workspace tests | PASS |

## Revisit triggers

- Impact-graph or file-churn heuristics are added alongside `Verdict::Fail` fragility.
- Automated reviewer-identity attestation is introduced.

## Rollback

Remove the prior-failure dual-review escalation in `gts-evidence`, `App::proof_report`,
and `gts report --proof`.
