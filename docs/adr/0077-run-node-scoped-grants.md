# ADR-0077: Run/node-scoped worker grants

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS
- Follow-up: ADR-0078 adds push grant updates and in-flight cancellation.

## Context

ADR-0076 scoped grants by action, but a grant still authorized every run and
node. A worker enrolled for one feature could execute tests or effects for
another run. The execution plane needs least-privilege scoping by run and node.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add optional run/node fields and a scoped command method | Least privilege; backward-compatible unscoped grants | One default trait method and kernel call-site updates | Chosen |
| Scope only tests by run | Smaller change | Commands/effects remain run-wide | Rejected |
| Add a full authorization policy language | Flexible | Larger design than needed now | Deferred |
| Use separate workers per run | Isolation by process | Operational overhead | Deferred |

## Decision

1. Add optional `run_id` and `node` to `WorkerGrantClaim`; empty scope strings
   are rejected.
2. Add `assert_scope(run_id, node)`:
   - a grant with no run scope allows any run;
   - a grant with a run scope requires an exact match;
   - the same rule applies to node scope.
3. Add `TestRunner::run_command_scoped(run_id, node, argv, root, timeout)` with a
   default that delegates to `run_command`.
4. Kernel semantic gates pass the run id; effect execution passes run id and node.
5. `RemoteTestRunner::run_test_with_id` derives the run id from the graph and the
   node from the test declaration.
6. `RemoteTestRunner` validates grant scope when accepting a signed response.
7. CLI `gts worker enroll` accepts `--run-id` and `--node`.

## Assumptions

- A1: A test declaration's node is the intended node scope; tests without a node
  only match grants without a node scope.
- A2: Semantic gates are run-scoped but not node-scoped.
- A3: Unscoped grants remain valid for local convenience.

## Consequences

- Positive: Workers can be restricted to one run and/or node.
- Positive: Existing unscoped grants continue to work.
- Positive: Effect execution carries exact run/node context.
- Negative: Scope is checked at response time, after execution.
- Negative: Revocation and scope changes do not cancel in-flight work.
- Negative: No wildcard or hierarchical scopes.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Run-scoped grants authorize tests for that run | Runtime integration test | `worker_grant_enforces_run_and_node_scope` | PASS |
| V-2 | Node-scoped grants reject another node | Runtime integration test | `worker_grant_enforces_run_and_node_scope` | PASS |
| V-3 | Scoped command execution reaches semantic/effect paths | Kernel compile and worker suite | `run_command_scoped`; effect/semantic call sites | PASS |
| V-4 | Existing action, enrollment, and signed paths still work | Runtime worker suite | worker suite | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Wildcard or hierarchical scopes.
- Scope-aware push revocation.
- Per-request scope audit records.
- Remote grant distribution and enrollment.

## Rollback

Remove `run_id`/`node` fields and `assert_scope`, drop `run_command_scoped`, and
restore action-only grants. No event or bundle migration is required.
