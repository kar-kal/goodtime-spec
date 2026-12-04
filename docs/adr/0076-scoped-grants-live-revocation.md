# ADR-0076: Action-scoped worker grants and live revocation

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

ADR-0075 added enrollment and revocation, but grants authorized every worker
action, and the runner loaded the allowlist only at startup. A revoked grant
therefore stayed effective for the life of the runner, and a test-only worker
could also run commands.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add grant actions and a per-request grant source | Least privilege; revocation applies to the next request | Source callback and repeated grant checks | Chosen |
| Keep authority-wide grants and startup loading | Simple | No live revocation or action scope | Rejected |
| Kill the runner process on revocation | Immediate | Disrupts unrelated requests and loses pool state | Rejected |
| Push revocation over the worker protocol | Real-time | Needs a control channel and worker-side dispatch | Deferred |

## Decision

1. Add `actions` to `WorkerGrantClaim`; allowed values are `test` and `command`.
   Validation rejects empty, duplicate, or unknown actions.
2. Add `WorkerGrantClaim::assert_action`.
3. `RemoteTestRunner` stores grants instead of only extracted keys and checks the
   grant action and expiry when validating each response.
4. Add `with_grant_source`: a callback returning the current active grants. The
   runner calls it before each request. The CLI installs a source that reloads
   `App::worker_grants()` from the workspace.
5. A revoked or expired grant stops authorizing the next request; an in-flight
   request is not terminated.
6. Static `--worker-public-key` entries remain an explicit override for all
   actions.
7. Run/node scoping remains deferred; grants are action-scoped only.

## Assumptions

- A1: Reloading grants per request is acceptable for local authority state.
- A2: In-flight requests are not retroactively cancelled by revocation.
- A3: Static worker keys are an explicit trust override.

## Consequences

- Positive: Test-only workers cannot execute commands.
- Positive: Revocation affects the next request without restarting the runner.
- Positive: Expiry is enforced at response verification time.
- Negative: Grant state is reloaded on every request.
- Negative: In-flight work continues after revocation.
- Negative: No run/node scoping or push revocation channel.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Grants reject unknown or empty action scopes | Identity validation | `worker_grant_binds_principal_key_and_expiry` | PASS |
| V-2 | A test-only grant cannot run a command | Runtime integration test | `signed_worker_rejects_an_action_outside_the_grant_scope` | PASS |
| V-3 | Revocation blocks the next request | Runtime integration test | `live_grant_revocation_blocks_later_requests` | PASS |
| V-4 | Enrollment and signed worker paths still work | Runtime worker suite | worker suite | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Run/node-scoped grants.
- Push revocation or worker control channel.
- Per-request grant snapshots or audit of grant reloads.
- Remote authority grant distribution.

## Rollback

Remove `actions`, action checks, and the grant source; restore startup grant
loading and authority-wide grants. No event or bundle migration is required.
