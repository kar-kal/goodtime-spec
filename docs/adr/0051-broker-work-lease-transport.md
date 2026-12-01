# ADR-0051: Broker work-lease issuance and leased strict starts

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

ADR-0050 added signed work leases to the local CLI, but platform workers enter
through `gts-broker` and `app.invoke`. The broker had no command to issue a lease
and `start` ignored lease arguments, so a Strict run started through a platform
could only fail closed. The execution plane was therefore local-only.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `lease.issue` and optional `lease` / `lease_use` arguments to the existing `app.invoke` start command | Reuses the validated app path; no new wire method; platform keeps signing the use proof | The broker forwards lease JSON objects rather than owning key material | Chosen |
| Add a dedicated `lease` wire method | Clearer method boundary | Duplicates app.invoke argument validation and operation replay handling | Rejected |
| Let `spawn` carry the lease | Fewer commands | Spawn happens before the start round is known; lease binding would be ambiguous | Rejected |
| Have the broker sign worker proofs | No worker key handling | The broker would impersonate workers; defeats principal separation | Rejected |

## Decision

1. Add the `lease.issue` application command. It accepts `node`, `worker`,
   `worker_session`, `worker_key`, optional `actions`, and optional
   `ttl_seconds`, and returns the signed `WorkLease`.
2. Extend the forwarded `start` command with optional `lease` and `lease_use`
   JSON objects. Both must be supplied together. The broker parses them into the
   typed `WorkLease` / `WorkLeaseUse` values and calls
   `App::start_with_lease`.
3. Keep lease issuance authorized by the application core; Meta or Operator is
   required and the broker does not bypass `Action::IssueLease`.
4. Do not let the broker generate or hold worker private keys. The platform
   worker, or its host, signs the use proof out of band.
5. Expose `lease_issue` and optional lease arguments in the OpenCode adapter tool
   schema while keeping the adapter policy-free.

## Assumptions

- A1: A platform worker can obtain a principal key pair and sign a use proof, or
  the host can do so on its behalf.
- A2: Forwarding typed lease JSON through `app.invoke` preserves operation-id
  payload replay semantics.
- A3: The local authority key remains the trust anchor; remote authority
  distribution is still external.

## Consequences

- Positive: Strict platform starts can carry the same signed lease as local CLI
  starts.
- Positive: The broker still delegates all authorization and evidence policy to
  `gts-app`.
- Positive: Lease issuance is available to platform orchestration without a new
  wire method.
- Negative: The host must transport lease and proof JSON, and the tool schema
  exposes opaque objects rather than a typed lease builder.
- Negative: Platform key custody and worker proof generation remain adapter
  responsibilities.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A Strict broker start without a lease fails closed | Broker test | `strict_broker_start_requires_a_signed_work_lease` | PASS |
| V-2 | A broker-issued lease and worker proof allow Strict start and produce | Broker test | `strict_broker_start_requires_a_signed_work_lease` | PASS |
| V-3 | The adapter exposes lease issuance and optional start lease arguments | TypeScript tool schema test | `evidence execution tools are absent by default and present only by opt-in` | PASS |
| V-4 | The workspace still passes Rust and TypeScript verification | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- The broker needs to sign use proofs on behalf of a worker.
- A remote authority service or lease revocation endpoint is introduced.
- The host protocol moves from opaque `app.invoke` args to typed lease frames.
- Platform workers need lease renewal during long-running nodes.

## Rollback

Remove `lease.issue` and the `lease` / `lease_use` start arguments from the
broker and adapter schemas. Strict platform starts then fail closed again until a
new lease transport exists. No event schema changes are required.
