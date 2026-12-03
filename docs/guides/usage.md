# Usage and policy

This guide covers runtime policy, test bounds, evidence scope, state layout, and
diagnostics. For the full command surface, see
[`skills/goodtime-spec/references/commands.md`](../../skills/goodtime-spec/references/commands.md).

## Execution policy

Custom runners and external tests are denied by default. Trusted meta/operator
actors can enable them per run:

```bash
gts policy set allow-custom-runner true --actor meta --actor-session meta-1
gts policy set allow-external-tests true --actor meta --actor-session meta-1
gts policy set require-test-file false --actor meta --actor-session meta-1
```

Disabling a permission while existing bindings rely on it rejects the change
atomically.

## Test execution bounds

Each test declares a positive timeout in seconds; omitted values default to 600.

```bash
gts test add --text "bounded integration test" --node N-001 \
  --verifies FR-001 --runner custom --file tests/integration.py \
  --custom-argv '["python3","-m","pytest","tests/integration.py"]' \
  --timeout 120 --actor meta --actor-session meta-1
```

A timeout terminates the runner process tree and commits no red or observation
evidence. Interactive cancellation is not yet part of the test execution API.

## Evidence scope

Projects can narrow or extend evidence scope without overriding safety paths:

```bash
gts scope set --include '*.py,*.json' --exclude 'vendor/**' \
  --reinclude 'dist/generated.py' \
  --actor meta --actor-session meta-1
```

`.git`, `.goodtime`, lock files, and `reviews/` are always excluded. Changing
the effective file set makes existing evidence stale.

## State layout

- `.goodtime/run.nexus` is the declaration graph.
- `.goodtime/events.ndjson` is the hash-chained fact log.
- `.goodtime/.txn.json` is the durable transaction journal.
- `.goodtime.lock` is an advisory workspace lock.
- Node status is derived from workflow events.
- Test status is derived from observations.
- Evidence becomes stale when included project content changes.
- Delivered runs can refresh observations, semantic evidence, and review without
  reopening. Declaration changes require `gts reopen --reason ...`.

## Diagnostics and exit codes

```bash
gts report --json         # detailed evidence assessment; always exit 0
gts report --proof --json # causal proof chain
gts next --json           # next actions from the same assessment; always exit 0
gts doctor --json         # structural diagnosis; gate failures are warnings
gts check --json          # gate authority; exit 1 when blocked
```

| Code | Meaning |
|---:|---|
| 0 | success |
| 1 | data, policy, or gate rejection |
| 2 | CLI usage error |
| 3 | environment or runner startup failure |

## Specialized workflows

```bash
# Research / Operation external snapshot attestation
gts snapshot N-001 --file preflight.json --summary "preflight + rollback" \
  --actor review --actor-session review-1

# Federated signed upstream bundle attestation
gts federate N-001 --bundle upstream.tar.gz --public-key upstream.spki.pem \
  --actor review --actor-session review-1

# Parallel worker worktree isolation, conflict sync, and reconciliation
gts worktree allocate N-001 --session object-1 --actor meta --actor-session meta-1
gts worktree sync N-001 --session object-1 --actor meta --actor-session meta-1
gts worktree reconcile N-001 --session object-1 --strategy manual --actor meta --actor-session meta-1

# Two-phase Effect Proxy
gts effect prepare N-001 --argv '["sh","-c","true"]' --rollback "noop" \
  --actor object --actor-session object-1
gts effect execute EFF-001 --digest <SHA256> --gate G-001 \
  --actor operator --actor-session operator-1
```

See [`architecture.md`](../concepts/architecture.md) for the evidence and execution model,
and [`proof.md`](../concepts/proof.md) for bundles and offline verification.
