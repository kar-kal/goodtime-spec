# goodtime-spec development law

## Architecture invariants

1. One native runtime. Never invoke `goodtime-go` or `specd` CLIs.
2. `run.nexus` stores declarations; the hash-chained event log stores facts.
3. Workflow status and assurance status are separate derived projections.
4. Every mutation crosses `Store::commit_expected` with optimistic conflict detection.
5. Writes are journaled, fsynced, atomically renamed, and recoverable.
6. Evidence is bound to a workspace tree digest. Code movement makes it stale.
7. Objects cannot review or attach evidence for their own work.
8. High-impact actions require exact actor-bound approval.
9. Validation fails closed. A broken post-check never permits a commit.
10. Markdown is a view or review artifact, never workflow state.
11. Every architecture decision has an ADR with alternatives, assumptions,
    validation evidence, revisit triggers, and a rollback path.
12. A stage cannot advance while a decision-owned check is FAIL. OPEN risks must
    be explicit in the decision register and stage gate.
13. Sensitive actions use exact, single-use capabilities; failed commits restore
    reservations through RAII.
14. Review aggregation, session lifecycle, and delivery are projected from events.
15. Retryable mutations carry operation ids; replay must not duplicate facts.
16. Evidence artifacts are content-addressed; verification never trusts a mutable
    path whose bytes do not match the recorded hash.
17. Assessments and bundles carry an explicit projection version.
18. Delivery bundles bind graph, events, tree, Merkle root, and artifacts.
19. Durability claims are limited to tested process-crash behavior until power-loss
    evidence exists.
20. Platform adapters may provide capabilities only; they never own workflow,
    evidence, approval, or delivery policy.
21. The broker is optional. The local CLI and embedded Rust ports must remain
    first-class without a plugin.
22. Host protocol frames are bounded, versioned, capability-negotiated, and
    idempotent; malformed or unsupported requests fail closed.

## Verification

Before every commit:

```bash
./tools/verify.sh
```

The script is the single definition of verified: formatting, Clippy with warnings
denied, and the full workspace test suite.
