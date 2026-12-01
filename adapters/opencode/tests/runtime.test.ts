import assert from "node:assert/strict"
import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import test from "node:test"
import type { Context } from "@opencode/plugin/promise/plugin"
import { OpenCodeHost } from "../src/host.js"
import { BrokerRuntime } from "../src/runtime.js"
import { RuntimePool } from "../src/tools.js"

const binary = process.env.GTS_BINARY ?? resolve(import.meta.dirname, "../../../target/debug/gts")
const brokerTestOptions = { skip: !process.env.GTS_BINARY && !existsSync(binary) }

test("TypeScript runtime drives the real Rust broker", brokerTestOptions, async () => {
  const root = mkdtempSync(join(tmpdir(), "gts-runtime-"))
  const run = (args: string[]) => {
    const result = spawnSync(binary, ["--root", root, ...args], { encoding: "utf8" })
    assert.equal(result.status, 0, result.stderr)
  }
  run(["init", "--name", "demo", "--kind", "docs"])
  run(["req", "add", "--text", "The docs SHALL exist", "--actor", "meta", "--actor-session", "meta-1"])
  run(["node", "add", "--text", "Write docs", "--implements", "FR-001", "--actor", "meta", "--actor-session", "meta-1"])
  const runtime = await BrokerRuntime.start({ binary, workspace: root, capabilities: ["app.commands", "host.sessions"] })
  try {
    const meta = { role: "meta" as const, session: "meta-1" }
    const status = await runtime.invoke(meta, "status", {}) as { run: string }
    assert.equal(status.run, "001-demo")
    const added = await runtime.invoke(meta, "requirement.add", { text: "System SHALL second", priority: "P2" }, "req-2") as { id: string }
    assert.equal(added.id, "FR-002")
    const spawned = await runtime.spawn(meta, "object", "worker-1", "N-001", "meta-1", "spawn-1") as { status: string; round: number }
    assert.equal(spawned.status, "active")
    assert.equal(spawned.round, 1)
    const object = { role: "object" as const, session: "worker-1" }
    await runtime.invoke(object, "start", { node: "N-001" }, "start-1")
    writeFileSync(join(root, "GUIDE.md"), "# Guide\n")
    await runtime.invoke(object, "produce", { node: "N-001" }, "produce-1")
    assert.equal((await runtime.wait("worker-1") as { status: string }).status, "completed")

    const reviewSpawn = await runtime.spawn(meta, "review", "review-1", "N-001", "meta-1", "spawn-review-1") as { round: number }
    assert.equal(reviewSpawn.round, 1)
    mkdirSync(join(root, "reviews"))
    const report = "节点: N-001\n结论: PASS\nattestation-token\n"
    writeFileSync(join(root, "reviews/N-001.md"), report)
    const review = { role: "review" as const, session: "review-1" }
    await runtime.invoke(review, "review", {
      node: "N-001",
      verdict: "PASS",
      report: "reviews/N-001.md",
      report_sha256: createHash("sha256").update(report).digest("hex"),
    }, "review-1")
    assert.equal((await runtime.wait("review-1") as { status: string }).status, "completed")
    assert.equal((await runtime.invoke(meta, "status", {}) as { nodes: Record<string, string> }).nodes["N-001"], "passed")
  } finally {
    await runtime.close()
    rmSync(root, { recursive: true, force: true })
  }
})

test("adapter runtime negotiates worktree allocation with the real broker", brokerTestOptions, async () => {
  const root = mkdtempSync(join(tmpdir(), "gts-runtime-worktree-"))
  try {
    const git = (args: string[]) => {
      const result = spawnSync("git", args, { cwd: root, encoding: "utf8" })
      assert.equal(result.status, 0, result.stderr)
    }
    git(["init"])
    git(["config", "user.name", "Test"])
    git(["config", "user.email", "test@example.com"])
    writeFileSync(join(root, "README.md"), "# base\n")
    git(["add", "README.md"])
    git(["commit", "-m", "init"])

    const run = (args: string[]) => {
      const result = spawnSync(binary, ["--root", root, ...args], { encoding: "utf8" })
      assert.equal(result.status, 0, result.stderr)
    }
    run(["init", "--name", "worktree", "--kind", "docs"])
    run(["req", "add", "--text", "Worktree SHALL allocate", "--actor", "meta", "--actor-session", "meta-1"])
    run(["node", "add", "--text", "Write", "--implements", "FR-001", "--actor", "meta", "--actor-session", "meta-1"])

    const pool = new RuntimePool({} as Context, {
      binary,
      workspace: root,
      metaAgent: "build",
      agents: { object: "build", review: "review" },
      allowEvidence: false,
    })
    try {
      const { runtime } = await pool.entry()
      const allocated = await runtime.invoke(
        { role: "meta" as const, session: "meta-1" },
        "worktree.allocate",
        { node: "N-001", session: "worker-1" },
        "wt-1",
      ) as { node: string }
      assert.equal(allocated.node, "N-001")
      assert.equal(existsSync(join(root, ".goodtime/worktrees/N-001-worker-1")), true)
    } finally {
      await pool.close()
    }
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
})

test("OpenCode host approval uses one exact operator identity with the real broker", brokerTestOptions, async () => {
  const root = mkdtempSync(join(tmpdir(), "gts-runtime-approval-"))
  const runtime = await BrokerRuntime.start({ binary, workspace: root, capabilities: ["app.commands", "host.approvals"] })
  try {
    const meta = { role: "meta" as const, session: "meta-1" }
    await runtime.invoke(meta, "init", { name: "approval-demo", kind: "docs", profile: "standard" }, "init-1")
    await runtime.invoke(meta, "requirement.add", { text: "The guide SHALL exist" }, "req-1")
    await runtime.invoke(meta, "node.add", { text: "Write guide", implements: ["FR-001"], artifact: "GUIDE.md" }, "node-1")
    await runtime.invoke(meta, "gate.add", { node: "N-001", operation: "deploy", scope: "prod" }, "gate-1")
    const messages: Array<{ type: string; text?: string; time?: { created: number } }> = []
    const ctx = {
      session: {
        context: async () => messages,
        synthetic: async () => {},
      },
    } as unknown as Context
    const host = new OpenCodeHost(ctx, runtime, { workspace: root, agents: { object: "build", review: "review" }, allowEvidence: false })
    const challenge = await host.requestApproval(meta, "G-001", "challenge-1")
    await assert.rejects(() => host.approve(meta, "G-001", challenge.token, "approve-1"), /later explicit user message/)
    messages.push({ type: "user", text: "approve " + challenge.token, time: { created: Date.now() + 10 } })
    assert.deepEqual(await host.approve(meta, "G-001", challenge.token, "approve-1"), { gate: "G-001", approved: true })
    assert.match(readFileSync(join(root, ".goodtime/events.ndjson"), "utf8"), /"type":"approved"/)
  } finally {
    await runtime.close()
    rmSync(root, { recursive: true, force: true })
  }
})
