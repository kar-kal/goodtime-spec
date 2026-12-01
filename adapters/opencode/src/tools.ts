import { realpath } from "node:fs/promises"
import type { Context } from "@opencode/plugin/promise/plugin"
import type { ToolContext, ToolEditor } from "@opencode/plugin/promise/tool"
import { OpenCodeHost, type HostOptions } from "./host.js"
import { BrokerRuntime, type ActorIdentity } from "./runtime.js"

type Schema = Record<string, unknown>
interface ToolSpec { name: string; description: string; properties: Record<string, Schema>; required?: string[]; command?: string }
export interface RuntimeOptions { binary: string; workspace: string; metaAgent: string; agents: HostOptions["agents"]; allowEvidence: boolean }
interface Entry { runtime: BrokerRuntime; host: OpenCodeHost }

const string = { type: "string" } as const
const strings = { type: "array", items: { type: "string" } } as const
const integer = { type: "integer" } as const

const specs: ToolSpec[] = [
  { name: "init", description: "Create a run.", properties: { name: string, kind: { type: "string", enum: ["code", "docs", "research", "operation"] }, profile: { type: "string", enum: ["light", "standard", "strict"] } }, required: ["name"], command: "init" },
  { name: "cycle_renewal_challenge", description: "Challenge renewal of a closed archived run.", properties: { name: string, kind: { type: "string", enum: ["code", "docs", "research", "operation"] }, profile: { type: "string", enum: ["light", "standard", "strict"] } }, required: ["name"], command: "cycle.renewal.challenge" },
  { name: "cycle_renew", description: "Renew a closed archived run with an exact capability.", properties: { name: string, kind: { type: "string", enum: ["code", "docs", "research", "operation"] }, profile: { type: "string", enum: ["light", "standard", "strict"] }, capability: string, details: string }, required: ["name", "capability", "details"], command: "cycle.renew" },
  { name: "req_add", description: "Add a requirement.", properties: { text: string, priority: string }, required: ["text"], command: "requirement.add" },
  { name: "req_clarify", description: "Clarify a requirement.", properties: { id: string, question: string, answer: string }, required: ["id", "question", "answer"], command: "requirement.clarify" },
  { name: "scenario_add", description: "Add a scenario.", properties: { requirement: string, given: string, when: string, then: string }, required: ["requirement", "given", "when", "then"], command: "scenario.add" },
  { name: "node_add", description: "Add a work node.", properties: { text: string, implements: strings, artifact: string, depends_on: strings }, required: ["text", "implements"], command: "node.add" },
  { name: "test_add", description: "Declare a test.", properties: { text: string, node: string, verifies: strings, scenario: strings, runner: string, file: string, selector: string, external: { type: "boolean" }, custom_argv: strings, timeout_secs: { type: "integer", minimum: 1 } }, required: ["text", "verifies"], command: "test.add" },
  { name: "gate_add", description: "Declare a gate.", properties: { node: string, operation: string, scope: string }, required: ["node", "operation", "scope"], command: "gate.add" },
  { name: "delivery_set", description: "Set delivery definition.", properties: { final_artifacts: strings, global_acceptance: strings, non_goals: strings, constraints: strings, reversibility: strings }, required: [], command: "delivery.set" },
  { name: "lease_issue", description: "Issue a signed work lease for a worker session.", properties: { node: string, worker: string, worker_session: string, worker_key: string, actions: strings, ttl_seconds: { type: "integer", minimum: 1 } }, required: ["node", "worker", "worker_session", "worker_key"], command: "lease.issue" },
  { name: "start", description: "Start a node, optionally with a signed work lease and worker proof.", properties: { node: string, lease: { type: "object" }, lease_use: { type: "object" } }, required: ["node"], command: "start" },
  { name: "produce", description: "Mark a node produced.", properties: { node: string }, required: ["node"], command: "produce" },
  { name: "retry", description: "Retry a node.", properties: { node: string }, required: ["node"], command: "retry" },
  { name: "red", description: "Record red evidence.", properties: { test: string }, required: ["test"], command: "red" },
  { name: "observe", description: "Run and record a test observation.", properties: { test: string }, required: ["test"], command: "observe" },
  { name: "semantic_record", description: "Attest a mutation report.", properties: { report: string }, required: ["report"], command: "semantic.record" },
  { name: "semantic_run", description: "Run a mutation gate.", properties: { argv: strings, report: string, timeout: integer }, required: ["argv", "report"], command: "semantic.run" },
  { name: "semantic_review", description: "Review a survivor.", properties: { provider: string, mutant: string, disposition: string, reason: string, reviewed_by: string }, required: ["provider", "mutant", "disposition", "reason", "reviewed_by"], command: "semantic.review" },
  { name: "semantic_exempt", description: "Record a docs exemption.", properties: { frs: strings, reason: string, owner: string }, required: ["frs", "reason", "owner"], command: "semantic.exempt" },
  { name: "deliver", description: "Deliver the run.", properties: {}, required: [], command: "deliver" },
  { name: "status", description: "Read run status.", properties: {}, required: [], command: "status" },
  { name: "report", description: "Read evidence report.", properties: {}, required: [], command: "report" },
  { name: "report_proof", description: "Read causal proof report.", properties: {}, required: [], command: "report.proof" },
  { name: "next", description: "Read next actions.", properties: {}, required: [], command: "next" },
  { name: "check", description: "Run the delivery gate.", properties: {}, required: [], command: "check" },
  { name: "federate", description: "Attest a signed upstream Proof Bundle.", properties: { node: string, bundle: string, public_key: string }, required: ["node", "bundle", "public_key"], command: "federate" },
  { name: "snapshot", description: "Attest an external research/preflight snapshot.", properties: { node: string, file: string, summary: string, collector_delegated: { type: "boolean" } }, required: ["node", "file", "summary"], command: "snapshot" },
  { name: "effect_prepare", description: "Prepare an immutable high-risk effect plan.", properties: { node: string, argv: strings, rollback: string }, required: ["node", "argv", "rollback"], command: "effect.prepare" },
  { name: "effect_execute", description: "Execute a prepared effect bound to an approved gate.", properties: { id: string, digest: string, gate: string, sandbox_delegated: { type: "boolean" } }, required: ["id", "digest", "gate"], command: "effect.execute" },
  { name: "worktree_allocate", description: "Allocate an isolated git worktree for a worker.", properties: { node: string, session: string }, required: ["node", "session"], command: "worktree.allocate" },
  { name: "worktree_sync", description: "Sync main workspace HEAD into an isolated worktree to surface or resolve conflicts safely.", properties: { node: string, session: string }, required: ["node", "session"], command: "worktree.sync" },
  { name: "worktree_reconcile", description: "Merge and clean up a worker worktree.", properties: { node: string, session: string, strategy: { type: "string", enum: ["manual", "ours", "theirs"] } }, required: ["node", "session"], command: "worktree.reconcile" },
]

