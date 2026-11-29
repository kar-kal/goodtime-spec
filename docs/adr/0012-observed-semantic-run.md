# ADR-0012: Two-phase observed semantic gate execution

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

`semantic record` accepts an externally produced report as attested evidence.
The runtime also needs an observed path: it launches a project gate, verifies
that the gate succeeded without changing the project tree, and records exactly
what ran. Holding the workspace lock during a long gate would block all writers;
trusting only the report would lose execution provenance.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Two-phase execution outside lock, then expected-snapshot commit | Real receipt without blocking writers; conflicts reject | Requires before/after tree and graph checks | Chosen |
| Execute gate inside workspace lock | Simple serialization | Long lock, stale-lock risk, blocks agents | Rejected |
| CLI runs gate then calls semantic record | Reuses record path | Policy and provenance split across layers | Rejected |
| Trust report without execution metadata | Simple | Cannot distinguish observed from attested | Rejected |

## Decision

Add `semantic run`. It validates argv and an absent out-of-scope report path,
captures the tree and graph, executes the gate with a timeout outside the lock,
then requires unchanged tree and graph, exit 0, and a valid report. The semantic
event records `strength=observed` plus argv, exit code, output hash and timestamp.

## Assumptions

- A1: External gates can restore source mutations before exiting.
- A2: Tree and graph equality are sufficient to detect relevant concurrent change.
- A3: Timeout can terminate the direct process and its captured output is bounded by the host.
- A4: Observed execution proves the command ran, not that its mutation algorithm is sound.

## Consequences

- Positive: distinguishable provenance, no long lock, stale writes rejected.
- Negative: gate execution remains high-privilege and platform process control is required.
- Risk: process trees and pipe deadlocks need explicit testing.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Successful gate records observed argv/exit/output hash | Integration test | semantic run test | PASS |
| V-2 | Nonzero gate records nothing | Negative test | semantic run test | PASS |
| V-3 | Tree-changing gate records nothing | Negative test | semantic run test | PASS |
| V-4 | Timeout terminates and records nothing | Negative test | semantic run test | PASS |
| V-5 | Existing report and in-scope report are rejected | Negative tests | semantic run test | PASS |
| V-6 | Declaration change during gate rejects the receipt | Negative test | semantic run test | PASS |
| V-7 | Attested and observed evidence remain distinguishable | Model/status test | semantic run test | PASS |

## Revisit triggers

- Process-tree cancellation cannot be made reliable on supported platforms.
- Long gates require streaming output or heartbeat semantics.
- Graph/tree equality produces false conflicts under normal parallel evidence work.

## Rollback

Keep `semantic record` as the attested path. Disable `semantic run` rather than
weaken tree, graph, timeout, or provenance checks.
