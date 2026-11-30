# ADR-0043: Platform-delegated capabilities and OpenCode parity

- Status: accepted
- Date: 2026-12-01
- Validation: PASS

## Context

`gts-app` now provides `federate`, `snapshot`, `effect.prepare`/`execute`,
`worktree.allocate`/`reconcile`, and `report.proof`, but `gts-broker` and the
reference `adapters/opencode` plugin do not yet expose them. Furthermore,
platform-delegated sandbox execution and external snapshot collection need
explicit broker capability negotiation (`host.sandbox`, `host.collector`) so
hosts lacking those capabilities fail closed.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Negotiate `host.sandbox` / `host.collector` in `gts-broker` and expose new primitives via thin OpenCode tools | Reuses platform sandboxes and collectors while keeping policy and event ledger in Rust core | Small additions to `gts-broker` and `adapters/opencode/src/tools.ts` | Chosen |
| Bundle HTTP crawlers and container runtimes inside `gts` Rust crates | Self-contained | Bloats binary, adds supply-chain surface, duplicates host capabilities | Rejected |
| Leave new primitives CLI-only without broker/adapter parity | Zero adapter changes | Host platforms cannot invoke `effect`, `worktree`, `snapshot`, `federate`, or `report.proof` | Rejected |

## Decision

1. Add `CAP_HOST_SANDBOX` (`"host.sandbox"`) and `CAP_HOST_COLLECTOR`
   (`"host.collector"`) to `gts-broker`:
   - `effect.execute` in `app.invoke` requires `CAP_HOST_SANDBOX` when
     `sandbox_delegated: true` is requested, failing closed (`-32003`) if not
     negotiated;
   - `snapshot` in `app.invoke` requires `CAP_HOST_COLLECTOR` when
     `collector_delegated: true` is requested, failing closed (`-32003`) if not
     negotiated.
2. Route `federate`, `snapshot`, `effect.prepare`, `effect.execute`,
   `worktree.allocate`, `worktree.reconcile`, and `report.proof` through
   `gts-broker::Broker::invoke_app`.
3. Expose matching thin policy-free tools in `adapters/opencode/src/tools.ts`
   (including `kind: "research" | "operation"` on `init` / `cycle_renew`),
   gated by `allowEvidence` where execution side effects apply.

## Assumptions

- A1: Host adapters remain thin wrappers that never override role or approval checks enforced by `gts-broker` and `gts-app`.
- A2: Local CLI execution remains first-class without requiring the broker.

## Consequences

- Positive: external agent platforms can leverage `goodtime-spec`'s full Gate 6-8 primitives while keeping all policy in Rust.
- Positive: unnegotiated sandbox or collector delegation fails closed.
- Negative: `adapters/opencode` exposes additional tool definitions when loaded.
- Risk: host-side sandbox enforcement relies on the host platform honoring its negotiated `host.sandbox` claim.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | `gts-broker` enforces `host.sandbox`/`host.collector` and routes all new primitives | Rust unit tests | `gts-broker` tests (10/10) | PASS |
| V-2 | `Object` cannot execute `effect.execute`, `snapshot`, `federate`, or `worktree.*` through broker | Negative tests | `gts-broker` & app tests | PASS |
| V-3 | `adapters/opencode` typechecks and passes unit tests with updated tool specs | Adapter tests | `npm run typecheck` & `npm test` (14/14) | PASS |
| V-4 | Full workspace verification remains green | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Host platforms require streaming stdout/stderr callbacks for delegated sandbox execution.
- Additional reference adapters are added beyond OpenCode.

## Rollback

Remove `CAP_HOST_SANDBOX`, `CAP_HOST_COLLECTOR`, the new `invoke_app` routes,
and the corresponding `ToolSpec` entries in `adapters/opencode/src/tools.ts`.
