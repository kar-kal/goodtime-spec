# Authority and lifecycle

## Capabilities

Sensitive actions use typed, single-use capabilities bound to actor, run, node,
round, tree, subject, operation, and scope. The local CLI auto-issues a capability
inside one process. Explicit adapter tokens are process-local and are never stored
in run state. Failed mutations restore reservations through RAII.

Approval, escalation resolution, plan revision, and cycle close support exact
challenge details. A tree change invalidates the challenge.

## Reviews

Review is projected per node and round. Light/Standard require one passing
reviewer; Strict requires two distinct reviewers. A fail vetoes the round. Reviews
are current only for the tree they attest.

## Sessions

The core records logical host sessions with parent, node, and round bindings.
Sessions support active, completed, cancelled, and timed-out states. Cancellation
and timeout block the node. Real OS process control belongs to platform adapters.

## Escalation and plan revision

Escalation records reason, impact, and options and moves the node to Unmet.
Resolution requires an exact approval capability. A decided escalation blocks
delivery until a later plan revision event.

## Cycle close

Cycle close requires an exact approval capability, archives the current run and
event files under `.goodtime/archive/`, and appends a terminal CycleClosed event.
A closed run cannot mutate or deliver.

## Cycle renew

`gts cycle renew` starts the next Run in the same workspace; the CLI issues and
consumes the exact renewal capability in one process. Broker and OpenCode expose
separate challenge and renew calls with explicit token/details. Renewal requires a single-use capability bound to the actor, closed Run, new Run id, tree,
and archive hashes. The terminal close event and exact archived declaration/event
prefix are verified before `commit_expected_checked` replaces the live state. Missing,
truncated, symlinked, or changed archives fail closed.

## Idempotency

Pass `--operation-id ID` to retryable commands. Identical actor/body sequences
return the original events. Reusing an id for a different payload is rejected.
Declaration mutations also record an operation event and cannot apply twice.
