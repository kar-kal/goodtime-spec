import { createHash, randomUUID } from "node:crypto"
import { readFile, realpath } from "node:fs/promises"
import { isAbsolute, join, relative, resolve, sep } from "node:path"
import type { Context } from "@opencode/plugin/promise/plugin"
import type { ActorIdentity, BrokerRuntime } from "./runtime.js"

export interface ChildMetadata {
  protocol: 1
  role: "object" | "review"
  workspace: string
  node: string
  runId: string
  round: number
  attestation: string | null
}

type JsonObject = { [key: string]: string | number | boolean | null | JsonObject | JsonValue[] }
type JsonValue = string | number | boolean | null | JsonObject | JsonValue[]

function userOperator(metaSessionID: string): ActorIdentity {
  return { role: "operator", session: "opencode-user:" + metaSessionID }
}

export interface WorkerBinding {
  session: string
  metadata: ChildMetadata
  parent: string
  agent: string
}

export interface HostOptions {
  workspace: string
  agents: { object: string; review: string }
  allowEvidence: boolean
}

interface PendingApproval {
  gate: string
  details: string
  metaSessionID: string
  issuedAt: number
  approvedOperationID?: string
}

interface SessionLike {
  id?: unknown
  parentID?: unknown
  agent?: unknown
  location?: { directory?: unknown }
  metadata?: { gts?: unknown }
}

export function childMetadata(session: unknown): ChildMetadata | undefined {
  const value = (session as SessionLike | null | undefined)?.metadata?.gts as ChildMetadata | undefined
  if (!value || value.protocol !== 1 || !["object", "review"].includes(value.role)) return undefined
  if (typeof value.workspace !== "string" || value.workspace.length === 0) return undefined
  if (typeof value.node !== "string" || value.node.length === 0) return undefined
  if (typeof value.runId !== "string" || value.runId.length === 0) return undefined
  if (!Number.isInteger(value.round) || value.round < 1) return undefined
  if (value.role === "review" && (typeof value.attestation !== "string" || value.attestation.length === 0)) return undefined
  if (value.role === "object" && value.attestation !== null) return undefined
  return value
}

function sameMetadata(left: ChildMetadata, right: ChildMetadata): boolean {
  return left.protocol === right.protocol
    && left.role === right.role
    && left.workspace === right.workspace
    && left.node === right.node
    && left.runId === right.runId
    && left.round === right.round
    && left.attestation === right.attestation
}

export class OpenCodeHost {
  private readonly workers = new Map<string, WorkerBinding>()
  private readonly approvals = new Map<string, PendingApproval>()

  constructor(
    private readonly ctx: Context,
    private readonly runtime: BrokerRuntime,
    private readonly options: HostOptions,
  ) {}

  capabilities(): string[] {
    return [
      "host.sessions",
      "host.notifications",
      "host.approvals",
      "host.worktree",
      "app.commands",
      ...(this.options.allowEvidence ? ["app.evidence"] : []),
    ]
  }

