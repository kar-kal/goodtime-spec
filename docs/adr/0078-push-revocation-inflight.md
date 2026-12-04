# ADR-0078: Push grant updates and in-flight cancellation

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

ADR-0077 scoped grants by run and node, but revocation only affected the next
request. A long-running test or effect continued after its grant was withdrawn.
The runner also had no way to receive an updated grant set while running.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `apply_grants`/`revoke_grant` and cancel unauthorized active requests | Push revocation; scoped in-flight cancellation | Tracks request scope and child handles | Chosen |
| Wait for the next request | No new state | In-flight work continues after revocation | Rejected |
| Kill the whole runner on any revocation | Immediate | Cancels unrelated workers and loses pool state | Rejected |
| Network control channel | Cross-process push | New protocol and transport surface | Deferred |

## Decision

1. Track each active request's action, run scope, node scope, and child handle.
2. Add `apply_grants(grants)`:
   - verifies every grant;
   - replaces the runner's static grant set;
   - cancels active requests that no longer have an authorizing grant.
3. Add `revoke_grant(grant_id)`, implemented as `apply_grants` without that id.
4. Static `--worker-public-key` entries remain an override; if any static key is
   configured, grant changes do not cancel active requests.
5. Add a sticky `trust_required` flag. Once any grant, key, or grant source has
   been configured, removing all grants does not downgrade to unsigned responses.
6. Cancellation kills the matching worker child and lets the in-flight call fail
   closed. Other workers remain usable.
7. This is an in-process control API. A network control channel is deferred.

## Assumptions

- A1: Active request scope is enough to decide whether a grant still authorizes
  the work.
- A2: Killing the worker child is an acceptable fail-closed cancellation.
- A3: Static worker keys are an explicit all-action override.

## Consequences

- Positive: Revocation can stop matching in-flight work without restarting the
  runner.
- Positive: Unrelated pool workers continue.
- Positive: Removing all grants cannot silently disable response verification.
- Negative: Cancellation is cooperative only through process kill.
- Negative: There is no remote control channel yet.
- Negative: A killed command's descendants may outlive the worker unless the
  runner process group is managed.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Pushing an empty grant set cancels in-flight work | Runtime integration test | `push_grant_revocation_cancels_inflight_requests` | PASS |
| V-2 | Later requests fail after push revocation | Runtime integration test | `push_grant_revocation_cancels_inflight_requests` | PASS |
| V-3 | Removing all grants does not disable response verification | Runtime behavior | sticky `trust_required`; same test | PASS |
| V-4 | Existing scoped, signed, journal, and pool paths still work | Runtime worker suite | 26 worker tests | PASS |
| V-5 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- A remote control channel or push subscription.
- Graceful cancellation of worker-side commands.
- Process-group termination for descendants.
- Grant audit snapshots or per-request grant ids.

## Rollback

Remove `apply_grants`/`revoke_grant`, active request tracking, and the sticky
trust flag; restore next-request-only revocation. No event or bundle migration is
required.
