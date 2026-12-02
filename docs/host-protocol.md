# Host protocol and broker

## Architecture

The Rust core remains embeddable through the `gts-kernel` port traits and the host protocol. External-language
platforms use the optional `gts-broker` over stdio. Plugins provide platform
capabilities; they never own workflow or evidence policy.

## Transport

- Transport owner: `gts-runtime` (`serve_plugin_host`)
- Protocol: `goodtime-spec.host/v1`
- Framing: one UTF-8 JSON value per newline
- Maximum frame: 1 MiB
- Duplicate object keys: rejected
- Stdout: protocol frames only
- Request ids: strictly increasing
- Logical mutations: optional `operation_id` with exact payload replay

## Initialization and capabilities

The plugin sends its protocol version and capability list. The broker rejects
version mismatches and stores the negotiated capabilities. Calls without a
required capability fail closed.

| Capability | Methods | Authority |
|---|---|---|
| `host.sessions` | `spawn`, `wait`, `cancel` | Platform child-session lifecycle |
| `host.notifications` | `notify` | Platform notification delivery |
| `host.approvals` | `approval.challenge`, `approval.approve` | Exact operator approval bridge |
| `host.worktree` | `worktree.allocate`, `worktree.sync`, `worktree.reconcile`; `spawn.worktree` | Isolated worker worktrees |
| `host.capabilities` | `capability.issue`, `capability.revoke` | Durable delegated grants |
| `host.sandbox` | delegated `effect.execute` | Platform sandbox execution |
| `host.collector` | delegated `snapshot` | Platform snapshot collection |
| `app.commands` | `app.invoke` | Typed application command forwarding |
| `app.evidence` | evidence commands through `app.invoke` | Opt-in evidence execution |

## Methods

- `initialize`
- `spawn`
- `wait`
- `cancel`
- `notify`
- `approval.challenge`
- `approval.approve`
- `capability.issue`
- `capability.revoke`
- `app.invoke`

### Child sessions

`spawn` accepts `actor`, `session`, `node`, `parent`, and optional `role`.
The role is `object` or `review`; omitted roles default to `object` for v1
compatibility. The parent must match the spawning actor. The broker binds the
returned session to its role, node, round, and parent.

`wait` reads the projected session state. `cancel` requires the bound parent
and records a terminal cancellation. Object completion is recorded atomically
by `produce`; review completion is recorded atomically with the review event.
Terminal completion revokes the broker's child-session binding for new commands;
previously successful operation-id replays remain available.

### Application commands

`app.invoke` accepts:

```json
{
  "actor": { "role": "object", "session": "platform-child-1" },
  "command": "produce",
  "args": { "node": "N-001" },
  "operation_id": "platform-tool-call-1"
}
```

The broker validates the actor and negotiated capabilities, then delegates the
command to the authority kernel through the `gts-app` facade. Object and review actors must use a session registered by
`spawn`; node-bound commands must target that session's node. The broker does
not evaluate workflow or evidence rules itself.

### Work leases

Strict execution requires a signed work lease. A Meta or Operator issues it
through the same command path:

```json
{
  "actor": { "role": "meta", "session": "meta-1" },
  "command": "lease.issue",
  "args": {
    "node": "N-001",
    "worker": "worker@example",
    "worker_session": "platform-child-1",
    "worker_key": "-----BEGIN PUBLIC KEY-----...",
    "actions": ["start", "produce"],
    "ttl_seconds": 3600
  }
}
```

The worker signs a `WorkLeaseUse` proof with its private key outside the broker,
then passes both objects to the forwarded start command:

```json
{
  "actor": { "role": "object", "session": "platform-child-1" },
  "command": "start",
  "args": {
    "node": "N-001",
    "lease": { "schema": "goodtime-spec/work-lease/v1", "...": "..." },
    "lease_use": { "schema": "goodtime-spec/work-lease-use/v1", "...": "..." }
  }
}
```

`lease` and `lease_use` must be supplied together. The broker does not generate
or hold worker private keys and does not bypass `Action::IssueLease`.

`red`, `observe`, and `semantic.run` additionally require `app.evidence`.
Other commands require only `app.commands` and their normal application actor
permissions. Identical operation-id replays return the original response;
payload mismatches are rejected. `cycle.renewal.challenge` issues an exact meta/operator renewal challenge;
`cycle.renew` is meta/operator-only and requires its capability/details plus a
verified closed archive. `test.add` accepts optional positive
`timeout_secs`; omitted values use the application default.

A review command may include `report_sha256`. The adapter reads the report,
supplies the exact SHA-256 digest, and `gts-app` verifies the bytes before
committing the review and completing an external review session atomically.

### Approval and notification

Approval methods delegate to the application capability and approval policy.
The plugin must preserve the exact challenge details and bind approval to the
operator identity. `notify` only delivers a platform message; it cannot mutate
workflow state.

## Trust boundary

The v1 broker and plugin are trusted local peers. Capability tokens are process-
local. This is not an OS sandbox, remote credential system, or signing boundary.