  async spawn(actor: ActorIdentity, role: "object" | "review", task: string, node: string, operationID?: string): Promise<{ session: string; node: string; round: number }> {
    if (actor.role !== "meta") throw new Error("only a meta session can spawn workers")
    if (!["object", "review"].includes(role)) throw new Error("worker role must be object or review")
    if (task.trim().length === 0 || node.trim().length === 0) throw new Error("task and node must be non-empty")
    const status = await this.runtime.invoke(actor, "status", {}) as { run: string }
    const agent = this.options.agents[role]
    await this.ctx.permission.assert({ sessionID: actor.session, action: "subagent", resources: [agent] })
    const reviews = join(this.options.workspace, "reviews")
    const session = await this.ctx.session.create({
      title: "goodtime-spec " + role,
      parentID: actor.session,
      agent,
      location: { directory: this.options.workspace },
      permissions: [
        { action: "external_directory", resource: "*", effect: "deny" },
        { action: "subagent", resource: "*", effect: "deny" },
        { action: "edit", resource: join(this.options.workspace, ".goodtime", "**"), effect: "deny" },
        { action: "shell", resource: "*", effect: role === "review" ? "deny" : "ask" },
        ...(role === "review"
          ? [
              { action: "edit", resource: join(this.options.workspace, "**"), effect: "deny" as const },
              { action: "edit", resource: join(reviews, "**"), effect: "allow" as const },
            ]
          : [{ action: "edit", resource: join(reviews, "**"), effect: "deny" as const }]),
      ],
    })
    let binding: WorkerBinding | undefined
    let prompted = false
    try {
      const spawned = await this.runtime.spawn(actor, role, session.id, node, actor.session, operationID) as { round: number; node: string }
      const metadata: ChildMetadata = {
        protocol: 1,
        role,
        workspace: this.options.workspace,
        node: spawned.node,
        runId: status.run,
        round: spawned.round,
        attestation: role === "review" ? randomUUID() : null,
      }
      await this.ctx.session.update({ sessionID: session.id, metadata: { gts: metadata as unknown as JsonObject } })
      binding = { session: session.id, metadata, parent: actor.session, agent }
      this.workers.set(session.id, binding)
      const prompt = task + (metadata.attestation ? "\n\nReview attestation: " + metadata.attestation + "\nInclude this token, the node id, and the verdict in the review report." : "")
      prompted = true
      await this.ctx.session.prompt({ sessionID: session.id, text: prompt })
      return { session: session.id, node: spawned.node, round: spawned.round }
    } catch (error) {
      if (binding) this.workers.delete(session.id)
      await this.ctx.session.interrupt({ sessionID: session.id, resume: false }).catch(() => undefined)
      await this.runtime.cancel(actor, session.id, "worker spawn failed", operationID ? operationID + ":cancel" : undefined).catch(() => undefined)
      if (!prompted) await this.ctx.session.remove({ sessionID: session.id }).catch(() => undefined)
      throw error
    }
  }

  async resolveWorker(session: unknown): Promise<WorkerBinding> {
    const value = session as SessionLike | null | undefined
    if (!value || typeof value.id !== "string") throw new Error("invalid worker session")
    const binding = this.workers.get(value.id)
    const metadata = childMetadata(value)
    if (!binding || !metadata || !sameMetadata(binding.metadata, metadata)) {
      throw new Error("worker session binding does not match")
    }
    const directory = value.location?.directory
    const canonical = typeof directory === "string" ? await realpath(directory).catch(() => "") : ""
    if (value.parentID !== binding.parent || value.agent !== binding.agent || canonical !== this.options.workspace) {
      throw new Error("worker session parent, agent, or workspace changed")
    }
    return binding
  }

  async wait(actor: ActorIdentity, session: string): Promise<unknown> {
    this.worker(actor, session)
    await this.ctx.session.wait({ sessionID: session })
    const result = await this.runtime.wait(session) as { status?: unknown }
    if (["completed", "cancelled", "timed_out"].includes(String(result.status))) this.workers.delete(session)
    return result
  }

  async cancel(actor: ActorIdentity, session: string, reason: string, operationID?: string): Promise<unknown> {
    this.worker(actor, session)
    await this.ctx.session.interrupt({ sessionID: session, resume: false })
    const result = await this.runtime.cancel(actor, session, reason, operationID)
    this.workers.delete(session)
    return result
  }

  async requestApproval(actor: ActorIdentity, gate: string, operationID?: string): Promise<{ token: string; details: string; tree_sha256: string }> {
    if (actor.role !== "meta") throw new Error("only a meta session can request approval")
    const challenge = await this.runtime.approvalChallenge(userOperator(actor.session), gate, operationID)
    const existing = this.approvals.get(challenge.token)
    if (existing && existing.gate === gate && existing.metaSessionID === actor.session && !existing.approvedOperationID) return challenge
    for (const [token, pending] of this.approvals) {
      if (pending.gate === gate && pending.metaSessionID === actor.session) this.approvals.delete(token)
    }
    this.approvals.set(challenge.token, { gate, details: challenge.details, metaSessionID: actor.session, issuedAt: Date.now() })
    await this.ctx.session.synthetic({
      sessionID: actor.session,
      text: "Explicit approval required\n" + challenge.details + "\nReply exactly: approve " + challenge.token,
    })
    return challenge
  }

