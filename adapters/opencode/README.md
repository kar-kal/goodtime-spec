# goodtime-spec OpenCode adapter

An optional OpenCode V2 reference plugin for `goodtime-spec`. The TypeScript
adapter supplies platform capabilities only; the Rust broker and `gts-app`
retain authorization, idempotency, workflow, and evidence policy.

## Requirements

- OpenCode V2 (CLI validated with 2.4.2; plugin SDK 2.4.3).
- A built `gts` binary containing `plugin-host`.
- Node.js and npm for development.

## Configuration

The release installer places this adapter at
`~/.agents/skills/goodtime-spec/opencode`. Source checkouts can point at
`/absolute/path/to/goodtime-spec/adapters/opencode` instead. Define the review
agent explicitly; OpenCode does not provide a built-in `review` agent.

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "plugins": [
    {
      "package": "/absolute/path/to/goodtime-spec/adapters/opencode",
      "options": {
        "binary": "/absolute/path/to/goodtime-spec/target/debug/gts",
        "workspace": "/absolute/path/to/project",
        "agents": { "meta": "build", "object": "build", "review": "review" },
        "allowEvidence": false
      }
    }
  ],
  "agents": {
    "review": {
      "description": "Review produced artifacts without changing them",
      "mode": "subagent"
    }
  }
}
```

The plugin exposes `gts` tools through OpenCode Code Mode as `tools.gts.*`,
including meta/operator-only `cycle_renewal_challenge` and exact-capability
`cycle_renew` for an archived closed Run.
Test declarations accept optional `timeout_secs`; the Rust default is 600 seconds.
Effect plans accept an optional `timeout_secs` and default to 600 seconds.
The adapter negotiates `host.worktree` so `worktree_allocate`, `worktree_sync`,
and `worktree_reconcile` are reachable through the broker. `lease_issue` and the
optional `lease` / `lease_use` arguments on `start` forward signed work leases;
the adapter never generates or holds worker private keys.
Evidence execution tools (`red`, `observe`, and `semantic_run`) are absent
unless `allowEvidence` is explicitly true. Worker permissions deny edits to
`.goodtime/`, prevent object workers from editing review reports, and prevent
review workers from editing project artifacts.

## Development

```bash
cargo build -p goodtime-spec
npm ci
npm run typecheck
npm test
```

The live suite is opt-in because it starts a private OpenCode server. It uses a
temporary workspace and a local OpenAI-compatible mock provider, so it makes no
external model calls:

```bash
npm run test:live
```

See `../../docs/host-protocol.md` and `../../docs/adr/0027-opencode-adapter.md`
for the protocol and architecture decision. Dependency audit results and risk
acceptance are recorded in [`SECURITY.md`](SECURITY.md).
