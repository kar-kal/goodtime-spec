# Host protocol and broker

## Architecture

The Rust core remains embeddable through `gts-port` traits. External-language
platforms use the optional `gts-broker` over stdio. Plugins provide platform
capabilities; they never own workflow or evidence policy.

## Transport

- Protocol: `goodtime-spec.host/v1`
- Framing: one UTF-8 JSON value per newline
- Maximum frame: 1 MiB
- Duplicate object keys: rejected
- Stdout: protocol frames only
- Request ids: strictly increasing
- Logical mutations: optional `operation_id` with exact payload replay

## Initialization

The plugin sends its protocol version and capability list. The broker rejects
version mismatches and stores the negotiated capabilities. Calls without a
required capability fail closed.

## Methods

- `initialize`
- `spawn`
- `wait`
- `cancel`
- `notify`
- `approval.challenge`
- `approval.approve`

Spawn, wait, and cancel delegate to the application session projection. Approval
methods delegate to the application capability and approval policy.

## Trust boundary

The v1 broker and plugin are trusted local peers. Capability tokens are process-
local. This is not an OS sandbox, remote credential system, or signing boundary.