export class RuntimePool {
  private pending?: Promise<Entry>
  private closing = false
  constructor(private readonly ctx: Context, private readonly options: RuntimeOptions) {}
  async entry(): Promise<Entry> {
    if (this.closing) throw new Error("runtime pool is closing")
    if (!this.pending) {
      const pending = this.start()
      this.pending = pending
      void pending.catch(() => { if (this.pending === pending) this.pending = undefined })
    }
    return await this.pending
  }
  async close(): Promise<void> {
    this.closing = true
    const pending = this.pending
    this.pending = undefined
    if (!pending) return
    const entry = await pending.catch(() => undefined)
    if (!entry) return
    try { await entry.host.close() } finally { await entry.runtime.close().catch(() => {}) }
  }
  private async start(): Promise<Entry> {
    const runtime = await BrokerRuntime.start({
      binary: this.options.binary,
      workspace: this.options.workspace,
      capabilities: ["host.sessions", "host.notifications", "host.approvals", "host.worktree", "app.commands", ...(this.options.allowEvidence ? ["app.evidence"] : [])],
    })
    const host = new OpenCodeHost(this.ctx, runtime, {
      workspace: this.options.workspace,
      agents: this.options.agents,
      allowEvidence: this.options.allowEvidence,
    })
    return { runtime, host }
  }
}

interface Caller { entry: Entry; actor: ActorIdentity; metaSessionID: string }

async function caller(ctx: Context, pool: RuntimePool, options: RuntimeOptions, context: ToolContext): Promise<Caller> {
  const session = await ctx.session.get({ sessionID: context.sessionID })
  const parentID = (session as { parentID?: string }).parentID
  const entry = await pool.entry()
  if (typeof parentID !== "string" || parentID.length === 0) {
    if (context.agent !== options.metaAgent) throw new Error("gts tools require meta agent " + options.metaAgent)
    const directory = (session as { location?: { directory?: unknown } }).location?.directory
    const canonical = typeof directory === "string" ? await realpath(directory).catch(() => "") : ""
    if (canonical !== options.workspace) throw new Error("meta session is outside the configured workspace")
    return { entry, actor: { role: "meta", session: context.sessionID }, metaSessionID: context.sessionID }
  }
  const binding = await entry.host.resolveWorker(session)
  if (binding.parent !== parentID) throw new Error("worker parent does not match session")
  return { entry, actor: { role: binding.metadata.role, session: context.sessionID }, metaSessionID: parentID }
}

function appArgs(spec: ToolSpec, input: Record<string, unknown>): Record<string, unknown> {
  const args: Record<string, unknown> = {}
  for (const key of Object.keys(spec.properties)) {
    if (input[key] !== undefined) {
      const target = key === "scenario" ? "scenarios" : key === "disposition" ? "disposition" : key
      args[target] = input[key]
    }
  }
  if (spec.command === "init") {
    args.kind = input.kind ?? "code"
    args.profile = input.profile ?? "standard"
  }
  if (spec.command === "semantic.run") args.timeout = input.timeout ?? 600
  return args
}

