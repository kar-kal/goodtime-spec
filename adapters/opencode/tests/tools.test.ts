import assert from "node:assert/strict"
import test from "node:test"
import type { Context } from "@opencode/plugin/promise/plugin"
import type { ToolContext, ToolEditor } from "@opencode/plugin/promise/tool"
import { BrokerRuntime } from "../src/runtime.js"
import { RuntimePool, registerTools, type RuntimeOptions } from "../src/tools.js"

const options: RuntimeOptions = {
  binary: "unused",
  workspace: "/workspace",
  metaAgent: "build",
  agents: { object: "build", review: "review" },
  allowEvidence: false,
}

function editorContext() {
  const names: string[] = []
  const tools: Array<{ name: string; input: { properties: Record<string, { type: string; minimum?: number }> } }> = []
  let disposed = 0
  const editor = {
    namespace: () => {},
    add: (tool: { name: string; input: { properties: Record<string, { type: string; minimum?: number }> } }) => { names.push(tool.name); tools.push(tool) },
  } as unknown as ToolEditor
  const ctx = {
    tool: {
      transform: async (callback: (value: ToolEditor) => void) => {
        callback(editor)
        return { dispose: async () => { disposed += 1 } }
      },
    },
  } as unknown as Context
  return { ctx, names, tools, disposed: () => disposed }
}

test("evidence execution tools are absent by default and present only by opt-in", async () => {
  const normal = editorContext()
  const normalHandle = await registerTools(normal.ctx, options)
  assert.equal(normal.names.includes("observe"), false)
  assert.equal(normal.names.includes("red"), false)
  assert.equal(normal.names.includes("semantic_run"), false)
  assert.equal(normal.names.includes("semantic_record"), true)
  assert.equal(normal.names.includes("cycle_renewal_challenge"), true)
  assert.equal(normal.names.includes("cycle_renew"), true)
  assert.equal(normal.names.includes("worktree_allocate"), true)
  assert.equal(normal.names.includes("worktree_sync"), true)
  assert.equal(normal.names.includes("worktree_reconcile"), true)
  assert.equal(normal.names.includes("federate"), true)
  assert.equal(normal.names.includes("snapshot"), true)
  assert.equal(normal.names.includes("effect_prepare"), true)
  assert.equal(normal.names.includes("effect_execute"), false)
  assert.equal(normal.names.includes("report_proof"), true)
  assert.deepEqual(normal.tools.find((tool) => tool.name === "worktree_reconcile")?.input.properties.strategy, { type: "string", enum: ["manual", "ours", "theirs"] })
  assert.deepEqual(normal.tools.find((tool) => tool.name === "test_add")?.input.properties.timeout_secs, { type: "integer", minimum: 1 })
  assert.deepEqual(normal.tools.find((tool) => tool.name === "lease_issue")?.input.properties.ttl_seconds, { type: "integer", minimum: 1 })
  assert.deepEqual(normal.tools.find((tool) => tool.name === "start")?.input.properties.lease, { type: "object" })
  await normalHandle.close()
  assert.equal(normal.disposed(), 1)

  const enabled = editorContext()
  await registerTools(enabled.ctx, { ...options, allowEvidence: true })
  assert.equal(enabled.names.includes("observe"), true)
  assert.equal(enabled.names.includes("red"), true)
  assert.equal(enabled.names.includes("semantic_run"), true)
  assert.equal(enabled.names.includes("effect_execute"), true)
})

test("runtime pool negotiates the worktree capability", async () => {
  const original = BrokerRuntime.start
  let capabilities: string[] = []
  BrokerRuntime.start = async (startOptions) => {
    capabilities = startOptions.capabilities
    return { close: async () => {} } as unknown as BrokerRuntime
  }
  try {
    const pool = new RuntimePool({} as Context, options)
    await pool.entry()
    assert.ok(capabilities.includes("host.worktree"), "worktree capability missing: " + capabilities.join(","))
    await pool.close()
  } finally {
    BrokerRuntime.start = original
  }
})

test("runtime pool starts lazily once and closes idempotently", async () => {
  const original = BrokerRuntime.start
  let starts = 0
  let closes = 0
  BrokerRuntime.start = async () => {
    starts += 1
    return { close: async () => { closes += 1 } } as unknown as BrokerRuntime
  }
  try {
    const pool = new RuntimePool({} as Context, options)
    assert.equal(starts, 0)
    const [first, second] = await Promise.all([pool.entry(), pool.entry()])
    assert.strictEqual(first, second)
    assert.equal(starts, 1)
    await pool.close()
    await pool.close()
    assert.equal(closes, 1)
    await assert.rejects(() => pool.entry(), /closing/)
  } finally {
    BrokerRuntime.start = original
  }
})

test("runtime pool close waits for a pending broker and rejects new entries", async () => {
  const original = BrokerRuntime.start
  let resolveStart: ((runtime: BrokerRuntime) => void) | undefined
  let closes = 0
  BrokerRuntime.start = async () => await new Promise<BrokerRuntime>((resolve) => { resolveStart = resolve })
  try {
    const pool = new RuntimePool({} as Context, options)
    const pending = pool.entry()
    const closing = pool.close()
    await assert.rejects(() => pool.entry(), /closing/)
    resolveStart!({ close: async () => { closes += 1 } } as unknown as BrokerRuntime)
    await pending
    await closing
    assert.equal(closes, 1)
  } finally {
    BrokerRuntime.start = original
  }
})

test("tool disposal failure still closes the runtime pool", async () => {
  const original = BrokerRuntime.start
  let closes = 0
  BrokerRuntime.start = async () => ({ close: async () => { closes += 1 } } as unknown as BrokerRuntime)
  try {
    let execute: ((input: Record<string, unknown>, context: ToolContext) => Promise<{ content: string }>) | undefined
    const editor = {
      namespace: () => {},
      add: (tool: { execute: typeof execute }) => { execute ??= tool.execute },
    } as unknown as ToolEditor
    const ctx = {
      session: { get: async () => ({ location: { directory: process.cwd() } }) },
      tool: {
        transform: async (callback: (value: ToolEditor) => void) => {
          callback(editor)
          return { dispose: async () => { throw new Error("dispose failed") } }
        },
      },
    } as unknown as Context
    const handle = await registerTools(ctx, { ...options, workspace: process.cwd() })
    await assert.rejects(() => execute!({}, { sessionID: "meta-1", agent: "build", id: "call-1" } as ToolContext))
    await assert.rejects(() => handle.close(), /dispose failed/)
    assert.equal(closes, 1)
  } finally {
    BrokerRuntime.start = original
  }
})
