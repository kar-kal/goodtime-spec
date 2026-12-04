# ADR-0087: Worker, journal, and audit observability

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

`gts doctor` reported authority state, artifact trash, and evidence problems,
but a remote worker's pool and control-channel health were invisible. The worker
journal had no read-only status path, and there was no structured audit export
for operators or external review.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add runner health to the test port, journal status to the runtime, and an audit report | Observable execution, readable journal state, reproducible audit file | More public report types and a file-writing command | Chosen |
| Print raw files and logs only | No API surface | No stable operational signal | Rejected |
| Add a metrics server now | Live monitoring | Deployment and transport policy belong to later gates | Deferred |
| Sign audit exports in this slice | Stronger integrity | Key management and verification policy need design | Deferred |

## Decision

1. Add `RunnerHealthReport` to the kernel test port with a default `None`.
   `RemoteTestRunner` reports active/idle/max workers, active/queued requests,
   and control-channel required/connected/version.
2. Include runner health in `doctor().info.worker`; warn when a required control
   channel is disconnected.
3. Move the durable journal into `gts_runtime::journal` and expose:
   - `JournalConfig` with the open/compaction limits.
   - `JournalStatus` with response, started, expired, temporary, and byte
     counts plus oldest/newest response ids.
   - read-only `status(&config)` that does not compact or mutate the journal.
4. Add `gts journal --dir <path>` (or the global `--worker-journal`) to print
   `JournalStatus`.
5. Add `AuditReport` with:
   - run id, status, event head, tree digest, check status;
   - compact event entries (seq, time, actor, kind, operation id);
   - operation ids, actor counts, artifact hashes, invalid artifacts;
   - worker health and check warnings.
6. Add `gts audit [--output <path>]`; an output path is written with
   `create_new` and fsync, and `--worker-journal` appends journal status.

## Assumptions

- A1: Health and journal status are point-in-time snapshots.
- A2: Audit exports may contain paths and hashes but no secret key material.
- A3: Audit files are unsigned in this slice; bundle signatures cover evidence.

## Consequences

- Positive: Operators can see worker pool and control state from doctor.
- Positive: The journal can be inspected without opening or mutating it.
- Positive: Audit exports give reviewers a compact, stable JSON view.
- Negative: No metrics history or alerting.
- Negative: Audit exports are not independently signed.
- Negative: A remote journal requires a reachable filesystem or future service.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Journal status reports durable, started, expired, and temporary entries | Runtime integration test | `journal_status_reports_durable_entries_and_limits` | PASS |
| V-2 | Doctor exposes runner health and control warnings | Kernel integration test | `doctor_exposes_runner_health_and_control_warnings` | PASS |
| V-3 | Audit summary includes events, actors, operations, and artifacts | Kernel integration test | `audit_report_summarizes_actors_operations_and_artifacts` | PASS |
| V-4 | CLI audit and journal commands expose the reports | CLI integration test | `audit_and_journal_commands_export_observability` | PASS |
| V-5 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Metrics history, alerting, or a live worker health endpoint.
- Remote journal access or a journal service.
- Signed audit exports and retention policy.
- Multi-run or multi-tenant audit aggregation.

## Rollback

Remove the health port method, journal status API and command, and audit report
and command. Journal files and evidence bundles remain compatible.
