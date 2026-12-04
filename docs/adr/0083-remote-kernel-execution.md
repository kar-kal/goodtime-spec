# ADR-0083: Remote kernel test and effect execution

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

The remote runner, workspace handles, grant control, and receipts existed as
runtime pieces, but no test proved that the kernel could observe a test and
execute an effect through a remote workspace and then produce a bundle that
`gts-verify` accepts offline. Gate 10's exit evidence requires exactly that.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Compose `RemoteTestRunner` through `App::with_test_runner` and enroll its grant | Proves the real kernel path; offline receipt verification | Workspace sync is explicit at the composition boundary | Chosen |
| Test the worker protocol only | Smaller test | Does not prove kernel or bundle integration | Rejected |
| Add CLI remote-worker flags in this slice | User-visible configuration | Productization and policy decisions belong to Gate 13 | Deferred |
| Copy the remote workspace implicitly on every execution | Transparent | Uploads unrelated files and hides scope policy | Rejected |

## Decision

1. Enroll the worker with `App::enroll_worker` so the event log contains
   `WorkerEnrolled` before any remote evidence, and `gts-verify` can build its
   grant map offline.
2. Read the authority key material created by the kernel and give the runner
   the same authority and grant; the worker receives the authority public key.
3. Run the test through `App::observe` and the effect through
   `prepare_effect`/`approve`/`execute_effect` with a remote workspace handle.
4. Verify the effect wrote `applied.txt` only in the remote workspace.
5. Download the executed workspace files through the worker download contract
   and materialize them in the authority workspace before exporting the bundle,
   so the bundle carries the test fixture and effect output.
6. Export the bundle and require `gts-verify` to accept both worker receipts.
7. CLI remote-worker configuration remains deferred to productization.

## Assumptions

- A1: The authority is allowed to materialize downloaded remote workspace files.
- A2: The remote workspace is the source of truth for remote test/effect outputs.
- A3: Explicit download is acceptable until remote bundle destinations exist.

## Consequences

- Positive: Kernel test, effect, receipt, and bundle paths work with a remote
  workspace.
- Positive: Offline verification checks enrolled grants and both receipts.
- Positive: The test proves the effect ran remotely, not on the authority host.
- Negative: Workspace sync is manual at the composition boundary.
- Negative: No CLI flag or policy for choosing a remote worker yet.
- Negative: Large remote workspaces would need selective download.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Kernel test and effect run on a remote workspace | Runtime integration test | `kernel_test_and_effect_execute_on_a_remote_workspace_and_verify` | PASS |
| V-2 | Both receipts verify offline from the exported bundle | Same test | `gts_verify::Verifier::verify` with no problems | PASS |
| V-3 | The whole workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- CLI or service configuration for remote workers.
- Selective or streaming workspace synchronization.
- Remote bundle destinations and artifact retention.
- Multi-worker grant selection by worker key.

## Rollback

Remove the integration test and the associated Cargo dev-dependency. The
runtime and kernel APIs remain usable without the composition test.
