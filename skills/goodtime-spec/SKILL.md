---
name: goodtime-spec
description: >
  Use when executing verifiable multi-step engineering, docs, research, or operational
  tasks governed by the native `gts` runtime (`goodtime-spec`). Enforces hash-chained
  facts, role separation, tree-bound evidence, counterexamples, effect proxies, and
  independent review. Do not use if `gts` is unavailable or for single-step Q&A.
version: 1.0
---

# goodtime-spec Native Runtime Skill

Drive the `gts` binary as the **single source of truth** for workflow and assurance state.

## 0. Preflight (Fail Closed)

Before any declaration or state change, verify `gts` is installed and runnable:

```bash
gts --version
```

- If `gts` is missing or exits non-zero, **stop immediately** and ask the user to install `gts` (`cargo install --path crates/gts-cli`) or fall back to a prompt-only workflow.
- **Never** maintain a `PLAN.md` status table or duplicate workflow state in Markdown. `run.nexus` owns declarations; `.goodtime/events.ndjson` owns facts; `reviews/*.md` are review artifacts only.

## 1. Roles and Hard Boundaries

| Role | Actor flag | Owns | Forbidden |
|---|---|---|---|
| `meta` | `--actor meta --actor-session meta-1` | Clarify, `gts init`, declarations, `gts worktree allocate/reconcile`, `gts next`, `gts check` | Producing code/artifacts, reviewing, approving gates, executing effects |
| `object` | `--actor object --actor-session object-1` | `gts start`, `gts produce`, `gts retry`, `gts effect prepare` | Self-review, `gts red`/`observe`/`semantic`/`snapshot`/`federate`, `gts approve`, `gts effect execute` |
| `review` | `--actor review --actor-session review-1` | `gts red`, `gts observe`, `gts semantic run/record/review/exempt`, `gts snapshot`, `gts federate`, writing `reviews/N-*.md`, `gts review` | Producing or editing task artifacts |
| `operator` | `--actor operator --actor-session operator-1` | `gts approve`, `gts effect execute`, `gts deliver`, `gts cycle close/renew` (only after explicit user confirmation) | Skipping `gts check`, executing unapproved or digest-mismatched effects |

- **Strict / Fragile Dual Review**: `strict` profile runs — and any node with a prior `Verdict::Fail` — require **two distinct** `review` sessions (`review-1`, `review-2`) passing on the current workspace tree.

## 2. Standard Execution Flow

### Phase 1 — Clarify & Declare (`meta`)

1. Clarify ambiguous goals, acceptance criteria, run kind (`code | docs | research | operation`), and profile (`light | standard | strict`).
2. Initialize and declare the run graph:
   - `gts init --name "<name>" --kind <kind> --profile <profile>`
   - `gts req add` + `gts req clarify`
   - `gts scenario add` (for `code` and `operation` runs, include at least one **counterexample / failure-boundary** scenario)
   - `gts node add`
   - `gts gate add` (mandatory for `operation` runs and high-risk side effects)
   - `gts delivery set`
3. For `code` runs, declare tests (`gts test add`) and have `review` capture pre-implementation red evidence first:
   - `gts red`

### Phase 2 — Isolated Production (`meta` + `object`)

- **Parallel nodes**: allocate isolated git worktrees inside `.goodtime/worktrees/` before dispatching workers:
  - `gts worktree allocate`
- **Worker execution**:
  - `gts start` -> implement in assigned workspace/worktree -> `gts produce`
  - For high-risk external side effects, `object` prepares an immutable plan with rollback hint instead of running the command directly:
    - `gts effect prepare`
- **Reconcile**: after committing worktree changes, `meta` merges and cleans up:
  - `gts worktree reconcile`

### Phase 3 — Assurance & Independent Review (`review`)

Run the kind-appropriate evidence commands on the current tree:
- **`code`**: `gts observe`, `gts semantic run` (or `gts semantic record`), `gts semantic review` for any survivors.
- **`docs`**: `gts semantic exempt`.
- **`research`**: `gts snapshot` (or `gts semantic exempt` if explicitly exempted).
- **`operation`**: `gts snapshot` (mandatory preflight/rollback snapshot).
- **Upstream signed bundles**: `gts federate`.

Write `reviews/<NODE>.md` covering acceptance evidence, root cause, strongest objection, and downstream impact, then record:
- `gts review`

### Phase 4 — Gate, Effect Execution & Delivery (`operator`)

1. Inspect readiness and causal proof chain:
   - `gts check`
   - `gts report --proof`
   - `gts next` / `gts doctor` / `gts status`
2. Obtain **explicit user confirmation** after presenting preflight/proof details, then execute:
   - `gts approve`
   - `gts effect execute` (exact prepared digest + approved gate)
   - `gts deliver`
3. Optionally export and sign an independently verifiable bundle:
   - `gts export --compress`
   - `gts sign-bundle`
   - `gts verify-bundle`

## 3. Lifecycle & Recovery

- Escalations & revisions: `gts escalate`, `gts escalation resolve`, `gts plan revise`
- Session control: `gts session cancel`, `gts session timeout`
- Post-delivery changes or next milestone: `gts reopen`, `gts cycle close`, `gts cycle renew`
- Policy, scope, migration, and artifact GC: `gts policy set`, `gts scope set`, `gts migrate`, `gts artifact plan`, `gts artifact prune`

## 4. Reference

- Full subcommand flags and signatures: [references/commands.md](references/commands.md)