  async approve(actor: ActorIdentity, gate: string, token: string, operationID?: string): Promise<unknown> {
    if (actor.role !== "meta") throw new Error("only a meta session can submit user approval")
    const pending = this.approvals.get(token)
    if (!pending || pending.gate !== gate || pending.metaSessionID !== actor.session) {
      throw new Error("approval token is not pending for this gate and session")
    }
    if (pending.approvedOperationID) {
      if (pending.approvedOperationID !== operationID) throw new Error("approval token was already submitted by another operation")
      return await this.runtime.approve({ role: "operator", session: "opencode-user:" + actor.session }, gate, "opencode-user:" + actor.session, token, pending.details, operationID)
    }
    if (!await this.userApproved(actor.session, token, pending.issuedAt)) {
      throw new Error("approval requires a later explicit user message with the token")
    }
    const operator = userOperator(actor.session)
    const approvedBy = operator.session
    const result = await this.runtime.approve(
      operator,
      gate,
      approvedBy,
      token,
      pending.details,
      operationID,
    )
    pending.approvedOperationID = operationID
    return result
  }

  async userApproved(metaSessionID: string, token: string, issuedAt: number): Promise<boolean> {
    const messages = await this.ctx.session.context({ sessionID: metaSessionID })
    const escaped = token.replace(/[.*+?^\${}()|[\]\\]/g, "\\$&")
    const pattern = new RegExp("^\\s*(?:approve[d]?|confirm(?:ed)?|确认|批准)\\s+" + escaped + "(?:\\s|$)|^\\s*" + escaped + "\\s+(?:approve[d]?|confirm(?:ed)?|确认|批准)(?:\\s|$)", "i")
    return messages.some((message) => {
      const value = message as { type?: string; text?: string; time?: { created?: number } }
      return value.type === "user"
        && typeof value.text === "string"
        && typeof value.time?.created === "number"
        && value.time.created > issuedAt
        && pattern.test(value.text)
    })
  }

  async attestReport(actor: ActorIdentity, node: string, round: number, verdict: "PASS" | "FAIL", report: string): Promise<{ report: string; sha256: string }> {
    if (actor.role !== "review") throw new Error("report attestation requires a review actor")
    const session = await this.ctx.session.get({ sessionID: actor.session })
    const binding = await this.resolveWorker(session)
    const metadata = binding.metadata
    if (metadata.role !== "review" || metadata.node !== node || metadata.round !== round || !metadata.attestation) {
      throw new Error("review session binding does not match attestation request")
    }
    const root = await realpath(this.options.workspace)
    const path = await realpath(isAbsolute(report) ? report : resolve(root, report))
    const rel = relative(root, path).split(sep).join("/")
    if (rel === ".." || rel.startsWith("../") || isAbsolute(rel) || !rel.startsWith("reviews/")) {
      throw new Error("review report must be inside reviews/")
    }
    await this.ctx.permission.assert({ sessionID: actor.session, action: "read", resources: [path] })
    const text = await readFile(path, "utf8")
    if (!text.includes(metadata.attestation) || !text.includes("节点: " + node) || !text.includes("结论: " + verdict)) {
      throw new Error("review report does not match attestation, node, and verdict")
    }
    return { report: rel, sha256: createHash("sha256").update(text).digest("hex") }
  }

  async close(): Promise<void> {
    const workers = [...this.workers.values()]
    this.workers.clear()
    this.approvals.clear()
    await Promise.allSettled(workers.map(async (worker) => {
      await this.ctx.session.interrupt({ sessionID: worker.session, resume: false }).catch(() => undefined)
      await this.runtime.cancel(
        { role: "meta", session: worker.parent },
        worker.session,
        "plugin shutdown",
        undefined,
        1_000,
      ).catch(() => undefined)
    }))
  }

  private worker(actor: ActorIdentity, session: string): WorkerBinding {
    if (actor.role !== "meta") throw new Error("only a meta session can manage workers")
    const binding = this.workers.get(session)
    if (!binding || binding.parent !== actor.session) throw new Error("worker is not registered to this meta session")
    return binding
  }
}