async function executeApp(spec: ToolSpec, input: Record<string, unknown>, context: ToolContext, ctx: Context, pool: RuntimePool, options: RuntimeOptions): Promise<{ content: string }> {
  const who = await caller(ctx, pool, options, context)
  const result = await who.entry.runtime.invoke(who.actor, spec.command ?? "", appArgs(spec, input), "opencode:" + context.id)
  return { content: JSON.stringify(result, null, 2) }
}

async function executeHost(name: string, input: Record<string, unknown>, context: ToolContext, ctx: Context, pool: RuntimePool, options: RuntimeOptions): Promise<{ content: string }> {
  const who = await caller(ctx, pool, options, context)
  if (name === "host_spawn") {
    const result = await who.entry.host.spawn(who.actor, input.role as "object" | "review", String(input.task), String(input.node), "opencode:" + context.id)
    return { content: JSON.stringify(result, null, 2) }
  }
  if (name === "host_wait") {
    const result = await who.entry.host.wait(who.actor, String(input.run_id))
    return { content: JSON.stringify(result, null, 2) }
  }
  if (name === "host_cancel") {
    const result = await who.entry.host.cancel(who.actor, String(input.run_id), String(input.reason ?? "cancelled"), "opencode:" + context.id)
    return { content: JSON.stringify(result, null, 2) }
  }
  if (name === "host_request_approval") {
    const challenge = await who.entry.host.requestApproval(who.actor, String(input.gate), "opencode:" + context.id)
    return { content: JSON.stringify(challenge, null, 2) }
  }
  if (name === "approve") {
    const result = await who.entry.host.approve(who.actor, String(input.gate), String(input.token), "opencode:" + context.id)
    return { content: JSON.stringify(result, null, 2) }
  }
  if (name === "review_attest" || name === "review_add") {
    if (who.actor.role !== "review") throw new Error("only a review child can attest or add a review")
    const attested = await who.entry.host.attestReport(who.actor, String(input.node), Number(input.round), input.verdict as "PASS" | "FAIL", String(input.report))
    if (name === "review_attest") return { content: JSON.stringify(attested, null, 2) }
    const result = await who.entry.runtime.invoke(who.actor, "review", { node: input.node, verdict: input.verdict, report: attested.report, report_sha256: attested.sha256 }, "opencode:" + context.id)
    return { content: JSON.stringify(result, null, 2) }
  }
  throw new Error("unsupported host tool: " + name)
}

export async function registerTools(ctx: Context, options: RuntimeOptions): Promise<{ close: () => Promise<void> }> {
  const pool = new RuntimePool(ctx, options)
  const registration = await ctx.tool.transform((editor: ToolEditor) => {
    editor.namespace({ name: "gts", description: "goodtime-spec native runtime" })
    const add = (name: string, description: string, properties: Record<string, Schema>, required: string[], execute: (input: Record<string, unknown>, context: ToolContext) => Promise<{ content: string }>) => {
      editor.add({
        name,
        description,
        input: { type: "object", properties, required, additionalProperties: false },
        options: { namespace: "gts", codemode: true },
        execute,
      } as Parameters<ToolEditor["add"]>[0])
    }
    for (const spec of specs) {
      if (!options.allowEvidence && ["red", "observe", "semantic_run", "effect_execute"].includes(spec.name)) continue
      add(spec.name, spec.description, spec.properties, spec.required ?? [], (input, context) => executeApp(spec, input, context, ctx, pool, options))
    }
    add("host_spawn", "Spawn an object or review child.", { role: { type: "string", enum: ["object", "review"] }, task: string, node: string }, ["role", "task", "node"], (input, context) => executeHost("host_spawn", input, context, ctx, pool, options))
    add("host_wait", "Wait for a child session.", { run_id: string }, ["run_id"], (input, context) => executeHost("host_wait", input, context, ctx, pool, options))
    add("host_cancel", "Cancel a child session.", { run_id: string, reason: string }, ["run_id"], (input, context) => executeHost("host_cancel", input, context, ctx, pool, options))
    add("host_request_approval", "Request an exact approval challenge.", { gate: string }, ["gate"], (input, context) => executeHost("host_request_approval", input, context, ctx, pool, options))
    add("approve", "Approve a gate after explicit user confirmation.", { gate: string, token: string }, ["gate", "token"], (input, context) => executeHost("approve", input, context, ctx, pool, options))
    add("review_attest", "Attest a review report.", { node: string, round: integer, verdict: { type: "string", enum: ["PASS", "FAIL"] }, report: string }, ["node", "round", "verdict", "report"], (input, context) => executeHost("review_attest", input, context, ctx, pool, options))
    add("review_add", "Attest and record a review.", { node: string, round: integer, verdict: { type: "string", enum: ["PASS", "FAIL"] }, report: string }, ["node", "round", "verdict", "report"], (input, context) => executeHost("review_add", input, context, ctx, pool, options))
  })
  return { close: async () => {
    try { await registration.dispose() } finally { await pool.close() }
  } }
}
