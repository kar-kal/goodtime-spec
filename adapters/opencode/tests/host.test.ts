import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { mkdtemp, mkdir, readFile, realpath, rm, symlink, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import test from "node:test"
import type { Context } from "@opencode/plugin/promise/plugin"
import { OpenCodeHost, childMetadata } from "../src/host.js"
import type { ActorIdentity, BrokerRuntime } from "../src/runtime.js"

const meta: ActorIdentity = { role: "meta", session: "meta-1" }
const options = { workspace: "/workspace", agents: { object: "build", review: "review" }, allowEvidence: false }

function fakeContext(session: unknown, messages: unknown[] = []): Context {
  return {
    permission: { assert: async () => {} },
    session: {
      get: async () => session,
      context: async () => messages,
    },
  } as unknown as Context
}

test("child metadata requires a complete role-consistent worker binding", () => {
  assert.equal(childMetadata({ metadata: { gts: { protocol: 1, role: "object" } } }), undefined)
  const review = { protocol: 1, role: "review", workspace: "/w", node: "N-001", runId: "001-demo", round: 1, attestation: "a" }
  assert.equal(childMetadata({ metadata: { gts: review } })?.role, "review")
  assert.equal(childMetadata({ metadata: { gts: { ...review, attestation: null } } }), undefined)
  assert.equal(childMetadata({ metadata: { gts: { ...review, role: "object" } } }), undefined)
})

test("object cannot attest a review", async () => {
  const root = await mkdtemp(join(tmpdir(), "gts-opencode-"))
  try {
    const host = new OpenCodeHost(fakeContext({}), {} as BrokerRuntime, { ...options, workspace: root })
    await assert.rejects(() => host.attestReport({ role: "object", session: "object-1" }, "N-001", 1, "PASS", "reviews/N-001.md"), /review actor/)
  } finally { await rm(root, { recursive: true, force: true }) }
})

test("review attestation verifies registered child binding, token, node, verdict, and exact hash", async () => {
  const root = await mkdtemp(join(tmpdir(), "gts-opencode-"))
  try {
    await mkdir(join(root, "reviews"))
    const workspace = await realpath(root)
    const alias = join(root, "workspace-alias")
    await symlink(root, alias, "dir")
    const session = { id: "review-1", parentID: "meta-1", agent: "review", location: { directory: alias }, metadata: { gts: { protocol: 1, role: "review", workspace, node: "N-001", runId: "001-demo", round: 1, attestation: "attestation-token" } } }
    const runtime = {
      invoke: async () => ({ run: "001-demo" }),
      spawn: async () => ({ node: "N-001", round: 1 }),
    } as unknown as BrokerRuntime
    const ctx = fakeContext(session) as unknown as {
      permission: Context["permission"]
      session: {
        get: () => Promise<unknown>
        context: () => Promise<unknown[]>
        create: (input: unknown) => Promise<{ id: string }>
        update: (input: unknown) => Promise<void>
        prompt: (input: unknown) => Promise<void>
      }
    }
    ctx.session.create = async (input) => {
      const value = input as { metadata?: { gts?: unknown } }
      assert.equal(value.metadata, undefined)
      return { id: "review-1" }
    }
    ctx.session.update = async (input) => {
      const value = input as { metadata: { gts: unknown } }
      session.metadata.gts = value.metadata.gts as typeof session.metadata.gts
    }
    let prompted = false
    ctx.session.prompt = async () => { prompted = true }
    const host = new OpenCodeHost(ctx as unknown as Context, runtime, { ...options, workspace })
    const spawned = await host.spawn(meta, "review", "Review N-001", "N-001", "spawn-1")
    assert.equal(spawned.round, 1)
    assert.equal(prompted, true)
    const text = "节点: N-001\n结论: PASS\n" + session.metadata.gts.attestation + "\n"
    await writeFile(join(root, "reviews/N-001.md"), text)
    const attested = await host.attestReport({ role: "review", session: "review-1" }, "N-001", 1, "PASS", "reviews/N-001.md")
    assert.equal(attested.report, "reviews/N-001.md")
    assert.equal(attested.sha256, createHash("sha256").update(text).digest("hex"))
    session.metadata.gts.role = "object"
    await assert.rejects(() => host.resolveWorker(session), /binding/)
  } finally { await rm(root, { recursive: true, force: true }) }
})

test("cancel interrupts the platform child and cancels its broker binding", async () => {
  const root = await mkdtemp(join(tmpdir(), "gts-opencode-"))
  try {
    const session = { id: "object-1", parentID: "meta-1", agent: "build", location: { directory: root }, metadata: { gts: undefined as unknown } }
    let interrupted = ""
    let cancelled: unknown[] = []
    let cancelCalls = 0
    let creates = 0
    const runtime = {
      invoke: async () => ({ run: "001-demo" }),
      spawn: async () => ({ node: "N-001", round: 1 }),
      cancel: async (...args: unknown[]) => { cancelCalls += 1; cancelled = args; return { status: "cancelled" } },
    } as unknown as BrokerRuntime
    const ctx = fakeContext(session) as unknown as {
      permission: Context["permission"]
      session: {
        get: () => Promise<unknown>
        create: (input: unknown) => Promise<{ id: string }>
        update: (input: unknown) => Promise<void>
        prompt: (input: unknown) => Promise<void>
        interrupt: (input: unknown) => Promise<void>
      }
    }
    ctx.session.create = async () => ({ id: "object-" + (++creates) })
    ctx.session.update = async (input) => {
      const value = input as { metadata: { gts: unknown } }
      session.metadata.gts = value.metadata.gts
    }
    ctx.session.prompt = async () => {}
    ctx.session.interrupt = async (input) => { interrupted = (input as { sessionID: string }).sessionID }
    const host = new OpenCodeHost(ctx as unknown as Context, runtime, { ...options, workspace: root })
    await host.spawn(meta, "object", "Write N-001", "N-001", "spawn-1")
    assert.deepEqual(await host.cancel(meta, "object-1", "operator cancelled", "cancel-1"), { status: "cancelled" })
    assert.equal(interrupted, "object-1")
    assert.deepEqual(cancelled, [meta, "object-1", "operator cancelled", "cancel-1"])
    await assert.rejects(() => host.wait(meta, "object-1"), /not registered/)
    await host.spawn(meta, "object", "Write N-001 again", "N-001", "spawn-2")
    await host.close()
    await host.close()
    assert.equal(interrupted, "object-2")
    assert.equal(cancelCalls, 2)
    assert.deepEqual(cancelled, [meta, "object-2", "plugin shutdown", undefined, 1_000])
  } finally { await rm(root, { recursive: true, force: true }) }
})

test("approval requires a later explicit user message and exact pending challenge", async () => {
  const root = await mkdtemp(join(tmpdir(), "gts-opencode-"))
  try {
    const now = Date.now()
    const messages = [
      { type: "user", text: "approve token-1", time: { created: now - 10 } },
      { type: "synthetic", text: "approve token-1", time: { created: now - 5 } },
      { type: "user", text: "do not approve token-1", time: { created: now } },
    ]
    const ctx = fakeContext({}, messages) as unknown as {
      permission: Context["permission"]
      session: {
        get: () => Promise<unknown>
        context: () => Promise<unknown[]>
        synthetic: (input: unknown) => Promise<void>
      }
    }
    ctx.session.synthetic = async () => {}
    let challengeActor: ActorIdentity | undefined
    let approveActor: ActorIdentity | undefined
    const runtime = {
      approvalChallenge: async (actor: ActorIdentity) => { challengeActor = actor; return { token: "token-1", details: "gate:G-1:deploy:prod", tree_sha256: "tree" } },
      approve: async (actor: ActorIdentity) => { approveActor = actor; return { approved: true } },
    } as unknown as BrokerRuntime
    const host = new OpenCodeHost(ctx as unknown as Context, runtime, { ...options, workspace: root })
    await host.requestApproval(meta, "G-1", "challenge-1")
    assert.deepEqual(challengeActor, { role: "operator", session: "opencode-user:meta-1" })
    await assert.rejects(() => host.approve(meta, "G-1", "token-1", "approve-1"), /later explicit user message/)
    messages.push({ type: "user", text: "approve token-1", time: { created: Date.now() + 10 } })
    assert.deepEqual(await host.approve(meta, "G-1", "token-1", "approve-1"), { approved: true })
    assert.deepEqual(approveActor, challengeActor)
    assert.deepEqual(await host.approve(meta, "G-1", "token-1", "approve-1"), { approved: true })
    await assert.rejects(() => host.approve(meta, "G-1", "token-1", "approve-2"), /another operation/)
  } finally { await rm(root, { recursive: true, force: true }) }
})

test("evidence capability is opt-in", () => {
  assert.deepEqual(new OpenCodeHost(fakeContext({}), {} as BrokerRuntime, options).capabilities(), ["host.sessions", "host.notifications", "host.approvals", "host.worktree", "app.commands"])
  assert.equal(new OpenCodeHost(fakeContext({}), {} as BrokerRuntime, { ...options, allowEvidence: true }).capabilities().includes("app.evidence"), true)
})
