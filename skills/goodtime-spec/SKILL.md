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

Before any declaration or state change, verify the release tools are installed:

```bash
gts --version
gts-verify --version
gts-identity --version
```

- If `gts` is missing, **stop immediately** and ask the user to install the
  release (`install.sh`, or `cargo install --path crates/gts-cli` from source).
- `gts-verify` is required for independent verification; `gts-identity` is
  required for signed review claims (Strict profiles).
- Never fall back silently to a prompt-only workflow when the runtime is
  missing; state that the run is not verifiable.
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
3. Export and independently verify the bundle:
   - `gts export --output dist/bundle`
   - `gts export --output dist/bundle.tar.gz --compress`
   - `gts-verify dist/bundle --root .`
   - `gts-verify dist/bundle.tar.gz --root .`
   - Optional: `gts checkpoint create --output dist/checkpoint.json`, then
     `gts-verify ... --checkpoint dist/checkpoint.json`
   - `gts sign-bundle` / `gts verify-bundle` are the in-runtime variants; prefer
     `gts-verify` for the independent check.

## 3. Signed Review and Independent Verification

Strict profiles can require a signed review attestation:

```bash
gts-identity keygen --private review.pk8.pem --public review.spki.pem
# Build a claim JSON with the report and tree hashes, then:
gts-identity sign-review --key review.pk8.pem --claim claim.json --out review.json
gts review N-001 --verdict pass --report reviews/N-001.md \
  --attestation review.json --actor review --actor-session review-1
```

After delivery, verify the exported bundle outside the producing process:

```bash
gts-verify dist/bundle --root .
```

For checkpoints and witnesses, see `gts checkpoint create/verify/witness`.

## 4. Lifecycle & Recovery

- Escalations & revisions: `gts escalate`, `gts escalation resolve`, `gts plan revise`
- Session control: `gts session cancel`, `gts session timeout`
- Post-delivery changes or next milestone: `gts reopen`, `gts cycle close`, `gts cycle renew`
- Policy, scope, and artifact GC: `gts policy set`, `gts scope set`, `gts artifact plan`, `gts artifact prune`

## 5. Worker and Authority Commands

Only use these when the run explicitly needs a worker or multi-run authority:

- `gts worker enroll/revoke`
- `gts workers`
- `gts lease issue/rotate/revoke`
- `gts authority create/list`
- `gts journal --dir <DIR>`
- `gts audit --output <PATH>`

Keep worker private keys out of the workspace and never put them in a bundle.

## 6. Reference

- Full subcommand flags and signatures: [references/commands.md](references/commands.md)
