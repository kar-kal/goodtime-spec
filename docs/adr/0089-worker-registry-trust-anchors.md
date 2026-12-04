# ADR-0089: Worker registry and authority trust anchors

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

Worker grants were verified only as self-signed objects. A trusted bundle
verification with a known authority key could still accept a grant issued by an
unrelated key, and the runtime trusted whatever grant set its builder received.
There was no inventory of principals, trust anchors, rotation history, or
revocation state, and no stable payload for distributing the active worker set.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Derive a registry from events and require trusted grant issuers | Keeps events as the source of truth; enforces the run authority and rotations | Adds report types and issuer checks | Chosen |
| Add a separate mutable registry file | Fast lookup | Duplicates state and needs its own transaction/recovery | Rejected |
| Introduce a CA or SSO trust service now | Stronger identity | Deployment and credential policy belong to later work | Deferred |
| Keep self-signed grants | No change | A trusted verification can accept a foreign issuer | Rejected |

## Decision

1. Add `verify_worker_grant_trusted(grant, trusted_issuers)` to identity.
2. `App::worker_grants` verifies each grant against the local authority key and
   the recorded rotation history; grants issued before a rotation remain valid,
   grants by an unrelated issuer are rejected.
3. `gts-verify` checks grant issuers when it has a trusted anchor:
   - an expected authority key supplied by the caller, or
   - a self-declared authority chain reconstructed from rotations.
   An issuer that is not in the chain, or a pre-rotation issuer used after its
   rotation time, adds a problem and can set `authority_ok` to false.
4. Add `WorkerRegistryReport`:
   - current authority public key and rotation entries with event sequence;
   - one entry per enrolled worker with principal, key, actions, run/node
     scope, issued/expires times, active/expired/revoked status, and
     enrollment/revocation sequences and reason;
   - `active_grants` as the distribution payload for control channels.
5. Add `gts workers` to print the registry.
6. Revocation removes the grant from `active_grants` and `worker_grants` while
   retaining its audit entry in the registry.

## Assumptions

- A1: The event log is the authoritative registry; no separate principal file.
- A2: A grant's `issued_at` is trustworthy for rotation-window checks.
- A3: Bundles verified without a trusted authority remain self-declared and
  report `authority_ok: None`.

## Consequences

- Positive: A trusted verifier rejects grants from foreign issuers.
- Positive: Revocation and rotation history are visible in one report.
- Positive: Control-channel distribution has an explicit active-grant payload.
- Negative: No CA, SSO, or hardware-backed identity yet.
- Negative: Multiple runs still use separate registry views.
- Negative: A compromised authority key still controls its own registry.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A grant issuer must be in the trusted set | Identity unit test | `worker_grant_issuer_must_be_trusted` | PASS |
| V-2 | Registry exposes anchors, rotation, active workers, and revocation | Kernel integration test | `worker_registry_reports_trust_anchors_and_revocation` | PASS |
| V-3 | Trusted verification rejects a foreign grant issuer | Verifier integration test | `untrusted_authority_fails_worker_grant_verification` | PASS |
| V-4 | The CLI exposes the registry | CLI integration test | `audit_and_journal_commands_export_observability` | PASS |
| V-5 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- A CA, SSO, or hardware-backed principal registry.
- Cross-run or multi-tenant registry aggregation.
- Network distribution and acknowledgement of registry updates.
- Compromised-authority recovery and re-enrollment.

## Rollback

Remove the trusted issuer checks, registry report, and `gts workers` command.
Grants, events, and bundles remain compatible.
